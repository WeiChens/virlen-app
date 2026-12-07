// 状态徽章（M7 §5）：只报告状态，**不可点**。
//
// 为什么单独一个控件：一期有四处「小字 + 软底」的状态（工作中 / 风险等级 / 置顶 / 全局），
// 以前是拿 nshm 的 `Badge` 当按钮用（它带 onPress），结果是「看起来能点的东西有的能点」。
// 现在动作归 `Button`，状态归 `Badge`，两者不再混用。
//
// 形状两档（桌面端是三种徽章，见 04 篇 §5.3）：`tag` 小圆角标（工具名 / 类型标，4pt），
// `pill` 胶囊（数字徽章，跟着高度收圆）。默认 `tag` —— 多数场景是标签。

import { Text, View } from 'nsh'
import type { JSX } from 'nsh'
import { RADIUS_XS, font } from './tokens'

export type BadgeVariant = 'neutral' | 'warn' | 'danger' | 'success'
export type BadgeShape = 'tag' | 'pill'

const LOOK: Record<BadgeVariant, string> = {
  neutral: 'bg-muted text-muted-foreground',
  warn: 'bg-warning-soft text-warning-strong',
  danger: 'bg-destructive-soft text-danger',
  success: 'bg-success-soft text-success',
}

export interface BadgeProps {
  label: string
  variant?: BadgeVariant
  shape?: BadgeShape
  testID?: string
  /** 徽章里放图标 / 圆点时的内容（文字仍走 `label`，屏幕阅读器才读得到）。 */
  children?: JSX.Element
}

export function Badge(props: BadgeProps) {
  // 形状每次现读：组件体只跑一次，先取成常量会被冻在第一次的值上（见 card.tsx 的文件头）
  const shapeOf = (): BadgeShape => props.shape ?? 'tag'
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
        borderRadius: shapeOf() === 'pill' ? 999 : RADIUS_XS,
      }}
    >
      {props.children}
      <Text style={{ fontSize: font('xs') }}>{props.label}</Text>
    </View>
  )
}
