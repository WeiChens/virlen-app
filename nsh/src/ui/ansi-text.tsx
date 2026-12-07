// ANSI 输出的渲染（B9）：把工具输出切成带色的段，套上**和 Markdown 代码块一样的外壳**。
//
// ⚠️ 颜色只能来自 `ansi-*` token（`color()` 已解析值）。这 16 个值在浅深两档取同一组：
// 代码块底色 `code-body-bg` 两档都是 #282c34，用语义 token（`danger` / `success`）会在
// 浅色档的深底上暗到看不清 —— 那组值是按 One Dark 的深底调的（见 theme.json）。
//
// ⚠️ span 是 `<Text>` 的子元素，**不是可查询视图**（探针实测：子 span 的 `testID` 命中 0）：
// 颜色只能在真机截图里看，无头下能钉的只有「文本里不再出现转义字面量」。

import { Text, View } from 'nsh'
import type { TextStyle } from 'nsh'
import { ansiSpans, type AnsiColor, type AnsiSpan } from '../domain/ansi'
import { codeBlockSurface, codeBlockTextStyle } from './markdown'
import type { ColorToken } from './tokens'
import { color } from './tokens'

/** 16 色语义名 → token 名（唯一映射点：`domain/ansi.ts` 只管语义，不管外观）。 */
const TOKEN_OF: Record<AnsiColor, ColorToken> = {
  black: 'ansi-black',
  red: 'ansi-red',
  green: 'ansi-green',
  yellow: 'ansi-yellow',
  blue: 'ansi-blue',
  magenta: 'ansi-magenta',
  cyan: 'ansi-cyan',
  white: 'ansi-white',
  'bright-black': 'ansi-bright-black',
  'bright-red': 'ansi-bright-red',
  'bright-green': 'ansi-bright-green',
  'bright-yellow': 'ansi-bright-yellow',
  'bright-blue': 'ansi-bright-blue',
  'bright-magenta': 'ansi-bright-magenta',
  'bright-cyan': 'ansi-bright-cyan',
  'bright-white': 'ansi-bright-white',
}

function spanStyle(span: AnsiSpan): TextStyle {
  const style: TextStyle = {}
  if (span.color) style.color = color(TOKEN_OF[span.color])
  // 代码块本身就重，粗体只加一档（与 Markdown 的 `strong` 同值）
  if (span.bold) style.fontWeight = 600
  if (span.dim) style.opacity = 0.7
  if (span.underline) style.textDecorationLine = 'underline'
  return style
}

/** 一段带 ANSI 颜色的输出：外层是代码块外壳，里面一行一个 `<Text>` 树。 */export function AnsiText(props: { text: string; testID?: string }) {
  const spans = (): readonly AnsiSpan[] => ansiSpans(props.text)
  return (
    <View testID={props.testID} selectable={true} style={codeBlockSurface()}>
      <Text style={codeBlockTextStyle()}>
        {spans().map((span) => (
          <Text style={spanStyle(span)}>{span.text}</Text>
        ))}
      </Text>
    </View>
  )
}
