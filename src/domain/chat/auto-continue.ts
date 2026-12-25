/**
 * 自动继续（auto-continue）的前端口径 —— 与 Rust `agent/auto_continue.rs` / `agent/types.rs` 逐字一致（铁律 1）。
 *
 * **会话级配置（按会话隔离）**：开关 / 最多继续次数 / 结束条件提示词存在会话上
 * （`Session.autoContinue`，Rust `AutoContinuePrefs`），每个会话各存一份、互不影响：
 * - `enabled`（bool，默认关）；
 * - `maxRounds`（int，默认 30，区间 1–100）；
 * - `stopPrompt`（string，默认空 = 用 Rust 侧默认「结束条件提示词」）。
 *
 * 全局 `app_settings` 只剩压缩触发线 / 默认压缩方式（Rust 引擎读）。
 * 触发线 / 60% 强制摘要规则全在 Rust 侧（引擎判定），前端只做输入校正与展示，不另算一套。
 */
import type { AutoContinueSettings, Session } from '@/types'

/** 最大继续次数的合法区间 */
export const AUTO_CONTINUE_MAX_ROUNDS_MIN = 1
export const AUTO_CONTINUE_MAX_ROUNDS_MAX = 100
/** 默认最多继续 30 次（与 Rust `DEFAULT_AUTO_CONTINUE_MAX_ROUNDS` 同值） */
export const DEFAULT_AUTO_CONTINUE_MAX_ROUNDS = 30

/**
 * 校正最大继续次数：取整并夹到 [1, 100]；非数字 / `NaN` 回默认。
 *
 * 设置浮层的输入框允许用户敲任何东西（空串、负号、小数），校正只在提交时做一次，
 * 引擎侧判据也会再校正一次（表里可能被手改）。
 */
export function normalizeAutoContinueMaxRounds(value: unknown): number {
  // 空串 / null / undefined 是「没填」而不是 0（`Number('') === 0` 会被夹成 1，误导用户）
  if (value === null || value === undefined) return DEFAULT_AUTO_CONTINUE_MAX_ROUNDS
  if (typeof value === 'string' && value.trim() === '') return DEFAULT_AUTO_CONTINUE_MAX_ROUNDS
  const n = typeof value === 'number' ? value : Number(value)
  if (!Number.isFinite(n)) return DEFAULT_AUTO_CONTINUE_MAX_ROUNDS
  return Math.min(
    AUTO_CONTINUE_MAX_ROUNDS_MAX,
    Math.max(AUTO_CONTINUE_MAX_ROUNDS_MIN, Math.round(n)),
  )
}

/** 归一化后的会话级自动继续配置（缺省字段已补默认值） */
export type AutoContinueConfig = Required<AutoContinueSettings>

/** 默认自动继续配置（关 / 30 / 空串）—— 与 Rust `AutoContinuePrefs::default` 同一份口径 */
export function defaultAutoContinue(): AutoContinueConfig {
  return {
    enabled: false,
    maxRounds: DEFAULT_AUTO_CONTINUE_MAX_ROUNDS,
    stopPrompt: '',
  }
}

/**
 * 归一化会话级配置：`enabled` 只认布尔 `true`（缺省 / 脏值按关）；`maxRounds` 走
 * [`normalizeAutoContinueMaxRounds`]（缺省 30，夹 1–100）；`stopPrompt` 非字符串按空串。
 */
export function normalizeAutoContinue(raw?: AutoContinueSettings | null): AutoContinueConfig {
  return {
    enabled: raw?.enabled === true,
    maxRounds: normalizeAutoContinueMaxRounds(raw?.maxRounds),
    stopPrompt: typeof raw?.stopPrompt === 'string' ? raw.stopPrompt : '',
  }
}

/** 取某个会话的自动继续配置（缺省 / 老会话没有该字段 → 默认：关 / 30 / 空串） */
export function autoContinueOf(
  session: Pick<Session, 'autoContinue'> | undefined | null,
): AutoContinueConfig {
  return normalizeAutoContinue(session?.autoContinue)
}
