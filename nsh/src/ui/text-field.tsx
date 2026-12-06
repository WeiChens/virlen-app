// 输入框（M7 §5 的补充变体）：外观只在这里定义，页面只给行为。
//
// 为什么值得单独包一层：会话页输入区与提问卡的自定义回复用的是同一个 `Input`，
// 以前两处各自写高度 / 圆角 / 字号，改一处忘一处就出现「两个输入框不一样高」。
// 它不接管任何逻辑（提交、组合期、内容高度仍是页面的事），只统一外观。

import { Input } from 'nsh/base'
import type { InputRef } from 'nsh'
import { RADIUS, color } from './tokens'

export interface TextFieldProps {
  value: string
  placeholder?: string
  /** `plain`：不要底色与描边（塞进带边框的输入容器里时用）。 */
  variant?: 'default' | 'plain'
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
  /** 内容变大 / 变小时报高度，页面据此调整 `height`。 */
  onContentHeight?: (height: number) => void
  /** 原生输入框的 ref（`focus()` / `setSelection()`）：页面要把焦点送进来时用。 */
  inputRef?: InputRef | ((node: InputRef) => void)
}

export function TextField(props: TextFieldProps) {
  const plain = (): boolean => props.variant === 'plain'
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
        paddingHorizontal: plain() ? 6 : 10,
        paddingVertical: plain() ? 6 : 8,
        borderRadius: RADIUS,
        fontSize: 14,
        placeholderColor: color('muted-foreground'),
        caretColor: color('primary'),
      }}
      onChange={({ value }) => props.onChange(value)}
      onSubmit={({ text }) => props.onSubmit?.(text)}
      onCompositionChange={({ composing }) => props.onComposition?.(composing)}
      onSelectionChange={({ start, end }) => props.onSelectionChange?.(start, end)}
      onContentSizeChange={({ size }) => props.onContentHeight?.(size.height)}
    />
  )
}
