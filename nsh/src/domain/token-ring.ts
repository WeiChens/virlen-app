// 上下文占用环的两条口径（15 篇 §3.5）：三档用量阈值与「可见弧长」。
//
// 为什么放在 domain 而不是控件里：这两条是**口径**，不是外观 ——
// 桌面端 token 环（`src/ui/pages/chat/components/input/token-ring.tsx`）就是拿这组数换色、
// 拿这条补偿画弧。阈值写两份必然有一处漂，而漂了的观感是「黄色出现得比桌面端早一截」。
//
// 颜色**名字**留在这里（`primary` / `warning` / `error` 是 theme.json 的 token 名），
// 具体色值与 Canvas 的描边写法在 `ui/token-ring.tsx`。

/** 环的直径 / 线宽（桌面端 `RING_SIZE` / `RING_STROKE`）。 */
export const RING_SIZE = 30
export const RING_STROKE = 4

/** 用量颜色阈值（桌面端 `RING_WARN_RATIO` / `RING_CRITICAL_RATIO`；比较是**严格大于**）。 */
export const RING_WARN_RATIO = 0.6
export const RING_CRITICAL_RATIO = 0.8

/** 环的颜色档（就是三个 token 名，控件直接拿去取色）。 */
export type RingTint = 'primary' | 'warning' | 'error'

/** 用量越高越警示（与桌面端 `ringColor` 同一分界）。 */
export function ringTint(ratio: number): RingTint {
  if (ratio > RING_CRITICAL_RATIO) return 'error'
  if (ratio > RING_WARN_RATIO) return 'warning'
  return 'primary'
}

/**
 * 进度弧的扫过角度（弧度，0 起于 12 点顺时针）。
 *
 * 圆头端帽各向外扩半个线宽（合起来一个线宽），所以可见弧长要先减掉一个线宽 ——
 * 与桌面端 `dashOffset = rawGap + RING_STROKE` 是同一件事：满环时首尾刚好接上、不被端帽叠粗。
 * 占用太小时扫过角被补偿吃光，与桌面端一样**什么都不画**（不是画一个点）。
 *
 * 满环直接给整圈：那时端帽切成 `butt`（见 `ui/token-ring.tsx`），再减补偿会差出一小段缺口。
 */
export function ringSweep(
  ratio: number,
  size: number = RING_SIZE,
  stroke: number = RING_STROKE,
): number {
  const clamped = Math.max(0, Math.min(ratio, 1))
  const full = Math.PI * 2
  if (clamped >= 1) return full
  const circumference = Math.PI * (size - stroke)
  return Math.max(0, clamped * full - (stroke / circumference) * full)
}
