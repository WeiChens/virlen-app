/**
 * 「压缩收益不足，跳过」——**不是失败**，是自动压缩的**前置判断**结论。
 *
 * 判据在 Rust（唯一有权估算 token 的一侧）：压缩后的**理论下限** = `system prompt + 工具 schema`
 * （`virlen_core::agent::compress::post_compress_floor_tokens`）。下限已经 ≥ 阈值线时，
 * 摘要正文再短也降不回线以下 —— 压缩只会每轮白烧一次模型调用，于是命令层提前收工并把这句话
 * 交回来（跨 IPC 只有字符串，做法同 `compress-cancel.ts` / `busy.ts`）。
 *
 * ⚠️ 文案与 Rust `virlen_core::agent::compress::MSG_COMPRESS_SKIPPED` 逐字一致，改一处必须改两处。
 *
 * 分流后的行为差别：跳过**不写错误条**（`sessionRuntime.error` 会跨会话长存，切回来还在说
 * 「压缩失败」）、不计失败率，只留一条 `chat.context.compress(status=skipped)` 埋点。
 */
export const MSG_COMPRESS_SKIPPED = '压缩收益不足：压缩后的上下文仍会超出阈值'

/** 是不是「值不值得压」那条结论（Rust 侧判定后回传的原话） */
export function isCompressSkipped(text: string): boolean {
  return text.trim() === MSG_COMPRESS_SKIPPED
}
