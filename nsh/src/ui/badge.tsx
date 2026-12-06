// 状态徽章（M7 §5）：只报告状态，**不可点**。
//
// 为什么单独一个控件：一期有四处「小字 + 软底」的状态（工作中 / 风险等级 / 置顶 / 全局），
// 以前是拿 nshm 的 `Badge` 当按钮用（它带 onPress），结果是「看起来能点的东西有的能点」。
// 现在动作归 `Button`，状态归 `Badge`，两者不再混用。

import { Text, View } from 'nsh'
import type { JSX } from 'nsh'
import { RADIUS } from './tokens'

export type BadgeVariant = 'neutral' | 'warn' | 'danger' | 'success'

const LOOK: Record<BadgeVariant, string> = {
  neutral: 'bg-muted text-muted-foreground',
  warn: 'bg-warning-soft text-warning-strong',
  danger: 'bg-destructive-soft text-destructive',
  success: 'bg-success-soft text-success',
}

export interface BadgeProps {
  label: string
  variant?: BadgeVariant
  testID?: string
  /** 徽章里放图标 / 圆点时的内容（文字仍走 `label`，屏幕阅读器才读得到）。 */
  children?: JSX.Element
}

export function Badge(props: BadgeProps) {
  return (
    <View
      testID={props.testID}
      class={LOOK[props.variant ?? 'neutral']}
      style={{
        flexDirection: 'row',
        alignItems: 'center',
        gap: 4,
        alignSelf: 'flex-start',
        paddingHorizontal: 8,
        paddingVertical: 2,
        borderRadius: RADIUS,
      }}
    >
      {props.children}
      <Text style={{ fontSize: 11 }}>{props.label}</Text>
    </View>
  )
}
