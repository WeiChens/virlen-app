/**
 * 「压缩已取消」——**用户主动取消，不是失败**。
 *
 * ⚠️ 文案与 Rust `virlen_core::agent::compress::MSG_COMPRESS_CANCELLED` 逐字一致：跨 IPC
 * 传回来的只有字符串，前端只能靠这句话把取消从失败里分出来（做法与理由同 `busy.ts`）。
 *
 * 分流后的行为差别是「留不留痕迹」：失败走 `publishChatError` 写进 `sessionRuntime.error`
 * （跨会话长留存，切回还在弹「压缩失败：…」），取消只留一条埋点 + 瞬时提示。
 */
export const MSG_COMPRESS_CANCELLED = '压缩已取消'

/** 是不是「用户取消压缩」这一句 */
export function isCompressCancelled(text: string): boolean {
  return text.trim() === MSG_COMPRESS_CANCELLED
}
