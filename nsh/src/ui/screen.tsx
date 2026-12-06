// 页面骨架（M7 §6）：安全区 + 页面底色 + 单列内容列。
//
// 「单列 + 最大宽度」只在这里定义一次：手机上宽度不够 720，这条规则自然不生效；
// 平板 600–1024 与桌面右栏都会被它收窄 —— 否则一行正文在 1280 上会长到读不动。

import { View } from 'nsh'
import type { JSX } from 'nsh'
import { CONTENT_MAX_WIDTH } from './tokens'

export interface ScreenProps {
  /** 内容列的最大宽度（桌面双栏的侧栏要传 `undefined` 表示不封顶）。 */
  maxWidth?: number
  testID?: string
  children?: JSX.Element
}

export function Screen(props: ScreenProps) {
  const maxWidth = props.maxWidth === undefined ? CONTENT_MAX_WIDTH : props.maxWidth
  return (
    <View class="flex-1 bg-background" testID={props.testID}>
      <View
        class="flex-1"
        style={
          maxWidth
            ? { width: '100%', maxWidth, alignSelf: 'center' }
            : { width: '100%', flex: 1 }
        }
      >
        {props.children}
      </View>
    </View>
  )
}
