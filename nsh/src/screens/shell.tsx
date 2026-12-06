// 外壳骨架（M7 §6）：单列（手机 / 平板）与双栏（桌面）两种。
//
// 为什么单独一个文件：`App.tsx` 与无头用例（`src/dev/sessions-harness.tsx`）**必须**是
// 同一份骨架 —— 否则用例里断言的 x/y 与页面上真正画出来的不是一套东西，
// 而「用例绿、真机错位」正是最贵的那种错。
//
// 用取值函数（`() => …`）而不是元素：双栏的右栏要跟着「当前会话」换，取值必须发生在绑定里。

import { View, token } from 'nsh'
import type { JSX } from 'nsh'
import { copy } from '../domain/copy'
import { EmptyState, Screen } from '../ui'

export interface ShellProps {
  /** 双栏（桌面且够宽）；判据在 `domain/layout.ts`。 */
  split: () => boolean
  sidebarWidth: () => number
  /** 会话列表（双栏的左栏 / 单列的首页）。 */
  list: () => JSX.Element
  /** 当前会话的对话页；`null` = 没选中。 */
  chat: () => JSX.Element | null
  /** 单列时是否停在对话页（双栏忽略它：右栏一直在）。 */
  onChatPage: () => boolean
}

export function Shell(props: ShellProps) {
  return (
    <View class="flex-1 bg-background">
      {props.split() ? (
        <View style={{ flex: 1, flexDirection: 'row' }}>
          <View
            testID="shell-sidebar"
            class="bg-card"
            style={{
              width: props.sidebarWidth(),
              borderRightWidth: 1,
              borderColor: token('border'),
            }}
          >
            {props.list()}
          </View>
          <View style={{ flex: 1 }} testID="shell-main">
            {props.chat() ?? (
              <Screen testID="screen-no-session">
                <EmptyState title={copy.noSessionSelected} hint={copy.noSessionSelectedHint} />
              </Screen>
            )}
          </View>
        </View>
      ) : props.onChatPage() && props.chat() ? (
        props.chat()
      ) : (
        props.list()
      )}
    </View>
  )
}
