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

/**
 * 本机模式侧栏（可拖宽的那一条）的三档：默认 260 与桌面端 `getStoredWidth()` 同一个数，
 * 180 / 500 是桌面端拖动时的夹取范围（再窄放不下一行标题，再宽正文就没位置了）。
 */
export const HOST_SIDEBAR_DEFAULT_WIDTH = 260
export const HOST_SIDEBAR_MIN_WIDTH = 180
export const HOST_SIDEBAR_MAX_WIDTH = 500

/** 把存下来的宽度夹回可用范围：旧配置 / 手改 JSON / 换了显示器都可能给出越界值。 */
export function clampHostSidebarWidth(width: number): number {
  if (!Number.isFinite(width)) return HOST_SIDEBAR_DEFAULT_WIDTH
  return Math.min(HOST_SIDEBAR_MAX_WIDTH, Math.max(HOST_SIDEBAR_MIN_WIDTH, Math.round(width)))
}
