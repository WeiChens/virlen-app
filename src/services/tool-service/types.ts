import { ToolExecutorResponse } from '@/domain/tools/types'

/**
 * 一次交互请求的桥接上下文（Rust `agent:user-interaction-request` 携带，可缺失）。
 *
 * - `requestId`：Rust 侧的交互请求 id。引擎倒计时到点自动应答时，会广播
 *   `agent:user-interaction-auto-answered { requestId, outcome }` —— 各 handles 靠它按 requestId
 *   找到自己的槽位收口（`toolInteractEvent.autoAnswered`）。
 * - `autoRespondInMs`：AI 自动回应的倒计时毫秒数（有 = 开关已启用且交互可接管）；
 *   各 handles 据此在弹窗载荷上打 `autoRespondAt`（UI 显示倒计时）。
 */
export interface InteractionContext {
  requestId?: string
  autoRespondInMs?: number
}

export interface ToolHandles {
  /** 给引擎 sendMessage 的 onUserInteraction 回调 */
  handler: (
    type: string,
    data: Record<string, any>,
    ctx?: InteractionContext,
  ) => Promise<ToolExecutorResponse>
  /** 交互结束后清理资源 */
  cleanup: () => void
}
