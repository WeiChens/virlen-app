// 顶部条（M7 §5）：标题 + 次要行 + 前后各一个槽位。
//
// 三个页面以前各写了一遍「row + p-5 + bg-card + 16 gap」，字体与间距一路飘。
// 现在标题的字阶、次要行的省略、底部那条 1px 分隔线只有这一处答案。

import { Text, View } from 'nsh'
import type { JSX } from 'nsh'
import { color, font } from './tokens'

export interface AppBarProps {
  title: string
  /** 第二行（时间 / 链路 / 加载状态）；`numberOfLines: 1`，长了就省略。 */
  subtitle?: string
  /** 左侧动作（返回）。 */
  leading?: JSX.Element
  /** 右侧动作（断开 / 更多）。 */
  trailing?: JSX.Element
  testID?: string
}

export function AppBar(props: AppBarProps) {
  return (
    <View
      testID={props.testID}
      class="bg-card"
      style={{
        flexDirection: 'row',
        alignItems: 'center',
        gap: 12,
        paddingHorizontal: 16,
        paddingVertical: 12,
        borderBottomWidth: 1,
        borderColor: color('border'),
      }}
    >
      {props.leading}
      <View style={{ flex: 1, gap: 2 }}>
        <Text class="text-foreground" style={{ fontSize: font('xl'), fontWeight: 600, numberOfLines: 1 }}>
          {props.title}
        </Text>
        {props.subtitle ? (
          <Text class="text-muted-foreground" style={{ fontSize: font('sm'), numberOfLines: 1 }}>
            {props.subtitle}
          </Text>
        ) : null}
      </View>
      {props.trailing}
    </View>
  )
}
