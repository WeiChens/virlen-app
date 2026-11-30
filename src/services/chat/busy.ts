/**
 * 「该会话正在回复中」——**并发闸的拒绝文案，不是失败**。
 *
 * 五个产生点共用同一句（文案刻意逐字一致，见 `engine.rs` 里那段注释）：
 * 前端 `flow.ts` 的三个 guard（发送 / 迭代 / 继续）与 Rust `engine.rs` 的权威闸（手机 / 托盘 / CLI 都经它）。
 * 它表达的是「同一件事你触发了两次」，所以：
 *
 * - 走 `ChatServiceEvents.onRejection`（界面给 toast），**不进 error-banner**、**不写 `sessionRuntime.error`**。
 *   写进去的后果是「过期气泡」：`chat-view` 的 `handleSelectSession` 每次切回会话都会从 runtime 复原错误条，
 *   于是早就空闲的会话仍然在说「该会话正在回复中」（2026-11 用户报「偶尔冒出异常气泡」）。
 * - Rust 那条是 `Err`，前端只能靠**文案**识别（`isSessionBusyMessage`）—— 两端文案必须保持一致才有这个效果。
 */

/** 并发闸的拒绝文案（前端 guard 与 Rust 闸必须逐字相同） */
export const MSG_SESSION_BUSY = '该会话正在回复中，请等待完成或先取消'

/** 是不是「会话忙」这一句（Rust 闸的 Err 靠它归类成瞬时拒绝） */
export function isSessionBusyMessage(text: string): boolean {
  return text.trim() === MSG_SESSION_BUSY
}
