// 把主题色落到界面上（唯一入口）。
//
// 为什么单独一层而不是直接在 `accent.ts` 里 `setTheme`：`accent.ts` 是纯派生（有单测、
// 不碰框架），副作用集中在这里；**设置页的即时预览与启动时读设置走同一个入口**，
// 两处各写一遍的话，预览看到的色与重开后的色可能不是同一条路径算出来的。

import { setTheme } from 'nsh'
import { themeWithAccent } from './accent'

/** 应用到界面：空串 / 非法值 → 回到构建时那份主题（`setTheme(null)`）。 */
export function applyAccentColor(baseHex: string): void {
  setTheme(themeWithAccent(baseHex))
}
