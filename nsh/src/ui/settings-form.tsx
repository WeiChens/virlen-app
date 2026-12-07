// 设置页的表单骨架（桌面端 `general-settings.scss` 的 `.section` / `.section-title` / `.setting-row`）。
//
// 为什么值得单独抽：本端 12 个分组原先各自用 `Card` 拼行（卡片套卡片，越往里越挤），
// 而桌面端所有设置页共用同一套骨架 —— 内容内距 24、分组标题 16/600、行 `padding: 12 0`。
// 抽出来后「设置行长什么样」只有一处答案，改一次全站跟着变（DESIGN.md §3 的纪律）。
//
// ⚠️ 分组标题是**吸顶**的（`position: 'sticky'`）：它贴的是滚动容器的上沿，
// 所以调用方必须把这套骨架直接放进 `Scroll` 里（不要再套一层会滚的卡片），否则吸顶看不出效果。
//
// ⚠️ 行底分隔线「最后一个没有」用 `divider={false}` 表达：nsh 没有 `:last-child`，
// 让调用方标一下比在容器里数子节点可靠（子节点可能是条件渲染出来的）。

import { Text, View } from 'nsh'
import type { JSX } from 'nsh'
import { color, font, lineHeightOf } from './tokens'

/** 分组标题的行高（桌面端 `.section-title { line-height: 40px }`）。 */
const TITLE_LINE = 40

/** 设置页内容区的内距（桌面端 `.general-settings { padding: 24 }`）。 */
export const SETTINGS_PADDING = 24

export interface SettingSectionProps {
  title: string
  /** 分组说明（埋在标题下的那一行 12pt 次要色）。 */
  desc?: string
  /** 标题右侧的附加内容（「N 条上限」这类小字）。 */
  aside?: JSX.Element
  /** 标题的 testID 是 `${testID}-title`（用例量行高 / 吸顶用）。 */
  testID?: string
  children?: JSX.Element | JSX.Element[]
}

/** 一组设置：吸顶标题 + 可选说明 + 若干 `SettingRow`。 */
export function SettingSection(props: SettingSectionProps) {
  return (
    <View style={{ marginBottom: 12 }}>
      <View
        testID={props.testID ? `${props.testID}-head` : undefined}
        style={{
          flexDirection: 'row',
          alignItems: 'center',
          gap: 8,
          paddingTop: 5,
          // 标题恒占 40 行高：分组之间不因有没有 aside 而高低不齐
          height: TITLE_LINE + 5,
          marginBottom: 6,
          borderBottomWidth: 1,
          borderBottomColor: color('border'),
          // 吸顶：滚过标题时它留在内容区上沿（底是页面底，行从下面穿过去）
          position: 'sticky',
          top: 0,
          zIndex: 1,
          backgroundColor: color('background'),
        }}
      >
        <Text
          testID={props.testID ? `${props.testID}-title` : undefined}
          class="text-foreground"
          style={{ flex: 1, fontSize: font('xl'), fontWeight: 600, lineHeight: TITLE_LINE }}
        >
          {props.title}
        </Text>
        {props.aside}
      </View>
      {props.desc ? (
        <Text
          class="text-muted-foreground"
          style={{
            fontSize: font('sm'),
            lineHeight: lineHeightOf(font('sm'), 1.6),
            marginTop: 2,
            marginBottom: 16,
          }}
        >
          {props.desc}
        </Text>
      ) : null}
      {props.children}
    </View>
  )
}

export interface SettingRowProps {
  label: string
  /** 行说明（标签下一行 12pt 次要色，可以换行）。 */
  desc?: string
  /** 行底分隔线（默认有；一组里最后一行传 `false`）。 */
  divider?: boolean
  /** 控件放在标签**下面**（宽控件：多行输入、路径、整行按钮组）。默认在右。 */
  stack?: boolean
  testID?: string
  children?: JSX.Element
}

/** 一行设置：左「标题 + 说明」，右控件（或 `stack` 时控件在下）。 */
export function SettingRow(props: SettingRowProps) {
  return (
    <View
      testID={props.testID}
      style={{
        flexDirection: props.stack ? 'column' : 'row',
        alignItems: props.stack ? 'stretch' : 'center',
        gap: props.stack ? 6 : 12,
        paddingVertical: 12,
        ...(props.divider === false
          ? {}
          : { borderBottomWidth: 1, borderBottomColor: color('border') }),
      }}
    >
      <View style={{ flex: 1, gap: 2 }}>
        <Text class="text-foreground" style={{ fontSize: font('base'), fontWeight: 500 }}>
          {props.label}
        </Text>
        {props.desc ? (
          <Text
            class="text-muted-foreground"
            style={{ fontSize: font('sm'), lineHeight: lineHeightOf(font('sm'), 1.5) }}
          >
            {props.desc}
          </Text>
        ) : null}
      </View>
      {props.children}
    </View>
  )
}
