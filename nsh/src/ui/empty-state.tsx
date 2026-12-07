// 空态（M7 §5）：没有会话 / 没有消息 / 没连上 / 没选中会话。
//
// 三种「空」必须分开说：还没拉到（加载中）、拉到了确实没有、以及**不该**出现在这里的
// 情况（比如桌面右栏没选会话）。文案由页面给，本控件不猜。

import { Text, View } from 'nsh'
import { font } from './tokens'

export interface EmptyStateProps {
  title: string
  /** 第二行（一句话说清下一步做什么）。 */
  hint?: string
  testID?: string
}

export function EmptyState(props: EmptyStateProps) {
  return (
    <View
      testID={props.testID}
      style={{ flex: 1, alignItems: 'center', justifyContent: 'center', paddingHorizontal: 24, gap: 6 }}
    >
      <Text class="text-muted-foreground" style={{ fontSize: font('base') }}>
        {props.title}
      </Text>
      {props.hint ? (
        <Text class="text-muted-foreground" style={{ fontSize: font('sm') }}>
          {props.hint}
        </Text>
      ) : null}
    </View>
  )
}
