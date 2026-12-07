// 分组导航（抽屉左列，与桌面端 `settings-sidebar` 的 `.nav-item` 同观感）：
// 底座是 `nsh/base` 的 `Tabs` / `Tab`。
//
// 键盘上下切换、Home / End、屏幕阅读器的 tablist 语义、以及「选中块滑到下一项」都由底座保证
// （原生 spring，不经过 JS）；这里只回答「选中 / 未选长什么样」。
//
// 与桌面端的对照（`settings-view.scss`）：左列宽 180、导航外距 8、每项 `padding: 10 12` +
// 圆角 8 + `margin-bottom: 5` + 图标 18 + `gap: 8`；选中 = `active-bg` 底（填实）+ 主色字 + 600 +
// **图标也变主色**。所以这里用 `accent-strong`（= 桌面端 `--active-bg` 的同一组值）当指示器底色，
// 而不是页面底色「挖空」—— 深色档下挖空几乎看不出来。
//
// ⚠️ `Tabs` 不负责排版：方向由 `class="flex-col"` 给（`orientation` 只管方向键与 aria），
// 只写 `orientation` 会排成一行。

import { Text, View } from 'nsh'
import { Tab, Tabs } from 'nsh/base'
import { Icon, type IconName } from './icon'
import { RADIUS_MD, color, font } from './tokens'

export interface NavTabItem {
  /** 分组值（页面自己解释，控件只当字符串用）。 */
  value: string
  label: string
  /** 图标（桌面端每项一枚 18 的图标；不给就是纯文字）。 */
  icon?: IconName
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
      style={{ padding: 8 }}
      // 选中块填实：`accent-strong` 与桌面端 `--active-bg` 同值（亮 #e8e8ed / 暗 #45475a）
      indicatorStyle={{
        left: 8,
        right: 8,
        borderRadius: RADIUS_MD,
        backgroundColor: color('accent-strong'),
      }}
    >
      {props.items.map((item) => (
        <Tab
          testID={props.testID ? `${props.testID}-${item.value}` : undefined}
          selected={props.value() === item.value}
          onPress={() => props.onChange(item.value)}
          class="group"
          style={{
            paddingHorizontal: 12,
            paddingVertical: 10,
            marginBottom: 5,
            borderRadius: RADIUS_MD,
            flexDirection: 'row',
            alignItems: 'center',
            gap: 8,
          }}
          // 悬停 / 按下：底座只给行为，反馈得自己给（桌面端 nav-item 也是悬停变色）
          hoverStyle={{ backgroundColor: color('accent') }}
          activeStyle={{ opacity: 0.85 }}
        >
          {item.icon ? (
            <Icon
              name={item.icon}
              size={18}
              // 选中时图标跟着字变主色（桌面端 `--nav-item-color`）
              color={color(props.value() === item.value ? 'primary' : 'foreground')}
            />
          ) : null}
          <View style={{ flex: 1 }}>
            <Text
              class="text-foreground group-selected:text-primary"
              style={{
                fontSize: font('md'),
                fontWeight: props.value() === item.value ? 600 : 400,
                numberOfLines: 1,
              }}
            >
              {item.label}
            </Text>
          </View>
        </Tab>
      ))}
    </Tabs>
  )
}
