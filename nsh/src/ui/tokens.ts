// 控件层的外观常量（M7 §4）。
//
// ⚠️ 颜色**不许**写 `var(--token)`：nsh 的样式值是按颜色解析的，`var(...)` 会被当成
// 非法值**静默丢弃**（只在无头日志里留一行 `warn invalid value for style`），
// 页面看起来就是「什么都没上色」。两种合法写法只有：
// - 类名（`bg-card` / `text-muted-foreground`）—— 深浅色切换由引擎解析变量，不用重渲染；
// - `token('card')` —— 已解析成真实颜色，用在类名表达不了的地方（图标 tintColor、描边色）。
// 十六进制仍然只允许出现在 theme.json 里。

import { token } from 'nsh'

/** 主题 token 的名字（`token()` 的参数）。 */
export type TokenName = Parameters<typeof token>[0]

/** 颜色型 token（去掉 `radius` 这类数值 token：`token()` 的返回类型是两者之并）。 */
export type ColorToken = Exclude<TokenName, 'radius'>

/** 取一个已解析的颜色。类名表达不了的地方（图标 tintColor、描边、光标）才用它。 */
export function color(name: ColorToken): string {
  return token(name) as string
}

/** 主圆角（theme.json 的 `theme.radius`）。 */
export const RADIUS = token('radius')

/** 嵌套元素（选项行、确认面板）的圆角：比外层收 2pt，最小 2。 */
export const RADIUS_INNER = Math.max(RADIUS - 2, 2)

/** 单列内容列的最大宽度：平板与桌面右栏都封顶，一行才不会长到读不动。 */
export const CONTENT_MAX_WIDTH = 720

/**
 * 等宽字体族（diff 块、需要对齐的代码片段用）：从本机常见等宽字体往下落，
 * 最后落到通用的 `monospace`。**别在页面里手写字体名** —— 换字体只改这一处。
 */
export const MONO_FONT = "Cascadia Mono, Consolas, Menlo, 'DejaVu Sans Mono', monospace"
