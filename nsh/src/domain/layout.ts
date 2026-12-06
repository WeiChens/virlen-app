// 布局判据（M7 §6）：桌面双栏 / 单列，侧栏多宽。
//
// 抽成纯函数而不是写在 `App.tsx` 的 JSX 里，是因为它能被用例钉住 ——
// 「窗口拖窄了右侧正文被挤成一条」这种问题，只有在断言里才会被看见。

/** 双栏所需的最小窗口宽度：再窄的话 220 侧栏 + 正文一行放不下。 */
export const SPLIT_MIN_WIDTH = 700
/** 侧栏的两档宽度与切换点。 */
export const SIDEBAR_WIDE = 280
export const SIDEBAR_NARROW = 220
export const SIDEBAR_WIDE_FROM = 1000

export type Layout = 'two-column' | 'single'

/**
 * 用哪种骨架。
 *
 * 桌面才谈得上双栏：手机上左右并排等于两边都看不清（计划 §6）。
 */
export function layoutFor(desktop: boolean, width: number): Layout {
  return desktop && width >= SPLIT_MIN_WIDTH ? 'two-column' : 'single'
}

/** 侧栏宽度（只在双栏时有意义）。 */
export function sidebarWidthFor(width: number): number {
  return width >= SIDEBAR_WIDE_FROM ? SIDEBAR_WIDE : SIDEBAR_NARROW
}
