/**
 * 排队消息的两条生效通道（队列数据本身在 `ui/store/queuedMessageStore.ts`）。
 *
 * ⚠️ 分工不能混：**轮次边界注入**（`takeQueuedMessageForBoundary`）只把纯文本队首塞进本轮消息列表，
 * 由 Rust 落库 + 下一次 LLM 请求带上；**回合结束后派发**（`dispatchQueuedAfterRound`）走完整发送链路
 * （附件 / 视觉分析 / 迭代目标 / 新会话），发送器由 chat-view 挂载时注册（`setQueuedMessageSender`）。
 * 两条通道都只取队首、先出队再动作 —— 宁可这一句晚一步生效，也不能同一句被注入两次。
 */
import { invoke } from '@tauri-apps/api/core'
import type { Message } from '@/types'
import { v4 } from '@/utils/uuid'
import { sessionRuntimeState } from '@/ui/store'
import {
  getQueuedMessages,
  shiftQueuedMessage,
} from '@/ui/store/queuedMessageStore'
import type { QueuedMessageItem } from '@/ui/store/queuedMessageStore'
import { isTauriAvailable } from '@/services/rust-engine'
import { addSessionMessage } from './messages'

/** 回合结束后派发一条排队消息（chat-view 注册：复用 doSend 的完整链路） */
export type QueuedMessageSender = (
  sessionId: string,
  item: QueuedMessageItem,
) => void | Promise<void>

let sender: QueuedMessageSender | null = null

/** 注册 / 注销派发器（chat-view 挂载时注册，卸载时传 null） */
export function setQueuedMessageSender(fn: QueuedMessageSender | null): void {
  sender = fn
}

/** 能不能作为「轮次边界 user 消息」注入：只认纯文本（附件 / 迭代目标留给回合结束后完整发送） */
function isBoundaryInjectable(item: QueuedMessageItem): boolean {
  const hasAttachment =
    (item.images?.length ?? 0) > 0 ||
    (item.files?.length ?? 0) > 0 ||
    (item.quotes?.length ?? 0) > 0 ||
    (item.skills?.length ?? 0) > 0
  return !hasAttachment && !item.goal && item.content.length > 0
}

/**
 * 轮次边界注入（工具已回复、下一次 LLM 请求还没发）：取纯文本队首成全一条 `role='user'` 消息。
 *
 * 为什么先落内存 + 显式落库：Rust 收到回执（`agent_round_boundary_response`）后也会再落一次
 * （id 主键 upsert，幂等）；这里先落是为了界面立刻出现这条用户消息（同 `todo-service` 的 feedback）。
 * 不满足注入条件（带附件 / 有 goal / 队空）返回空数组，队列原样保留。
 */
export function takeQueuedMessageForBoundary(sessionId: string): Message[] {
  const head = getQueuedMessages(sessionId)[0]
  if (!head || !isBoundaryInjectable(head)) return []
  const item = shiftQueuedMessage(sessionId)
  if (!item) return []
  const message: Message = {
    id: v4(),
    role: 'user',
    content: item.content,
    timestamp: Date.now(),
  }
  addSessionMessage(sessionId, message)
  if (isTauriAvailable()) {
    void invoke('cmd_append_messages', {
      sessionId,
      messages: [message],
    }).catch(() => {})
  }
  return [message]
}

/**
 * 回合正常跑完（finishRound，自动压缩之后）派发队首。
 *
 * 会话必须真的空闲（working / preparing / paused / compacting 任一为真都不派发）：
 * 暂停态等「继续」，取消 / 报错的半截轮次不自动续发（由用户决定，队列保留）。
 * @returns 是否真的取走并派发了一条
 */
export function dispatchQueuedAfterRound(sessionId: string): boolean {
  if (!sender) return false
  if (getQueuedMessages(sessionId).length === 0) return false
  const rt = sessionRuntimeState.value.sessions[sessionId]
  if (rt && (rt.working || rt.preparing || rt.paused || rt.compacting)) {
    return false
  }
  const item = shiftQueuedMessage(sessionId)
  if (!item) return false
  try {
    void Promise.resolve(sender(sessionId, item)).catch((e) => {
      console.warn('[chat] 排队消息派发失败:', e)
    })
  } catch (e) {
    console.warn('[chat] 排队消息派发失败:', e)
  }
  return true
}
