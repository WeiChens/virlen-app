// 弹出菜单（M7 §5 的补充）：右键菜单与「更多」按钮共用一个外观。
//
// 底座是 `nsh/base` 的 `ContextMenu` / `MenuItem` —— 弹出定位（右键在指针处、键盘在触发位下方）、
// 点外面 / Escape 关闭、焦点与屏幕阅读器的 menu 语义都由它保证；这里只回答「弹出来长什么样」。
//
// 动作是**数据**（`MenuAction[]`），不是拼好的 JSX：菜单项每次打开重新造，页面只需说清有哪几条。

import { ContextMenu as BaseContextMenu, MenuItem } from 'nsh/base'
import { Text } from 'nsh'
import type { JSX } from 'nsh'
import { RADIUS_SM, RADIUS_XS, color, font, shadowMd } from './tokens'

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
        // 桌面端 `.context-menu { min-width: 132; padding: 4; border-radius: 6 }`
        minWidth: 132,
        padding: 4,
        borderRadius: RADIUS_SM,
        borderWidth: 1,
        borderColor: color('border'),
        // 浮层才有投影（04 篇 §4.2）：菜单是浮在内容上方的东西
        boxShadow: shadowMd(),
      }}
    >
      {props.actions().map((action) => (
        <MenuItem
          disabled={action.disabled}
          destructive={action.destructive}
          onSelect={action.onSelect}
          style={{
            // 桌面端 `.context-menu-item { padding: 5px 10px; border-radius: 4 }`
            paddingHorizontal: 10,
            paddingVertical: 5,
            borderRadius: RADIUS_XS,
          }}
          hoverStyle={{
            backgroundColor: color(action.destructive ? 'danger-soft' : 'accent'),
          }}
        >
          {/*
           * 危险项用 danger（文字色），不是 destructive（实心按钮底）—— 见 02 篇 §3 第 9 条。
           * 禁用项：文字转三级色，**不降透明度** —— 半透明文字在浅底上会跌破对比度（桌面端特意注明过）。
           */}
          <Text
            style={{
              fontSize: font('sm'),
              color: action.disabled
                ? color('muted-foreground-weak')
                : color(action.destructive ? 'danger' : 'foreground'),
            }}
          >
            {action.label}
          </Text>
        </MenuItem>
      ))}
    </BaseContextMenu>
  )
}
