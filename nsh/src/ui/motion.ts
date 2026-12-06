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
