// @vitest-environment node
/**
 * 上下文硬阈值口径（`domain/usage/context-occupancy.ts`）——
 * 默认 250% × 上下文窗口（100K → 250K）、区间校正、token 换算。
 *
 * ⚠️ 与 Rust `agent/context_limit.rs` 同口径（铁律 1）：默认值 / 区间 / 换算改了要两边一起改。
 */
import { expect, it } from 'vitest'
import {
  CONTEXT_THRESHOLD_MAX,
  CONTEXT_THRESHOLD_MIN,
  DEFAULT_CONTEXT_THRESHOLD_PERCENT,
  contextThresholdTokens,
  normalizeContextThresholdPercent,
} from '@/domain/usage/context-occupancy'

it('默认阈值 = 上下文窗口的 250%（100K → 250K）', () => {
  expect(DEFAULT_CONTEXT_THRESHOLD_PERCENT).toBe(250)
  expect(
    contextThresholdTokens(100_000, DEFAULT_CONTEXT_THRESHOLD_PERCENT),
  ).toBe(250_000)
  expect(
    contextThresholdTokens(200_000, DEFAULT_CONTEXT_THRESHOLD_PERCENT),
  ).toBe(500_000)
})

it('改窗口自动跟随，改百分比即可改阈值', () => {
  expect(contextThresholdTokens(100_000, 300)).toBe(300_000)
  expect(contextThresholdTokens(128_000, 250)).toBe(320_000)
  // 窗口缺省 → 回退默认窗口 200k（与 contextWindowOf 同一兜底）
  expect(contextThresholdTokens(undefined, 250)).toBe(500_000)
})

it('校正：取整并夹到 [1, 1000]', () => {
  expect(normalizeContextThresholdPercent(0)).toBe(CONTEXT_THRESHOLD_MIN)
  expect(normalizeContextThresholdPercent(-5)).toBe(CONTEXT_THRESHOLD_MIN)
  expect(normalizeContextThresholdPercent(99_999)).toBe(CONTEXT_THRESHOLD_MAX)
  expect(normalizeContextThresholdPercent(250.4)).toBe(250)
  expect(normalizeContextThresholdPercent(250.6)).toBe(251)
  expect(normalizeContextThresholdPercent('300')).toBe(300)
})

it('缺失 / 非数字 / 空串回默认 250（不会退化成 1% 而每轮都停）', () => {
  for (const dirty of [undefined, null, NaN, 'abc', '', '   ']) {
    expect(normalizeContextThresholdPercent(dirty)).toBe(
      DEFAULT_CONTEXT_THRESHOLD_PERCENT,
    )
  }
})
