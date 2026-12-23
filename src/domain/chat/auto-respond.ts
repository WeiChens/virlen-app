/**
 * AI 自动回应倒计时的前端口径常量 —— 与 Rust `agent/adjudicator/auto_response.rs` 逐字一致（铁律 1）。
 *
 * 设置项（`app_settings.autoRespondTimeoutSeconds`，Rust 侧每次交互现读）：
 * - 默认 10 秒，合法区间 1–120；
 * - 倒计时到点仍无人应答 → 引擎按裁决答案 / 兜底自动恢复（见 `docs/adjudicator-plan.md` §3.1）。
 *
 * 前端只用它做输入校正与设置说明；倒计时与结算全在 Rust（引擎权威计时）。
 */

/** 倒计时秒数的合法区间 */
export const AUTO_RESPOND_TIMEOUT_SECS_MIN = 1
export const AUTO_RESPOND_TIMEOUT_SECS_MAX = 120
/** 默认倒计时 10 秒 */
export const DEFAULT_AUTO_RESPOND_TIMEOUT_SECS = 10

/** 校正倒计时秒数：取整并夹到 [1, 120]；空值 / 非数字回默认（引擎侧判据也会再校正一次） */
export function normalizeAutoRespondTimeoutSeconds(value: unknown): number {
  // 空串 / null / undefined 是「没填」而不是 0（`Number('') === 0` 会被夹成 1，误导用户）
  if (value === null || value === undefined) return DEFAULT_AUTO_RESPOND_TIMEOUT_SECS
  if (typeof value === 'string' && value.trim() === '') {
    return DEFAULT_AUTO_RESPOND_TIMEOUT_SECS
  }
  const n = typeof value === 'number' ? value : Number(value)
  if (!Number.isFinite(n)) return DEFAULT_AUTO_RESPOND_TIMEOUT_SECS
  return Math.min(
    AUTO_RESPOND_TIMEOUT_SECS_MAX,
    Math.max(AUTO_RESPOND_TIMEOUT_SECS_MIN, Math.round(n)),
  )
}
