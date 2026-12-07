// 弹出气泡（桌面端 `.model-dropdown` 那一类「贴着触发器往上弹」的浮层）。
//
// 为什么单独包一层：`nsh/base` 的 `Popover` 只管定位与开合（锚点、点外、Escape、另一侧没
// 空间就翻转、跟随触发器滚动），**长什么样是应用的事** —— 圆角 10、1px 描边、`popover` 底、
// 向上偏的阴影（桌面端 `box-shadow: 0 -4px 30px rgba(0,0,0,.12)`）。这三处以后再出现第二个
// 气泡（快捷输入的弹层）就不用再抄一遍。
//
// 页面只用这一层，不直接 import `nsh/base`（见 `ui/index.ts` 的口径）。

import { Popover as BasePopover } from 'nsh/base'
import type { Align, Placement } from 'nsh/base'
import type { JSX } from 'nsh'
import { color } from './tokens'

export interface PopoverProps {
  open: boolean
  /** 框架那边要求开合（再点触发器、Escape、点外面）：受控值以父层为准。 */
  onOpenChange: (open: boolean) => void
  /** 默认向上：输入区贴着窗口底，向下弹会出界。 */
  placement?: Placement
  align?: Align
  /** 与触发器之间的缝（桌面端 `calc(100% + 6px)`）。 */
  offset?: number
  trigger: JSX.Element
  children: JSX.Element
}

export function Popover(props: PopoverProps) {
  return (
    <BasePopover
      open={props.open}
      onOpenChange={(event) => props.onOpenChange(event.open)}
      placement={props.placement ?? 'top'}
      align={props.align ?? 'start'}
      offset={props.offset ?? 6}
      popupStyle={{
        borderRadius: 10,
        borderWidth: 1,
        borderColor: color('border'),
        backgroundColor: color('popover'),
        // 向上偏的阴影：气泡在触发器上方，光从下面来
        boxShadow: '0 -4px 30px rgba(0, 0, 0, 0.12)',
        overflow: 'hidden',
      }}
      trigger={props.trigger}
    >
      {props.children}
    </BasePopover>
  )
}
