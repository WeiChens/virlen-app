// 弹出菜单（M7 §5 的补充）：右键菜单与「更多」按钮共用一个外观。
//
// 底座是 `nsh/base` 的 `ContextMenu` / `MenuItem` —— 弹出定位（右键在指针处、键盘在触发位下方）、
// 点外面 / Escape 关闭、焦点与屏幕阅读器的 menu 语义都由它保证；这里只回答「弹出来长什么样」。
//
// 动作是**数据**（`MenuAction[]`），不是拼好的 JSX：菜单项每次打开重新造，页面只需说清有哪几条。

import { ContextMenu as BaseContextMenu, MenuItem } from 'nsh/base'
import { Text } from 'nsh'
import type { JSX } from 'nsh'
import { RADIUS, RADIUS_INNER, color } from './tokens'

export interface MenuAction {
  label: string
  /** 破坏性动作（删除）：红字 + 红色悬停底。 */
  destructive?: boolean
  disabled?: boolean
  onSelect: () => void
}

export interface ContextMenuProps {
  /** 右键（或长按）在它上面弹出的那个视图。 */
  trigger: JSX.Element
  /** 逐条动作；**每次打开现取**（`session` 这类入参要跟着行当前的数据走）。 */
  actions: () => readonly MenuAction[]
  /**
   * 受控开合：给按钮 / 键盘第二条入口用。
   *
   * ⚠️ 右键菜单本身**不**看点击：左键按trigger 不会开菜单。要让一颗按钮把菜单叫出来，
   * 只能自己改 `open`（这时它按键盘的方式开在 trigger 下方）。
   */
  open?: boolean | null
  onOpenChange?: (open: boolean) => void
  /** 它真关了（自己关 / 选了一项 / 点外面）：受控时把 `open` 跟着放下来。 */
  onClose?: () => void
  testID?: string
}

export function ContextMenu(props: ContextMenuProps) {
  return (
    <BaseContextMenu
      testID={props.testID}
      open={props.open}
      onOpenChange={(event) => props.onOpenChange?.(event.open)}
      onClose={() => props.onClose?.()}
      trigger={props.trigger}
      popupClass="bg-popover"
      popupStyle={{
        minWidth: 168,
        padding: 4,
        borderRadius: RADIUS,
        borderWidth: 1,
        borderColor: color('border'),
      }}
    >
      {props.actions().map((action) => (
        <MenuItem
          disabled={action.disabled}
          destructive={action.destructive}
          onSelect={action.onSelect}
          style={{
            paddingHorizontal: 10,
            paddingVertical: 7,
            borderRadius: RADIUS_INNER,
          }}
          hoverStyle={{
            backgroundColor: color(action.destructive ? 'destructive-soft' : 'accent'),
          }}
        >
          <Text style={{ fontSize: 13, color: color(action.destructive ? 'destructive' : 'foreground') }}>
            {action.label}
          </Text>
        </MenuItem>
      ))}
    </BaseContextMenu>
  )
}
