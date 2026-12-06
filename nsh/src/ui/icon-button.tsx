// 图标按钮（M7 §5）：返回、展开 / 收起这类只有图标的动作。
//
// `label` 是必填的：没有文字的按钮在屏幕阅读器里等于不存在，
// 而「谁是返回」在真机上只能靠它说出来。

import { Button as BaseButton } from 'nsh/base'
import { Icon, type IconName } from './icon'
import { RADIUS } from './tokens'

export interface IconButtonProps {
  name: IconName
  /** 屏幕阅读器读的那句话（也用于 `app.press("返回")` 这类用例）。 */
  label: string
  onPress?: () => void
  disabled?: boolean
  size?: number
  testID?: string
}

export function IconButton(props: IconButtonProps) {
  const size = props.size ?? 32
  return (
    <BaseButton
      testID={props.testID}
      accessibilityLabel={props.label}
      disabled={props.disabled}
      onPress={props.onPress}
      style={{ width: size, height: size, borderRadius: RADIUS, alignItems: 'center', justifyContent: 'center' }}
      activeStyle={{ opacity: 0.7 }}
      disabledStyle={{ opacity: 0.45 }}
    >
      <Icon name={props.name} size={Math.round(size / 2)} />
    </BaseButton>
  )
}
