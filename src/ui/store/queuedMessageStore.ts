/**
 * 运行期排队消息（GUI 侧，按会话分桶，仅内存）。
 *
 * AI 回复期间在输入框按 Enter 的那句话不再被吞掉 / 只能换行 —— 进本队列，之后有两条生效通道
 * （逻辑在 `services/chat/send-queue.ts`）：
 * 1. **轮次边界注入**：本轮工具已执行完、下一次 LLM 请求还没发出时，纯文本队首作为 user 消息
 *    注入本轮消息列表（与「用户已应用的清单变更」同一个 `agent:round-boundary` 时机）；
 * 2. **回合结束后派发**：本轮正常跑完（含自动压缩）后，队首走与手敲回车完全相同的发送链路。
 *
 * 与 TUI 的 `queued`（`virlen-cli/src/tui/state/overlays.rs`）同口径：只活在内存、只排当前会话、
 * 回合结束取队首续发；差别是这里条目还能挂着附件 / 迭代目标（轮次边界只认纯文本，
 * 复杂条目留给「回合结束后派发」完整走一遍发送链路）。
 *
 * 只在内存（与清单草稿同级），刷新即失效；会话删除由 `dropQueuedMessages()` 清理。
 */
import { runInAction } from 'mobx'
import RuntimeState from '@/utils/runtimeState'
import { v4 } from '@/utils/uuid'
import type {
  FileAttachment,
  ImageAttachment,
  QuoteAttachment,
  SkillAttachment,
} from '@/ui/pages/chat/components/input/hooks'

/** 队列条目：字段与 `chat-view.handleSend` 的六个入参一一对应（派发时原样交给 doSend） */
export interface QueuedMessageItem {
  id: string
  /** 已 trim 的正文 */
  content: string
  images?: ImageAttachment[]
  files?: FileAttachment[]
  quotes?: QuoteAttachment[]
  skills?: SkillAttachment[]
  /** 迭代目标（本轮带 goal 的发送） */
  goal?: string
  createdAt: number
}

/** 入队载荷（id / createdAt 由 store 生成） */
export type NewQueuedMessage = Omit<QueuedMessageItem, 'id' | 'createdAt'>

interface QueuedMessageStoreShape {
  /** sessionId → 队列（下标 0 = 队首） */
  queues: Record<string, QueuedMessageItem[]>
}

const defaultState: QueuedMessageStoreShape = { queues: {} }

export const queuedMessageState =
  new RuntimeState<QueuedMessageStoreShape>(defaultState)

/** 整体替换某个会话的队列（MobX 才能看到变化；空队列删键，不给已删会话留残渣） */
function setQueue(sessionId: string, items: QueuedMessageItem[]): void {
  runInAction(() => {
    const queues = { ...queuedMessageState.value.queues }
    if (items.length > 0) queues[sessionId] = items
    else delete queues[sessionId]
    queuedMessageState.value.queues = queues
  })
}

/** 该会话当前的排队消息（按发送顺序；无 = 空数组） */
export function getQueuedMessages(sessionId: string): QueuedMessageItem[] {
  return queuedMessageState.value.queues[sessionId] ?? []
}

/** 入队（追加到队尾） */
export function enqueueQueuedMessage(
  sessionId: string,
  item: NewQueuedMessage,
): QueuedMessageItem {
  const queued: QueuedMessageItem = {
    ...item,
    id: v4(),
    createdAt: Date.now(),
  }
  setQueue(sessionId, [...getQueuedMessages(sessionId), queued])
  return queued
}

/** 取队首并出队（无 = undefined） */
export function shiftQueuedMessage(
  sessionId: string,
): QueuedMessageItem | undefined {
  const list = getQueuedMessages(sessionId)
  if (list.length === 0) return undefined
  setQueue(sessionId, list.slice(1))
  return list[0]
}

/** 按 id 取走一条（「取回输入框」/ 丢弃某条） */
export function removeQueuedMessage(
  sessionId: string,
  itemId: string,
): QueuedMessageItem | undefined {
  const list = getQueuedMessages(sessionId)
  const hit = list.find((it) => it.id === itemId)
  if (!hit) return undefined
  setQueue(
    sessionId,
    list.filter((it) => it.id !== itemId),
  )
  return hit
}

/** 会话被删除时清理队列（与 dropSessionRuntime / dropTodoDrafts 同策略） */
export function dropQueuedMessages(ids: Iterable<string>): void {
  const list = Array.from(ids)
  if (list.length === 0) return
  runInAction(() => {
    const queues = { ...queuedMessageState.value.queues }
    for (const id of list) delete queues[id]
    queuedMessageState.value.queues = queues
  })
}
