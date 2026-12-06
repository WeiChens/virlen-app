// 按钮（M7 §5）：变体与尺寸是**唯一**的样式入口。
//
// 页面不许自己拼底色 / 内距 —— 缺一个外观就先在这里加变体。这样「主按钮长什么样」
// 只有一处答案，深浅色也不用逐页再调一遍。
//
// 底座是 `nsh/base` 的 `Button`：按下的行为（命中区、disabled 的语义、给屏幕阅读器的
// role/state）由它保证，我们只管外观与内容。颜色一律走类名（见 `tokens.ts` 的口径），
// 只有图标的 `tintColor` 用 `token()`（类名管不到图片）。
//
// ⚠️ 变体 / 尺寸**不许**先取成局部常量再进 JSX：组件体只跑一次，局部常量会被冻在
// 第一次的值上（实测 `Card` 的 `option → selected` 因此不换色，且不报任何错）。
// 一律写成 `lookOf()` 这种函数，让属性表达式在每次重算时重新读 props。

import { Animated, Text, View, createAnimatedValue, reduceMotion } from 'nsh'
import type { JSX } from 'nsh'
import { Button as BaseButton } from 'nsh/base'
import { Icon, type IconName } from './icon'
import { RADIUS, color, type ColorToken } from './tokens'

export type ButtonVariant = 'primary' | 'secondary' | 'ghost' | 'danger'
export type ButtonSize = 'sm' | 'md'

/** 一套变体：底色与字色的类名、图标色、描边色。 */
const LOOK: Record<ButtonVariant, { class: string; tint: ColorToken; border?: ColorToken }> = {
  primary: { class: 'bg-primary text-primary-foreground', tint: 'primary-foreground' },
  secondary: {
    class: 'bg-secondary text-secondary-foreground',
    tint: 'secondary-foreground',
    border: 'border',
  },
  ghost: { class: 'bg-transparent text-foreground', tint: 'foreground' },
  danger: { class: 'bg-destructive text-destructive-foreground', tint: 'destructive-foreground' },
}

const SIZE: Record<ButtonSize, { height: number; padding: number; font: number; gap: number; icon: number }> = {
  sm: { height: 28, padding: 10, font: 12, gap: 4, icon: 14 },
  md: { height: 36, padding: 14, font: 14, gap: 6, icon: 16 },
}

export interface ButtonProps {
  /** 按钮上的文字（一颗图标按钮请用 `IconButton`）。 */
  label?: string
  /** 文字前的图标。 */
  icon?: IconName
  variant?: ButtonVariant
  size?: ButtonSize
  disabled?: boolean
  onPress?: () => void
  /** UI 用例与 `app.press` 的落点。 */
  testID?: string
  /** 屏幕阅读器读的那句话（没文字时必填）。 */
  accessibilityLabel?: string
  /** 占满父宽（侧栏顶部的「新会话」这种整行按钮）。 */
  stretch?: boolean
  /** 自定义内容（文字 + 图标的组合用 `label` / `icon` 就够，这里留给特例）。 */
  children?: JSX.Element
}

export function Button(props: ButtonProps) {
  // 按下反馈：90ms 缩到 0.96，松手 120ms 回 1（DESIGN.md 的 motion.press）。
  // 动画值本身是稳定的（随组件共存亡），变体 / 尺寸则必须每次现读。
  const scale = createAnimatedValue(1)
  const lookOf = () => LOOK[props.variant ?? 'secondary']
  const sizeOf = () => SIZE[props.size ?? 'md']
  const press = (to: number, duration: number): void => {
    // 减动效时不做缩放；「按下了」仍由 activeStyle 的透明度表达
    if (reduceMotion()) return
    Animated.timing(scale, { toValue: to, duration }).start()
  }
  return (
    <BaseButton
      testID={props.testID}
      disabled={props.disabled}
      onPress={props.onPress}
      onPressDown={() => press(0.96, 90)}
      onPressUp={() => press(1, 120)}
      accessibilityLabel={props.accessibilityLabel ?? props.label}
      class={lookOf().class}
      style={{
        height: sizeOf().height,
        paddingHorizontal: sizeOf().padding,
        borderRadius: RADIUS,
        // 内容恒定居中：底座是空壳 View（默认 column + 顶对齐），不写这两行字就贴在左上角
        alignItems: 'center',
        justifyContent: 'center',
        transform: [{ scale }],
        ...(props.stretch ? { alignSelf: 'stretch' } : {}),
        ...(lookOf().border ? { borderWidth: 1, borderColor: color(lookOf().border!) } : {}),
      }}
      // 按下 / 禁用的反馈用状态样式，不用动画：它必须在「减动效」下也看得见
      activeStyle={{ opacity: 0.82 }}
      disabledStyle={{ opacity: 0.45 }}
    >
      <View style={{ flexDirection: 'row', alignItems: 'center', justifyContent: 'center', gap: sizeOf().gap }}>
        {props.icon ? <Icon name={props.icon} size={sizeOf().icon} color={color(lookOf().tint)} /> : null}
        {props.label ? (
          <Text style={{ fontSize: sizeOf().font, fontWeight: 500, numberOfLines: 1 }}>{props.label}</Text>
        ) : null}
        {props.children}
      </View>
    </BaseButton>
  )
}
