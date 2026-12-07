// 输入框（M7 §5 的补充变体）：外观只在这里定义，页面只给行为。
//
// 为什么值得单独包一层：会话页输入区与提问卡的自定义回复用的是同一个 `Input`，
// 以前两处各自写高度 / 圆角 / 字号，改一处忘一处就出现「两个输入框不一样高」。
// 它不接管任何逻辑（提交、组合期、内容高度仍是页面的事），只统一外观。
//
// 三档外观：
// - `default`：36 高、圆角 `RADIUS`、内距 `8 10`，`Input` 自己就是那个方块；
// - `plain`：不要底色与描边（塞进带边框的输入容器里时用）；
// - `compact`：侧栏搜索框（B3，对齐桌面端 `.sidebar-search`）：高 26 / 圆角 7 /
//   内距 `0 8` / 字号 12，且**外面多一层 View** —— 图标与输入要在同一个胶囊里，
//   而「聚焦时底变白 + 描边主色」属于外层（`focusWithinStyle`：原生状态样式，不经 JS，
//   所以打字不会重插原生 `Input`）。

import { View } from 'nsh'
import type { JSX, InputRef, PasteEvent } from 'nsh'
import { Input } from 'nsh/base'
import { RADIUS, color, font, lineHeightOf, LINE } from './tokens'

/** 紧凑搜索框的圆角（桌面端 `.sidebar-search` 的 7）。 */
const COMPACT_RADIUS = 7

/** 紧凑搜索框的高度（桌面端 26；`TextField` 默认档是 36）。 */
const COMPACT_HEIGHT = 26

export interface TextFieldProps {
  value: string
  placeholder?: string
  /** 见文件头三档。 */
  variant?: 'default' | 'plain' | 'compact'
  /** `compact` 档的前置内容（搜索图标）：与输入同在胶囊里，不占额外高度。 */
  leading?: JSX.Element
  multiline?: boolean
  /** `submit`：Enter 提交、Shift+Enter 换行（多行输入几乎总是要这个）。 */
  submitBehavior?: 'submit' | 'blurAndSubmit' | 'newline'
  /** 固定高度（输入区随内容长高时由页面算好再传进来）。 */
  height?: number
  minHeight?: number
  maxHeight?: number
  testID?: string
  /** 撑满一行里的剩余空间（与 `Button.stretch` 同一件事）。 */
  stretch?: boolean
  onChange: (value: string) => void
  onSubmit?: (text: string) => void
  /** 输入法组合期（组合中的拼音不是正文）。 */
  onComposition?: (composing: boolean) => void
  /** 用户挪了光标 / 改了选区（UTF-16）。只有按会话记光标时才需要，纯透传。 */
  onSelectionChange?: (start: number, end: number) => void
  /**
   * 用户粘贴了（含剪贴板里的图片与文件管理器复制的文件）：纯透传。
   *
   * 文本照旧正常插入（默认 `pasteBehavior`）—— 页面的回调只负责「顺手把带来的文件收下」，
   * 不该拦掉用户粘的文字。
   */
  onPaste?: (e: PasteEvent) => void
  /** 内容变大 / 变小时报高度，页面据此调整 `height`。 */
  onContentHeight?: (height: number) => void
  /** 原生输入框的 ref（`focus()` / `setSelection()`）：页面要把焦点送进来时用。 */
  inputRef?: InputRef | ((node: InputRef) => void)
}

export function TextField(props: TextFieldProps) {
  const variant = (): 'default' | 'plain' | 'compact' => props.variant ?? 'default'
  const plain = (): boolean => variant() === 'plain'

  const onChange = ({ value }: { value: string }): void => props.onChange(value)
  const onSubmit = ({ text }: { text: string }): void => props.onSubmit?.(text)
  const onCompositionChange = ({ composing }: { composing: boolean }): void =>
    props.onComposition?.(composing)
  const onSelectionChange = ({ start, end }: { start: number; end: number }): void =>
    props.onSelectionChange?.(start, end)
  const onPaste = (e: PasteEvent): void => props.onPaste?.(e)
  const onContentSizeChange = ({ size }: { size: { height: number } }): void =>
    props.onContentHeight?.(size.height)

  // 紧凑档：外层胶囊负责底 / 描边 / 聚焦态，里层 `Input` 只负责打字
  if (variant() === 'compact') {
    return (
      <View
        class="bg-input"
        style={{
          flexDirection: 'row',
          alignItems: 'center',
          gap: 6,
          height: COMPACT_HEIGHT,
          paddingHorizontal: 8,
          borderRadius: COMPACT_RADIUS,
          // 描边常驻但透明：聚焦时只换颜色，不换厚度（否则内容会跳 1pt）
          borderWidth: 1,
          borderColor: 'transparent',
          ...(props.stretch ? { alignSelf: 'stretch' } : {}),
        }}
        // 桌面端 `.sidebar-search:focus-within`：底变白 + 描边主色
        focusWithinStyle={{ backgroundColor: color('background'), borderColor: color('primary') }}
      >
        {props.leading}
        <Input
          ref={props.inputRef}
          testID={props.testID}
          value={props.value}
          placeholder={props.placeholder}
          class="bg-transparent text-foreground"
          style={{
            flex: 1,
            alignSelf: 'stretch',
            paddingHorizontal: 0,
            paddingVertical: 0,
            fontSize: font('sm'),
            placeholderColor: color('muted-foreground'),
            caretColor: color('primary'),
          }}
          onChange={onChange}
          onSubmit={onSubmit}
          onCompositionChange={onCompositionChange}
          onSelectionChange={onSelectionChange}
          onPaste={onPaste}
          onContentSizeChange={onContentSizeChange}
        />
      </View>
    )
  }

  return (
    <Input
      ref={props.inputRef}
      testID={props.testID}
      multiline={props.multiline}
      submitBehavior={props.submitBehavior}
      value={props.value}
      placeholder={props.placeholder}
      class={plain() ? 'bg-transparent text-foreground' : 'bg-input text-foreground'}
      style={{
        flex: props.stretch ? 1 : undefined,
        height: props.height,
        minHeight: props.minHeight ?? 36,
        maxHeight: props.maxHeight,
        // 桌面端 `textarea { padding: 6px 0; }`：**左右不吃内距** —— 缩进由外层容器给
        // （`.input-wrapper` 的左 12）。这里若给 6，文字左边距会变成 18，与桌面端差 6pt。
        paddingHorizontal: plain() ? 0 : 10,
        paddingVertical: plain() ? 6 : 8,
        borderRadius: RADIUS,
        fontSize: font('base'),
        // 桌面端 `textarea { line-height: 1.5 }`（14 × 1.5 = 21）：多行输入行间不拥不散
        lineHeight: plain() ? lineHeightOf(font('base'), LINE.reasoning) : undefined,
        placeholderColor: color('muted-foreground'),
        caretColor: color('primary'),
      }}
      onChange={onChange}
      onSubmit={onSubmit}
      onCompositionChange={onCompositionChange}
      onSelectionChange={onSelectionChange}
      onPaste={onPaste}
      onContentSizeChange={onContentSizeChange}
    />
  )
}
