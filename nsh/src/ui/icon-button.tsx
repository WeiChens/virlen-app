// 图标按钮（M7 §5）：返回、展开 / 收起、工具栏动作这类只有图标的动作。
//
// `label` 是必填的：没有文字的按钮在屏幕阅读器里等于不存在，
// 而「谁是返回」在真机上只能靠它说出来。
//
// 桌面端的两档（B3 按 09 / 08 篇对齐）：
// - 工具栏动作 28×28、字形 16（`.toolbar-icon-btn`）；
// - 侧栏开关 32×32、字形 18（`.toggle-sidebar-btn`）。
// 字形边长默认按方块算 9/16 —— 28 → 16、32 → 18，正好两个档位都对上。
//
// 三种状态与桌面端同构：悬停底 `accent`、选中（面板开着）底 `accent` + 字形主色、
// 禁用 45% 透明。`tooltip` 补的是一条鼠标用户看得到、键盘聚焦也看得到的说明
// （桌面端用 `title`；本端走 `Tooltip` 的 `tooltip` 属性，指针停留 500ms 或聚焦即现）。

import { Text, View } from 'nsh'
import type { JSX } from 'nsh'
import { Button as BaseButton, Tooltip } from 'nsh/base'
import { Icon, type IconName } from './icon'
import { RADIUS_SM, SHADOW_TOOLTIP, color, font } from './tokens'

export interface IconButtonProps {
  name: IconName
  /** 屏幕阅读器读的那句话（也用于 `app.press("返回")` 这类用例）。 */
  label: string
  onPress?: () => void
  disabled?: boolean
  /** 方块边长：工具栏动作 28、侧栏开关 32（默认 32）。 */
  size?: number
  /** 字形边长；默认 9/16 方块（28 → 16、32 → 18）。 */
  iconSize?: number
  /** 选中态：它代表的面板 / 开关正开着（底 `accent`、字形主色）。 */
  active?: boolean
  /** 悬停说明；不传就没有 tooltip（侧栏那种「说明比按钮还长」的地方不传）。 */
  tooltip?: string
  testID?: string
}

export function IconButton(props: IconButtonProps) {
  const size = props.size ?? 32
  const iconSize = props.iconSize ?? Math.round((size * 9) / 16)
  return (
    <BaseButton
      testID={props.testID}
      accessibilityLabel={props.label}
      disabled={props.disabled}
      onPress={props.onPress}
      tooltip={props.tooltip ? tooltipBubble(props.tooltip) : undefined}
      style={{
        width: size,
        height: size,
        borderRadius: RADIUS_SM,
        alignItems: 'center',
        justifyContent: 'center',
        // 选中态是**静态**底（面板开着就一直亮），所以走 style 而不是 hoverStyle
        ...(props.active ? { backgroundColor: color('accent') } : {}),
      }}
      hoverStyle={{ backgroundColor: color('accent') }}
      activeStyle={{ opacity: 0.7 }}
      disabledStyle={{ opacity: 0.45 }}
    >
      <Icon
        name={props.name}
        size={iconSize}
        color={props.active ? color('primary') : color('muted-foreground')}
      />
    </BaseButton>
  )
}

/**
 * tooltip 的气泡（桌面端 `.tooltip`：深底白字、圆角 6、小投影）。
 *
 * 导出是因为 `Button` 与工具栏的「目录」按钮也要同一条说明 —— 气泡的底色 / 字号
 * 只该有一处答案（放在这里，不在每个调用处再拼一遍）。
 */
export function tooltipBubble(text: string): JSX.Element {
  return (
    <Tooltip
      class="bg-tooltip-bg"
      style={{
        paddingHorizontal: 8,
        paddingVertical: 4,
        borderRadius: RADIUS_SM,
        boxShadow: SHADOW_TOOLTIP,
      }}
      placement="bottom"
      // 桌面端 `title` 的延迟由系统定（约 500ms）；键盘聚焦时框架会立刻显示
      delay={500}
    >
      <Text class="text-tooltip-foreground" style={{ fontSize: font('sm'), numberOfLines: 1 }}>
        {text}
      </Text>
    </Tooltip>
  )
}
