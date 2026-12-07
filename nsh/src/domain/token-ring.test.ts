// 占用环的两条口径（15 篇 §3.5）：阈值分界与「可见弧长」的端帽补偿。
//
// 这两条与桌面端（`token-ring.tsx` 的 `ringColor` / `dashOffset`）必须同一组数 ——
// 漂了的表现是「黄色出现得比桌面端早一截」「62% 看起来像 57%」，都不报错。

import { expect, test } from 'nsh/test'
import { RING_CRITICAL_RATIO, RING_WARN_RATIO, ringSweep, ringTint } from './token-ring'

test('环的三档颜色：60% / 80% 是**严格大于**（与桌面端比较符一致）', () => {
  expect(ringTint(0)).toBe('primary')
  expect(ringTint(RING_WARN_RATIO)).toBe('primary')
  expect(ringTint(RING_WARN_RATIO + 0.01)).toBe('warning')
  expect(ringTint(RING_CRITICAL_RATIO)).toBe('warning')
  expect(ringTint(RING_CRITICAL_RATIO + 0.01)).toBe('error')
  // 超过 100% 也算危险（引擎给的 percent 可能大于 100）
  expect(ringTint(1.4)).toBe('error')
})

test('可见弧长：满环是整圈（不减补偿）；越接近满环越接近整圈', () => {
  const full = Math.PI * 2
  expect(ringSweep(1)).toBe(full)
  // 超出 100% 也按满环画（比例先夹到 1）
  expect(ringSweep(1.4)).toBe(full)

  // 30×30 / 线宽 4：一圈周长 π×26，补偿一个线宽 = 4 / 81.68 圈 ≈ 0.308 弧度
  const trim = (4 / (Math.PI * 26)) * full
  expect(Math.abs(ringSweep(0.5) - (full * 0.5 - trim)) < 1e-9).toBe(true)
  // 单调：占用越高弧越长
  expect(ringSweep(0.7)).toBeGreaterThan(ringSweep(0.3))
})

test('可见弧长：占用小到被端帽补偿吃光就画 0（与桌面端一样不画一个点）', () => {
  expect(ringSweep(0)).toBe(0)
  // 补偿占一圈的 4.9%：1% 的占用不够两个端帽
  expect(ringSweep(0.01)).toBe(0)
  expect(ringSweep(0.02)).toBe(0)
  // 5% 之后才开始有可见弧
  expect(ringSweep(0.06)).toBeGreaterThan(0)
})
