// 分组导航（抽屉左列，与桌面端 `settings-nav` 同观感）：底座是 `nsh/base` 的 `Tabs` / `Tab`。
//
// 键盘上下切换、Home / End、屏幕阅读器的 tablist 语义、以及「选中块滑到下一项」都由底座保证
// （原生 spring，不经过 JS）；这里只回答「选中 / 未选长什么样」。
//
// ⚠️ `Tabs` 不负责排版：方向由 `class="flex-col"` 给（`orientation` 只管方向键与 aria），
// 只写 `orientation` 会排成一行。

import { Text } from 'nsh'
import { Tab, Tabs } from 'nsh/base'
import { RADIUS_INNER, color } from './tokens'

export interface NavTabItem {
  /** 分组值（页面自己解释，控件只当字符串用）。 */
  value: string
  label: string
}

export interface NavTabsProps {
  items: readonly NavTabItem[]
  /** 当前分组。**传取值函数**：在父组件里先读成值，切分组就会把整块子树重插。 */
  value: () => string
  onChange: (value: string) => void
  /** 每一项的 testID 是 `${testID}-${value}`。 */
  testID?: string
}

export function NavTabs(props: NavTabsProps) {
  return (
    <Tabs
      testID={props.testID}
      orientation="vertical"
      class="flex-col"
      style={{ padding: 4, gap: 2 }}
      // 左列底色是 secondary，选中项用页面底色「挖」出来（桌面端 active 项也是这个思路）
      indicatorStyle={{ left: 4, right: 4, borderRadius: RADIUS_INNER, backgroundColor: color('background') }}
    >
      {props.items.map((item) => (
        <Tab
          testID={props.testID ? `${props.testID}-${item.value}` : undefined}
          selected={props.value() === item.value}
          onPress={() => props.onChange(item.value)}
          class="group"
          style={{ paddingHorizontal: 10, paddingVertical: 8, borderRadius: RADIUS_INNER }}
          // 悬停 / 按下：底座只给行为，反馈得自己给（桌面端 nav-item 也是悬停变色）
          hoverStyle={{ backgroundColor: color('accent') }}
          activeStyle={{ opacity: 0.85 }}
        >
          <Text
            class="text-muted-foreground group-selected:text-foreground"
            style={{ fontSize: 13 }}
          >
            {item.label}
          </Text>
        </Tab>
      ))}
    </Tabs>
  )
}
