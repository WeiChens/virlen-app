/**
 * 上下文占用口径 —— **单一真源**。
 *
 * 消费方三处（此前各写一份必然分叉，同一会话在手机与电脑上会显示不同百分比）：
 * 桌面 token 环、手机控制接口层（`bridge/host-source.ts::getContext`）、手机推送（`bridge/store-bridge.ts`）。
 *
 * 只依赖 `Message` 与两个协议常量（`COMPRESS_MIN_RATIO` / `DEFAULT_CONTEXT_WINDOW_TOKENS`），
 * 另持有**自动压缩阈值**（百分比，默认 100%）与**上下文硬阈值**（百分比，默认 250%）
 * 的区间与校正 —— 判据与设置页共用同一份，不碰 store，故 UI 与 bridge 可同时引用而不循环依赖。
 */
import { COMPRESS_MIN_RATIO, DEFAULT_CONTEXT_WINDOW_TOKENS, type ContextInfoDTO } from 'virlen-remote'
import type { Message } from '@/types'

export { COMPRESS_MIN_RATIO, DEFAULT_CONTEXT_WINDOW_TOKENS }

/**
 * 取「当前上下文占用」—— 从后往前、命中即止。
 *
 * 两个口径须区分（见 `services/chat/flow.ts::compressContext`）：`uiData.contextTokens` 是压缩后的
 * 上下文大小（本地估算），`usage.totalTokens` 是该轮调用的真实 token。AI 摘要消息的 `usage` 是那次
 * 摘要调用的消耗（prompt 含压缩前全部历史），拿它当占用会显示「压缩后反而更大」，故带 contextTokens 的优先。
 *
 * @returns 无法判定时返回 `null`，调用方不得当成 0。
 */
export function pickContextTokens(messages: readonly Message[]): number | null {
  for (let i = messages.length - 1; i >= 0; i--) {
    const ctx = messages[i].uiData?.contextTokens
    if (typeof ctx === 'number' && ctx > 0) return ctx
    const usage = messages[i].usage
    if (usage) return usage.totalTokens
  }
  return null
}

/** 上下文窗口大小（设置项优先，缺省 200k —— 与协议层常量同源）。 */
export function contextWindowOf(configured?: number): number {
  return configured || DEFAULT_CONTEXT_WINDOW_TOKENS
}

/** 组装协议 DTO（电脑侧唯一的投影点）。 */
export function toContextInfo(
  messages: readonly Message[],
  configuredWindow?: number,
): ContextInfoDTO {
  return {
    tokens: pickContextTokens(messages),
    windowTokens: contextWindowOf(configuredWindow),
  }
}

/** 占用比例（`tokens` 未知时按 0 处理；只用于展示与压缩判据）。 */
export function contextRatio(context: ContextInfoDTO): number {
  if (context.tokens == null || context.windowTokens <= 0) return 0
  return Math.min(context.tokens / context.windowTokens, 1)
}

/** 是否达到「值得压缩」的占用（低于阈值时桌面只提示、电脑侧 RPC 直接拒、手机端不显示按钮，同一条判据）。 */
export function shouldCompress(context: ContextInfoDTO): boolean {
  return (context.tokens ?? 0) > 0 && contextRatio(context) >= COMPRESS_MIN_RATIO
}

// ==================== 自动压缩阈值 ====================

/** 自动压缩阈值的合法区间（百分比口径：100% = 设置里的上下文窗口，即 token 环满环） */
export const AUTO_COMPRESS_THRESHOLD_MIN = 1
export const AUTO_COMPRESS_THRESHOLD_MAX = 100
/** 默认阈值 100% —— 与「满环才压」的历史行为一致 */
export const DEFAULT_AUTO_COMPRESS_THRESHOLD = 100

/**
 * 校正阈值：取整并夹到 [1, 100]；非数字 / `NaN` 回默认。
 *
 * 设置页的输入框允许用户敲任何东西（空串、负号、小数），校正只在**提交时**做一次，
 * 判据侧也过一遍 —— 表里被手改成 0 或 300 时不能让自动压缩退化成「每轮都压」或「永不压」。
 */
export function normalizeAutoCompressThreshold(value: unknown): number {
  const n = typeof value === 'number' ? value : Number(value)
  if (!Number.isFinite(n)) return DEFAULT_AUTO_COMPRESS_THRESHOLD
  return Math.min(
    AUTO_COMPRESS_THRESHOLD_MAX,
    Math.max(AUTO_COMPRESS_THRESHOLD_MIN, Math.round(n)),
  )
}

/**
 * 上下文占用是否达到**自动压缩阈值**（`thresholdPercent` 是百分比，默认 100%）。
 *
 * 与 token 环同一个口径（`tokens / windowTokens`，见 [`contextRatio`]），只是**不截断到 1**：
 * 判定「达到阈值」时截断与否结果相同，但保留原始量级便于埋点上报真实占用。
 * 没有用量数据（`null`）时返回 `false` —— 没有数据就不该假设上下文快满了。
 */
export function isContextOverThreshold(
  context: ContextInfoDTO,
  thresholdPercent: number = DEFAULT_AUTO_COMPRESS_THRESHOLD,
): boolean {
  const tokens = context.tokens
  if (tokens == null || tokens <= 0) return false
  const window = context.windowTokens
  if (window <= 0) return false
  const pct = normalizeAutoCompressThreshold(thresholdPercent)
  return tokens >= (window * pct) / 100
}

// ==================== 上下文硬阈值（超过即终止本轮；自动继续开启时先自动压缩再继续） ====================

/**
 * 上下文硬阈值的合法区间（百分比口径：100% = 设置里的上下文窗口，即 token 环满环）。
 * ⚠️ 与 Rust `agent/context_limit.rs` 的常量逐字一致（铁律 1）：设置页改这份，
 *    引擎侧判据再校正一次（表里可能被手改）。
 */
export const CONTEXT_THRESHOLD_MIN = 1
export const CONTEXT_THRESHOLD_MAX = 1000
/** 默认阈值 250% = 上下文窗口的 2.5 倍（窗口 100K → 阈值 250K） */
export const DEFAULT_CONTEXT_THRESHOLD_PERCENT = 250

/** 校正上下文硬阈值：取整并夹到 [1, 1000]；缺失 / 非数字 / 空串回默认 250%。 */
export function normalizeContextThresholdPercent(value: unknown): number {
  if (value == null || (typeof value === 'string' && value.trim() === '')) {
    return DEFAULT_CONTEXT_THRESHOLD_PERCENT
  }
  const n = typeof value === 'number' ? value : Number(value)
  if (!Number.isFinite(n)) return DEFAULT_CONTEXT_THRESHOLD_PERCENT
  return Math.min(
    CONTEXT_THRESHOLD_MAX,
    Math.max(CONTEXT_THRESHOLD_MIN, Math.round(n)),
  )
}

/** 阈值换算成 token 数（窗口 × 百分比 / 100，四舍五入）—— 与 Rust `threshold_tokens` 同口径。 */
export function contextThresholdTokens(
  windowTokens: number | undefined,
  percent: number,
): number {
  const window = contextWindowOf(windowTokens)
  return Math.round(
    (window * normalizeContextThresholdPercent(percent)) / 100,
  )
}
