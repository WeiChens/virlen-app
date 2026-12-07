// 布局判据：本机模式侧栏（可拖宽的那一条）的宽度与夹取。
//
// 抽成纯函数而不是写在 `host/index.tsx` 的 JSX 里，是因为它能被用例钉住 ——
// 「拖到 0 宽把正文挤没」这种问题，只有在断言里才会被看见。

/**
 * 三档：默认 260 与桌面端 `getStoredWidth()` 同一个数，180 / 500 是桌面端拖动时的夹取范围
 * （再窄放不下一行标题，再宽正文就没位置了）。
 */
export const HOST_SIDEBAR_DEFAULT_WIDTH = 260
export const HOST_SIDEBAR_MIN_WIDTH = 180
export const HOST_SIDEBAR_MAX_WIDTH = 500

/** 把存下来的宽度夹回可用范围：旧配置 / 手改 JSON / 换了显示器都可能给出越界值。 */
export function clampHostSidebarWidth(width: number): number {
  if (!Number.isFinite(width)) return HOST_SIDEBAR_DEFAULT_WIDTH
  return Math.min(HOST_SIDEBAR_MAX_WIDTH, Math.max(HOST_SIDEBAR_MIN_WIDTH, Math.round(width)))
}
