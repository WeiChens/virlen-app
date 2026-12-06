// 控件层的样式常量（M7 §4）。
//
// 两条纪律落在这里：
// 1. **颜色只用语义名**：类名（`bg-card` / `text-muted-foreground`）或 `var(--token)`。
//    页面与控件里不出现十六进制 / RGBA —— 只有走变量，深浅色切换才不用重渲染。
// 2. **圆角只有一个源**：theme.json 的 `theme.radius`。外层卡片用它，嵌套元素收 2pt
//    （外圆内更圆会显得脏）。
//
// 圆角取的是 `token('radius')` 的**数值**而不是 `var(--radius)`：`borderRadius` 是
// `number`，它与深浅色无关，不需要跟着主题重算。

import { token } from 'nsh'

/** 主圆角（theme.json 的 `theme.radius`）。 */
export const RADIUS = token('radius')

/** 嵌套元素（选项行、确认面板）的圆角：比外层收 2pt，最小 2。 */
export const RADIUS_INNER = Math.max(RADIUS - 2, 2)

/** 单列内容列的最大宽度：平板与桌面右栏都封顶，一行才不会长到读不动。 */
export const CONTENT_MAX_WIDTH = 720

/** 桌面双栏时左侧会话列表的宽度。 */
export const SIDEBAR_WIDTH = 280
