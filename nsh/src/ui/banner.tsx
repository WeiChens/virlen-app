// 横条（M7 §5）：错误 / 提示。
//
// 错误条**不自动消失**（要读），并且带一个可选的动作（重试）。它不做「关闭」按钮：
// 一期的错误都来自电脑侧，本地关掉只会让下一条同因错误再冒一次。

import { Text, View } from 'nsh'
import { Button } from './button'
import { enterMotion } from './motion'

export type BannerVariant = 'error' | 'info'

const LOOK: Record<BannerVariant, string> = {
  error: 'bg-destructive-soft text-destructive',
  info: 'bg-muted text-muted-foreground',
}

export interface BannerProps {
  text: string
  variant?: BannerVariant
  /** 右侧的动作（如「重试」）。 */
  action?: { label: string; onPress: () => void }
  /** 入场动效（`motion.enter`）；`false` 关掉（列表里逐条出现的提示不必动）。 */
  animateIn?: boolean
  testID?: string
}

export function Banner(props: BannerProps) {
  const motion = props.animateIn === false ? null : enterMotion()
  return (
    <View
      testID={props.testID}
      class={LOOK[props.variant ?? 'info']}
      style={{
        flexDirection: 'row',
        alignItems: 'center',
        gap: 8,
        paddingHorizontal: 16,
        paddingVertical: 8,
        ...(motion ? motion.style : {}),
      }}
    >
      <Text style={{ flex: 1, fontSize: 12 }}>{props.text}</Text>
      {props.action ? (
        <Button label={props.action.label} size="sm" variant="ghost" onPress={props.action.onPress} />
      ) : null}
    </View>
  )
}
