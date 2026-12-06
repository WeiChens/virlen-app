// 状态徽章（M7 §5）：只报告状态，**不可点**。
//
// 为什么单独一个控件：一期有四处「小字 + 软底」的状态（工作中 / 风险等级 / 置顶 / 全局），
// 以前是拿 nshm 的 `Badge` 当按钮用（它带 onPress），结果是「看起来能点的东西有的能点」。
// 现在动作归 `Button`，状态归 `Badge`，两者不再混用。

import { Text, View } from 'nsh'
import type { JSX } from 'nsh'
import { RADIUS } from './tokens'

export type BadgeVariant = 'neutral' | 'warn' | 'danger' | 'success'

const LOOK: Record<BadgeVariant, { background: string; foreground: string }> = {
  neutral: { background: 'var(--muted)', foreground: 'var(--muted-foreground)' },
  warn: { background: 'var(--warning-soft)', foreground: 'var(--warning-strong)' },
  danger: { background: 'var(--destructive-soft)', foreground: 'var(--destructive)' },
  success: { background: 'var(--success-soft)', foreground: 'var(--success)' },
}

export interface BadgeProps {
  label: string
  variant?: BadgeVariant
  testID?: string
  /** 徽章里放图标 / 圆点时的内容（文字仍走 `label`，屏幕阅读器才读得到）。 */
  children?: JSX.Element
}

export function Badge(props: BadgeProps) {
  const look = LOOK[props.variant ?? 'neutral']
  return (
    <View
      testID={props.testID}
      style={{
        flexDirection: 'row',
        alignItems: 'center',
        gap: 4,
        alignSelf: 'flex-start',
        paddingHorizontal: 8,
        paddingVertical: 2,
        borderRadius: RADIUS,
        backgroundColor: look.background,
      }}
    >
      {props.children}
      <Text style={{ color: look.foreground, fontSize: 11 }}>{props.label}</Text>
    </View>
  )
}
