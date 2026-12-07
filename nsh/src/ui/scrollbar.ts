// 滚动条主题（桌面端 `App.css` 的 `::-webkit-scrollbar`：6pt 宽、thumb 走 `--scrollbar-thumb`、圆角 3）。
//
// ⚠️ 只装一次、全局生效（`Scrollbar.setTheme` 的文档：「for every view once the app sets it」）——
// 所以不需要逐个 `Scroll` / `List` 传 `scrollbar` prop，也不必封一层 `ui/scroll` 包装：
// 那样每个用法外面多一层，而真正的样式仍然只有这一份。
//
// ⚠️ **2026-12 实测：这套主题在 Windows 开发宿主上不画条**（`src/dev/shots.test.tsx` 的
// 「滚动条」用例）。三种写法都试过 —— 全局 `setTheme`、`mode: 'always'`、`List` 上直接
// `scrollbar={SCROLLBAR_THEME}` —— 静止滚动的列表右缘都是空白（不是「没生效退回平台默认」，
// 而是**一条都没有**：nsh 在这条后端上用覆盖式指示器，且只在它自己的时机画）。
// 保留这份配置的理由：它是纯声明、无副作用，换平台或底座升级后可能就生效了；
// 但**不要**据此认为「滚动条已对齐桌面端」—— 那件事仍未做到（19 §6）。

import { Scrollbar } from 'nsh/base'
import type { ScrollbarTheme } from 'nsh/base'
import { color } from './tokens'

/** 轨道宽（滚到底的那一条）：bar 12 − 两侧内距 3 × 2 = thumb 6。 */
const BAR_WIDTH = 12
const THUMB_WIDTH = 6

export const SCROLLBAR_THEME: ScrollbarTheme = {
  // 只在滚动 / 悬停时出现：常显的那条在消息流右侧会跟着正文抢视线（桌面端也是滚时才见）
  mode: 'scrolling',
  // 底座默认 enter / exit 都是 0（硬切）。这里给一点淡入淡出，静止 1.2s 后收起
  motion: { idle: 1200, enter: 120, exit: 200 },
  vertical: {
    style: { width: BAR_WIDTH, paddingHorizontal: (BAR_WIDTH - THUMB_WIDTH) / 2 },
    thumbStyle: { width: THUMB_WIDTH, borderRadius: 3, backgroundColor: color('scrollbar-thumb') },
  },
  horizontal: {
    style: { height: BAR_WIDTH, paddingVertical: (BAR_WIDTH - THUMB_WIDTH) / 2 },
    thumbStyle: { height: THUMB_WIDTH, borderRadius: 3, backgroundColor: color('scrollbar-thumb') },
  },
}

/** 装上这条主题（`App.tsx` 挂载前调一次）。 */
export function installScrollbarTheme(): void {
  Scrollbar.setTheme(SCROLLBAR_THEME)
}
