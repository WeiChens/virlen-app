// 动效（M7 §7；B1 地基按 docs/nsh-client/ui-parity/05-motion.md 补齐令牌）。
//
// 三条口径：
// 1. 入口动效一律走 `createMotion({ enter })` —— 它**尊重系统的 reduce motion**
//    （用户要求减少动效时，值直接落到终点）。不要写 `ignoreReduceMotion`。
// 2. 循环动效（呼吸 / 涟漪 / 波浪 / 光标）走 `AnimatedValue.keyframes()` ——
//    **它不尊重 reduce motion**，调用方必须先 `if (reduceMotion()) return`，
//    并且减动效时静态形态仍要看得见（竖线是一条静止的竖线，不是消失）。
// 3. 时长与曲线只从这里取（桌面端的五档 + 四种曲线），页面里不写裸毫秒。
//
// 为什么不用 `motions.<preset>`：预设的时长与位移是 nsh 定的，而这里的令牌是
// **本项目的数**（100/120/150/200/300ms、Cubic(.16,1,.3,1)、6pt），
// 两套数字同时存在必然有一处写着写着就不一致了。

import { createMotion } from 'nsh'
import type { Easing, Motion } from 'nsh'

/**
 * 时长五档（桌面端 transition 的取值，见 05 篇 §1 规则 2）。
 * 日常 UI 的动效全部落在 100–300ms 之间，超出这个范围的多半是写错了。
 */
export const DURATION = {
  /** 「立刻」：菜单项 / 下拉项的悬停底 */
  instant: 100,
  /** 最快一档：图标按钮背景、清除键、关闭键 */
  fast: 120,
  /** 最常用：几乎全部悬停变色、按钮透明度、tooltip 淡入 */
  base: 150,
  /** 「有东西在变形状」：抽屉滑入、tab 下划线、圆点变色 */
  shape: 200,
  /** 大的位置变化：弹窗内容、侧栏拖宽结束后 */
  large: 300,
} as const

/**
 * 曲线四种（桌面端归纳）。`pop` 是弹层的「弹出感」：
 * nsh 的 `easing` 直接收贝塞尔数组，所以能逐字对齐，不需要近似。
 */
export const EASING = {
  /** 淡入淡出、颜色过渡（绝大多数） */
  base: 'ease' as Easing,
  /** 入场（元素「落位」） */
  out: 'easeOut' as Easing,
  /** 呼吸 / 循环动画 */
  inOut: 'easeInOut' as Easing,
  /** 弹层入场：快速起步后长尾收敛（桌面端 cubic-bezier(.16,1,.3,1)） */
  pop: [0.16, 1, 0.3, 1] as Easing,
} as const

/** 新内容入场：淡入 120ms + 上移 6pt。 */
export function enterMotion(): Motion {
  return createMotion({
    enter: { keyframes: { opacity: [0, 1], translateY: [6, 0] }, duration: 120, easing: EASING.out },
  })
}

/** 展开 / 折叠那一类「同一位置变高」的过渡：淡入 220ms（高度动画见 DESIGN.md 的偏差说明）。 */
export function expandMotion(): Motion {
  return createMotion({
    enter: { keyframes: { opacity: [0, 1] }, duration: 220, easing: EASING.out },
  })
}

/**
 * 欢迎态 logo 入场（桌面端 `welcome-logo-show`）：scale 0.8 → 1.1 → 1 + 淡入，500ms。
 * 只用在欢迎页那一个 logo 上，别当通用入场用（500ms 对普通卡片太慢）。
 */
export function logoInMotion(): Motion {
  return createMotion({
    enter: {
      keyframes: { opacity: [0, 1], scale: [0.8, 1.1, 1] },
      duration: 500,
      easing: EASING.inOut,
    },
  })
}

/**
 * 「还在进行中」的呼吸（`motion.pulse`，DESIGN.md §5）：透明度 1 → 0.3 → 1，一轮 1500ms。
 *
 * 只给**有生命迹象**的东西用（正在思考的那条竖线），不是装饰：屏幕上一点动静都没有时，
 * 读者会以为它卡住了。什么时候开、什么时候停由调用方决定 —— `keyframes` 是循环的，
 * 挂着不停就是每一条历史消息都在闪。
 */
export const PULSE_MS = 1500

/** 与 `PULSE_MS` 配套的关键帧（透明度在两个极值之间走）。 */
export const PULSE_KEYFRAMES = [
  { offset: 0, value: 1 },
  { offset: 0.5, value: 0.3 },
  { offset: 1, value: 1 },
]

/**
 * 侧栏「在忙」的圆点（桌面端 `dotPulse`）：scale 1 → 0.85 + 透明度 1 → 0.6，1.5s ease-in-out 无限。
 * 与 `RIPPLE_*` 叠在同一个 14×14 盒子上用（圆点在里、涟漪在外）。
 */
export const DOT_PULSE_MS = 1500

export const DOT_PULSE_SCALE = [
  { offset: 0, value: 1 },
  { offset: 0.5, value: 0.85 },
  { offset: 1, value: 1 },
]

export const DOT_PULSE_OPACITY = [
  { offset: 0, value: 1 },
  { offset: 0.5, value: 0.6 },
  { offset: 1, value: 1 },
]

/**
 * 涟漪环（桌面端 `ringRipple`）：scale 0.8 → 1.3、透明度 0.6 → 0，1.5s ease-out 无限。
 *
 * ⚠️ 终点与起点不一样是**故意的**：循环时会从最后一帧跳回第一帧，
 * 那个跳变恰好是「扩散消失后重新出现」的预期效果。不要改成往返。
 */
export const RIPPLE_MS = 1500

export const RIPPLE_SCALE = [
  { offset: 0, value: 0.8 },
  { offset: 1, value: 1.3 },
]

export const RIPPLE_OPACITY = [
  { offset: 0, value: 0.6 },
  { offset: 1, value: 0 },
]

/**
 * 波浪字「AI 正在…」（桌面端 `workingWaveChar`）：单字上下呼吸，0.7s 一个来回，
 * 相邻字错开 80ms 形成波浪。
 *
 * 相位真的能做（nsh 的 `keyframes` 有 `delay`），所以不要退化成「整行一起呼吸」——
 * 没有相位差的上下浮动看起来像坏了。
 */
export const WAVE_MS = 700

export const WAVE_STEP_MS = 80

export const WAVE_KEYFRAMES = [
  { offset: 0, value: 0 },
  { offset: 0.5, value: -6 },
  { offset: 1, value: 0 },
]

/** 第 `index` 个字的循环 timing（相位 = index × 80ms）。 */
export function waveTiming(index: number): { duration: number; delay: number; iterations: 'infinite'; easing: Easing } {
  return {
    duration: WAVE_MS,
    delay: index * WAVE_STEP_MS,
    iterations: 'infinite',
    easing: EASING.inOut,
  }
}

/**
 * 流式光标（桌面端 `blink`）：亮一会儿 → 快速灭 → 再亮，一轮 1.2s。
 * **不是均匀闪烁**：0.4 → 0.5 之间灭掉，0.6 才回来。
 */
export const BLINK_MS = 1200

export const BLINK_KEYFRAMES = [
  { offset: 0, value: 1 },
  { offset: 0.4, value: 1 },
  { offset: 0.5, value: 0 },
  { offset: 0.6, value: 0 },
  { offset: 1, value: 1 },
]

/**
 * 转圈（桌面端 `retrying-spin` / `searchSpin` / `msg-jump-spin`）：0.8s linear 无限。
 *
 * 桌面端是把「三边实、一边虚的圆」转起来；nsh 画不了那样的圆，
 * 所以转的是**一个图标**（`Icon name="refresh"` 一类），角度 0 → 360。
 */
export const SPIN_MS = 800

/** 转圈用的关键帧（0 → 360 度，配 `iterations: 'infinite'` + `linear`）。 */
export const SPIN_KEYFRAMES = [
  { offset: 0, value: '0deg' },
  { offset: 1, value: '360deg' },
]

/**
 * 压缩中的 token 环（桌面端 `.token-ring.compacting` 的 `compacting-anim`）：
 * 3s 一轮 —— 转到 1800 度（正好 5 圈，循环回起点看不出来），中途放大到 1.1。
 *
 * 角度用**数值**而不是 `'1800deg'`：`createAnimatedValue` 只收 number 初值，
 * 角度到点数的换算留在组件里（`transform: [{ rotate: `${v}deg` }]`）。
 */
export const RING_SPIN_MS = 3000

export const RING_SPIN_KEYFRAMES = [
  { offset: 0, value: 0 },
  { offset: 0.5, value: 520 },
  { offset: 1, value: 1800 },
]

export const RING_BREATH_KEYFRAMES = [
  { offset: 0, value: 1 },
  { offset: 0.5, value: 1.1 },
  { offset: 1, value: 1 },
]

/** 与上面两条配对的 timing（桌面端 `3s infinite`，曲线按两段 ease-in-out 近似）。 */
export const RING_SPIN_TIMING = {
  duration: RING_SPIN_MS,
  iterations: 'infinite' as const,
  easing: EASING.inOut,
}
