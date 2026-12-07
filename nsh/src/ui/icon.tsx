// 图标（M7 §5）：只收本期用到的几个，不搬桌面端那 100+ 个 svg 组件。
//
// 走 SVG 资源而不是字符（`←` / `✓` / `⌄`）：Windows 的 CJK 字体对 `⌄`(U+2304)、
// `✕`(U+2715) 这类符号的覆盖并不齐，缺字形会画成豆腐块 —— 而 SVG 在 nsh 的桌面后端
// 是当**模板**画的（只取 alpha），换成 `tintColor` 就能跟着深浅色走。
//
// `think.svg` 是唯一从桌面端原样搬来的字形（`src/ui/components/icons/ThinkSvg.tsx` 的
// `d` 原封不动，1024 画布）：思考块要与桌面端看起来是同一个图标，重画一个“差不多的脑子”
// 只会两边都不像。其余仍是同族 24 画布的描边图标。

import { Image } from 'nsh'
import type { ImageAsset } from 'nsh'
import { color } from './tokens'
import back from './icons/back.svg'
import check from './icons/check.svg'
import close from './icons/close.svg'
import expand from './icons/expand.svg'
import panel from './icons/panel.svg'
import send from './icons/send.svg'
import stop from './icons/stop.svg'
import think from './icons/think.svg'

const GLYPHS: Record<string, ImageAsset> = { back, check, close, expand, panel, send, stop, think }

export type IconName = 'back' | 'check' | 'close' | 'expand' | 'panel' | 'send' | 'stop' | 'think'

export interface IconProps {
  name: IconName
  /** 边长（点）；默认 16，与正文同高。 */
  size?: number
  /** 已解析的颜色（`token('foreground')`）；默认跟随正文。 */
  color?: string
  testID?: string
}

export function Icon(props: IconProps) {
  return (
    <Image
      src={GLYPHS[props.name]}
      testID={props.testID}
      style={{
        width: props.size ?? 16,
        height: props.size ?? 16,
        tintColor: props.color ?? color('foreground'),
      }}
    />
  )
}
