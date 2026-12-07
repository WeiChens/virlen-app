// 动效（M7 §7）：三档令牌 + 一条「reduce motion 一律退化」的口径。
//
// `createMotion({ enter })` 在创建时就播放，并且**尊重系统的 reduce motion**
// （nsh 的语义：用户要求减少动效时，值直接落到终点，不动画）—— 所以这里不需要
// `if (reduceMotion())` 分支，也不许加 `ignoreReduceMotion`（那会绕开无障碍设置）。
//
// 为什么不用 `motions.<preset>`：预设的时长与位移是 nsh 定的，而 DESIGN.md 的
// `motion.enter` / `motion.exit` 是**本项目的**令牌（120/160/220ms、6pt），
// 两套数字同时存在必然有一处写着写着就不一致了。

import { createMotion } from 'nsh'
import type { Motion } from 'nsh'

/** 新内容入场：淡入 120ms + 上移 6pt。 */
export function enterMotion(): Motion {
  return createMotion({
    enter: { keyframes: { opacity: [0, 1], translateY: [6, 0] }, duration: 120, easing: 'easeOut' },
  })
}

/** 展开 / 折叠那一类「同一位置变高」的过渡：淡入 220ms（高度动画见 DESIGN.md 的偏差说明）。 */
export function expandMotion(): Motion {
  return createMotion({
    enter: { keyframes: { opacity: [0, 1] }, duration: 220, easing: 'easeOut' },
  })
}

/**
 * 「还在进行中」的呼吸（`motion.pulse`，DESIGN.md §5）：透明度 1 → 0.3 → 1，一轮 1500ms。
 *
 * 只给**有生命迹象**的东西用（正在思考的那条竖线），不是装饰：屏幕上一点动静都没有时，
 * 读者会以为它卡住了。什么时候开、什么时候停由调用方决定 —— `keyframes` 是循环的，
 * 挂着不停就是每一条历史消息都在闪。减动效时调用方**不该调它**（静态的竖线仍然看得见）。
 */
export const PULSE_MS = 1500

/** 与 `PULSE_MS` 配套的关键帧（透明度在两个极值之间走）。 */
export const PULSE_KEYFRAMES = [
  { offset: 0, value: 1 },
  { offset: 0.5, value: 0.3 },
  { offset: 1, value: 1 },
]
