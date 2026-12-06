// 按钮（M7 §5）：变体与尺寸是**唯一**的样式入口。
//
// 页面不许自己拼底色 / 内距 —— 缺一个外观就先在这里加变体。这样「主按钮长什么样」
// 只有一处答案，深浅色也不用逐页再调一遍。
//
// 底座是 `nsh/base` 的 `Button`：按下的行为（命中区、disabled 的语义、给屏幕阅读器的
// role/state）由它保证，我们只管外观与内容。

import { Animated, Text, View, createAnimatedValue, reduceMotion } from 'nsh'
import type { JSX } from 'nsh'
import { Button as BaseButton } from 'nsh/base'
import { Icon, type IconName } from './icon'
import { RADIUS } from './tokens'

export type ButtonVariant = 'primary' | 'secondary' | 'ghost' | 'danger'
export type ButtonSize = 'sm' | 'md'

/** 一套变体的三种颜色（底 / 字 / 描边）。全部走 CSS 变量，深浅色自动跟随。 */
const LOOK: Record<ButtonVariant, { background: string; foreground: string; border?: string }> = {
  primary: { background: 'var(--primary)', foreground: 'var(--primary-foreground)' },
  secondary: { background: 'var(--secondary)', foreground: 'var(--secondary-foreground)', border: 'var(--border)' },
  ghost: { background: 'transparent', foreground: 'var(--foreground)' },
  danger: { background: 'var(--destructive)', foreground: 'var(--destructive-foreground)' },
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
  /** 自定义内容（文字 + 图标的组合用 `label` / `icon` 就够，这里留给特例）。 */
  children?: JSX.Element
}

export function Button(props: ButtonProps) {
  const variant = props.variant ?? 'secondary'
  const size = SIZE[props.size ?? 'md']
  const look = LOOK[variant]
  // 按下反馈：90ms 缩到 0.96，松手 120ms 回 1（DESIGN.md 的 motion.press）
  const scale = createAnimatedValue(1)
  const press = (to: number, duration: number): void => {
    // 减动效时不做缩放；「按下了」仍由下方 activeStyle 的透明度表达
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
      style={{
        height: size.height,
        paddingHorizontal: size.padding,
        borderRadius: RADIUS,
        backgroundColor: look.background,
        transform: [{ scale }],
        ...(look.border ? { borderWidth: 1, borderColor: look.border } : {}),
      }}
      // 按下 / 禁用的反馈用状态样式，不用动画：它必须在「减动效」下也看得见
      activeStyle={{ opacity: 0.82 }}
      disabledStyle={{ opacity: 0.45 }}
    >
      <View style={{ flexDirection: 'row', alignItems: 'center', gap: size.gap }}>
        {props.icon ? <Icon name={props.icon} size={size.icon} color={look.foreground} /> : null}
        {props.label ? (
          <Text style={{ color: look.foreground, fontSize: size.font, fontWeight: 500 }}>
            {props.label}
          </Text>
        ) : null}
        {props.children}
      </View>
    </BaseButton>
  )
}
