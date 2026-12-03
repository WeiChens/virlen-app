/**
 * 模型请求失败重试 —— 次数区间、默认值与校正（前端唯一源）。
 *
 * ⚠️ 真正执行重试的是 Rust（HTTP 请求在 `agent/provider/retry.rs`，它直接读 `app_settings`
 * 的同名键 `modelRequestRetryCount`）。这份常量只给设置页的默认值、输入校正与文案用，
 * 三个数与 Rust 侧 `DEFAULT_RETRY_COUNT` / `MAX_RETRY_COUNT` / `RETRY_DELAY_MS` 同值 ——
 * 改一处必须改另一处（跨语言镜像，同 `busy.ts` 的既有做法）。
 */

/** 重试次数下限：0 = 不重试（用户主动关掉） */
export const MODEL_RETRY_COUNT_MIN = 0
/** 重试次数上限（与 Rust `MAX_RETRY_COUNT` 一致） */
export const MODEL_RETRY_COUNT_MAX = 10
/** 默认重试次数（与 Rust `DEFAULT_RETRY_COUNT` 一致） */
export const DEFAULT_MODEL_RETRY_COUNT = 3
/** 每次重试前的等待（ms，与 Rust `RETRY_DELAY_MS` 一致）：只用于设置页文案 */
export const MODEL_RETRY_DELAY_MS = 4000

/**
 * 校正重试次数：取整并夹到 `[0, 10]`；空值 / 非数字回默认值。
 *
 * 与 `normalizeAutoCompressThreshold` 同一套做法：输入框允许用户敲任何东西（空串、负号、
 * 小数），校正只在**提交时**做一次。空串回默认值而不是 0 —— 清空输入框不等于「关掉重试」。
 */
export function normalizeModelRetryCount(value: unknown): number {
  if (value === '' || value === null || value === undefined) {
    return DEFAULT_MODEL_RETRY_COUNT
  }
  const n = typeof value === 'number' ? value : Number(value)
  if (!Number.isFinite(n)) return DEFAULT_MODEL_RETRY_COUNT
  return Math.min(
    MODEL_RETRY_COUNT_MAX,
    Math.max(MODEL_RETRY_COUNT_MIN, Math.round(n)),
  )
}
