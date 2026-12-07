// 卡片（M7 §5）：消息行、工具卡、会话行、选项行都用它，变体决定底色 / 描边 / 内距。
//
// 底色一律走类名（`tokens.ts` 里有为什么不能写 `var(...)`）：`flat` 是页面底上的分隔块，
// `bubble` 是用户气泡（比页面底深一档），`tool` 是那块「浅黄的工具卡」（语义保留自桌面端的
// --tool-bubble-bg），`selected` 给「已选中」（桌面的当前会话、已选的选项），`option` 是未选中的选项行。
//
// ⚠️ 变体**不许**先取成局部常量（`const look = LOOK[variant]`）：组件体只跑一次，
// 常量会被冻住 —— 表现为「选中了但底色不变」，且不报任何错。写成 `lookOf()`。

import { View } from 'nsh'
import type { JSX } from 'nsh'
import { enterMotion } from './motion'
import { RADIUS_MD, color, type ColorToken } from './tokens'

export type CardVariant = 'flat' | 'bubble' | 'tool' | 'selected' | 'option' | 'plain'

const LOOK: Record<CardVariant, { class: string; border?: ColorToken }> = {
  flat: { class: 'bg-card' },
  bubble: { class: 'bg-muted' },
  tool: { class: 'bg-tool' },
  selected: { class: 'bg-accent', border: 'primary' },
  option: { class: 'bg-transparent', border: 'border' },
  plain: { class: 'bg-transparent' },
}

// 内距三档（桌面端卡片的 8 / 10 / 12，见 04 篇 §1.2）；`none` 留给自绘行
const PADDING = { none: 0, sm: 8, base: 10, md: 12 } as const

export interface CardProps {
  variant?: CardVariant
  /** 入场动效（`motion.enter`）。列表回收区里不要开 —— 滚回去会重播。 */
  animateIn?: boolean
  onPress?: () => void
  testID?: string
  padding?: 'none' | 'sm' | 'base' | 'md'
  /** 圆角覆盖（默认 8 = 桌面端卡片；工具卡 6、选项行更小，见 04 篇 §5.2）。 */
  radius?: number
  children?: JSX.Element
}

export function Card(props: CardProps) {
  // 动效在组件体里建一次（组件只跑一次），绑定到 style 上
  const motion = props.animateIn ? enterMotion() : null
  const lookOf = () => LOOK[props.variant ?? 'flat']
  return (
    <View
      testID={props.testID}
      onPress={props.onPress}
      // 可点的卡片要有按下反馈（会话行 / 选项行）；不可点的卡片不动
      activeStyle={props.onPress ? { opacity: 0.88 } : undefined}
      class={lookOf().class}
      style={{
        padding: PADDING[props.padding ?? 'md'],
        borderRadius: props.radius ?? RADIUS_MD,
        ...(lookOf().border ? { borderWidth: 1, borderColor: color(lookOf().border!) } : {}),
        ...(motion ? motion.style : {}),
      }}
    >
      {props.children}
    </View>
  )
}
