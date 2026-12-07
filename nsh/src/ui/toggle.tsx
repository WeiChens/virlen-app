// 开关（桌面端 `shared/Toggle`）：44×24 的轨道 + 20 的滑块，开启时填主色。
//
// 底座是 `nsh/base` 的 `Switch`：点按行为、键盘 Space / Return、屏幕阅读器的 switch 语义与
// `accessibilityState.checked` 都由它保证；这里只回答外观与几何。
//
// 为什么不再用「开 / 关两颗按钮」（改造前就是这样）：一个开关和一个按钮组是**两种东西** ——
// 设置页里 20 多个布尔项全画成按钮组，整页看起来像一排排动作按钮，而桌面端那边是一片开关。
//
// ⚠️ 滑块位置与轨道底色都读 `props.checked` 的**表达式**（不是组件体里的局部常量）：
// 组件体只跑一次，局部常量会被冻在第一次的值上（同一坑见 `button.tsx` 文件头）。
//
// ⚠️ 滑块用 `marginLeft` 位移，**不能用 `transform: translateX`**：真机（`nsh test --target windows`）
// 上 transform 的位移与轨道内布局叠加后把滑块甩到轨道外，开启态看起来像「胶囊被咬掉一口」——
// 而布局断言只量轨道（44×24 是对的），无头也画不出图，333 条用例全绿也抓不到。
// 静止位置两条真机实测可用写法：`marginLeft: TRAVEL`（本文）与 `position:'absolute', right:2`。

import { Switch } from 'nsh/base'
import { color } from './tokens'

/** 轨道（桌面端 `.toggle { width: 44; height: 24; border-radius: 12; padding: 2 }`）。 */
const TRACK_W = 44
const TRACK_H = 24
const THUMB = 20
/** 滑块从左到右的行程：轨道宽 - 两侧内距 - 滑块（44 - 2*2 - 20）。 */
const TRAVEL = TRACK_W - 4 - THUMB
/** 过渡时长（桌面端 `transition: .2s`）。 */
const DURATION = 200

export interface ToggleProps {
  checked: boolean
  onChange: (checked: boolean) => void
  disabled?: boolean
  /** 屏幕阅读器读的那句话（这个开关在控制什么）。 */
  label?: string
  /** UI 用例与 `app.press` 的落点。 */
  testID?: string
}

export function Toggle(props: ToggleProps) {
  return (
    <Switch
      testID={props.testID}
      checked={props.checked}
      disabled={props.disabled}
      accessibilityLabel={props.label}
      onChange={(event) => props.onChange(event.checked)}
      disabledStyle={{ opacity: 0.45 }}
      trackStyle={{
        width: TRACK_W,
        height: TRACK_H,
        borderRadius: TRACK_H / 2,
        padding: 2,
        alignItems: 'center',
        justifyContent: 'flex-start',
        backgroundColor: props.checked ? color('primary') : color('toggle-off'),
        transitionProperty: 'background-color',
        transitionDuration: DURATION,
      }}
      thumbStyle={{
        width: THUMB,
        height: THUMB,
        borderRadius: THUMB / 2,
        // 轨道是填色的，滑块在两种主题下都是白圆（桌面端 `.toggle-thumb { background: #fff }`）；
        // `primary-foreground` 恰好就是「填色底上的前景色」，深浅色都取到 #fff。
        backgroundColor: color('primary-foreground'),
        marginLeft: props.checked ? TRAVEL : 0,
        // 位移靠 margin 过渡（桌面端 `.toggle-thumb { transition: .2s }`）。
        // `margin-left` 不在 nsh 的可动画名单里（写它它会 warn `invalid value`），所以用 `all`：
        // 滑块只有 margin 与底色两个变化，`all` 不会牵连别的属性。
        transitionProperty: 'all',
        transitionDuration: DURATION,
      }}
    />
  )
}
