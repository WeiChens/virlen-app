/** chat-service 的对外回调事件契约（供 event-handler 与 flow 共用，避免互相 import 成环）。 */

export interface ChatServiceEvents {
  /** 会话工作状态变更 */
  onWorkingChange?: (sessionId: string, working: boolean) => void
  /** 迭代验证状态变更（开始/结束验证时触发） */
  onVerifyingChange?: (sessionId: string, verifying: boolean) => void
  /** 会话消息更新 */
  onMessagesUpdate?: (sessionId: string) => void
  /** 错误 */
  onError?: (sessionId: string, error: string) => void
  /**
   * 瞬时拒绝（目前只有「该会话正在回复中」）—— **不是失败**，不该上错误条。
   *
   * 与 `onError` 分开的原因：`onError` 会被写进 `sessionRuntime.error` 并跨会话长期留存，
   * 而「忙」是一秒就过的状态；混在一起就会在空闲会话上弹「该会话正在回复中」。
   * 不实现时静默（重复点击本来就是无效操作）。
   */
  onRejection?: (sessionId: string, message: string) => void
  /** 流式内容累积 */
  onPendingContent?: (sessionId: string, delta: string) => void
  /** 流式结束 */
  onStreamEnd?: (sessionId: string) => void
}
