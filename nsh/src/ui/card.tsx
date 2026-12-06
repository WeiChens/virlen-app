// 卡片（M7 §5）：消息行、工具卡、会话行、选项行都用它，变体决定底色 / 描边 / 内距。
//
// 底色一律走变量：`flat` 是页面底上的分隔块，`bubble` 是用户气泡（比页面底深一档），
// `tool` 是那块「浅黄的工具卡」（语义保留自桌面端的 --tool-bubble-bg），
// `selected` 给「已选中」的行（桌面的当前会话、已选的选项），`option` 是未选中的选项行。

import { View } from 'nsh'
import type { JSX } from 'nsh'
import { enterMotion } from './motion'
import { RADIUS } from './tokens'

export type CardVariant = 'flat' | 'bubble' | 'tool' | 'selected' | 'option' | 'plain'

const BACKGROUND: Record<CardVariant, string> = {
  flat: 'var(--card)',
  bubble: 'var(--muted)',
  tool: 'var(--tool)',
  selected: 'var(--accent)',
  option: 'transparent',
  plain: 'transparent',
}

/** 需要描边的两种：未选中的选项（透明底上的边界）与选中（强调色边界）。 */
const BORDER: Partial<Record<CardVariant, string>> = {
  option: 'var(--border)',
  selected: 'var(--primary)',
}

export interface CardProps {
  variant?: CardVariant
  /** 入场动效（`motion.enter`）。列表回收区里不要开 —— 滚回去会重播。 */
  animateIn?: boolean
  onPress?: () => void
  testID?: string
  padding?: 'none' | 'sm' | 'md'
  children?: JSX.Element
}

const PADDING = { none: 0, sm: 8, md: 12 } as const

export function Card(props: CardProps) {
  // 动效在组件体里建一次（组件只跑一次），绑定到 style 上
  const motion = props.animateIn ? enterMotion() : null
  const variant = props.variant ?? 'flat'
  const border = BORDER[variant]
  return (
    <View
      testID={props.testID}
      onPress={props.onPress}
      // 可点的卡片要有按下反馈（会话行 / 选项行）；不可点的卡片不动
      activeStyle={props.onPress ? { opacity: 0.88 } : undefined}
      style={{
        padding: PADDING[props.padding ?? 'md'],
        borderRadius: RADIUS,
        backgroundColor: BACKGROUND[variant],
        ...(border ? { borderWidth: 1, borderColor: border } : {}),
        ...(motion ? motion.style : {}),
      }}
    >
      {props.children}
    </View>
  )
}
