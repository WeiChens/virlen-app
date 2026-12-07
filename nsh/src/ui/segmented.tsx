// 分段控件（桌面端 `.segmented-control`）：一条 `input` 底的轨道 + 一块凸起的选中块。
//
// 底座用 `Tabs` / `Tab`（不是自己拼一排按钮）：选中块是原生指示器，切换时弹簧平移、不经过 JS，
// 键盘左右切换与 tablist 语义也是底座给的 —— 与 `NavTabs` 同一套机制，只是横过来。
//
// 与「一排 `Button`」的区别：按钮之间是**缝**，分段控件是一条连续的轨道 + 一块浮起来的选中块；
// 这是设置页里出现频率最高的控件之一（原来每个「几选一」都是三颗按钮，看起来像另一个 App）。
//
// ⚠️ 段数与选中值都由调用方持有：`value` 传**取值函数**（在父组件里先读成值，切换时会把整块重插）。

import { Text } from 'nsh'
import { Tab, Tabs } from 'nsh/base'
import { RADIUS_MD, RADIUS_SM, SHADOW_SEGMENT, color, font } from './tokens'

/** 轨道的内距（桌面端 `.segmented-control { padding: 3 }`）。 */
const TRACK_PADDING = 3

export interface SegmentedItem {
  value: string
  label: string
}

export interface SegmentedProps {
  items: readonly SegmentedItem[]
  /** 当前值（取值函数，见文件头）。 */
  value: () => string
  onChange: (value: string) => void
  /**
   * 紧凑档（桌面端 `.approval-mode .segment { padding: 6 10; font-size: 12 }`）。
   * 不给时按段数自动判断：≥4 段转紧凑（四段用常规内距会撑出轨道）。
   */
  compact?: boolean
  /** 每一项的 testID 是 `${testID}-${value}`。 */
  testID?: string
  /** 屏幕阅读器读的那句话（这一组在问什么）。 */
  accessibilityLabel?: string
}

export function Segmented(props: SegmentedProps) {
  const compact = (): boolean => props.compact ?? props.items.length >= 4
  const padding = (): number => (compact() ? 10 : 14)
  const size = (): number => (compact() ? font('sm') : font('md'))

  return (
    <Tabs
      testID={props.testID}
      orientation="horizontal"
      accessibilityLabel={props.accessibilityLabel}
      class="flex-row bg-input"
      style={{ alignSelf: 'flex-start', padding: TRACK_PADDING, borderRadius: RADIUS_MD }}
      // 选中块：轨道内缩 3、圆角 6、`control-active` 底 + 一层浅阴影（桌面端 `.segment.active`）
      indicatorStyle={{
        top: TRACK_PADDING,
        bottom: TRACK_PADDING,
        borderRadius: RADIUS_SM,
        backgroundColor: color('control-active'),
        boxShadow: SHADOW_SEGMENT,
      }}
    >
      {props.items.map((item) => (
        <Tab
          testID={props.testID ? `${props.testID}-${item.value}` : undefined}
          selected={props.value() === item.value}
          onPress={() => props.onChange(item.value)}
          class="group"
          style={{
            paddingHorizontal: padding(),
            paddingVertical: 6,
            borderRadius: RADIUS_SM,
            alignItems: 'center',
            justifyContent: 'center',
          }}
          activeStyle={{ opacity: 0.85 }}
        >
          <Text
            class="text-muted-foreground group-hover:text-foreground group-selected:text-foreground"
            style={{
              fontSize: size(),
              fontWeight: props.value() === item.value ? 500 : 400,
              numberOfLines: 1,
            }}
          >
            {item.label}
          </Text>
        </Tab>
      ))}
    </Tabs>
  )
}
