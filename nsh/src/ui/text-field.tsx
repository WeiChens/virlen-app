// 输入框（M7 §5 的补充变体）：外观只在这里定义，页面只给行为。
//
// 为什么值得单独包一层：会话页输入区与提问卡的自定义回复用的是同一个 `Input`，
// 以前两处各自写高度 / 圆角 / 字号，改一处忘一处就出现「两个输入框不一样高」。
// 它不接管任何逻辑（提交、组合期、内容高度仍是页面的事），只统一外观。

import { Input } from 'nsh/base'
import { RADIUS } from './tokens'

export interface TextFieldProps {
  value: string
  placeholder?: string
  multiline?: boolean
  /** `submit`：Enter 提交、Shift+Enter 换行（多行输入几乎总是要这个）。 */
  submitBehavior?: 'submit' | 'blurAndSubmit' | 'newline'
  /** 固定高度（输入区随内容长高时由页面算好再传进来）。 */
  height?: number
  minHeight?: number
  maxHeight?: number
  testID?: string
  onChange: (value: string) => void
  onSubmit?: (text: string) => void
  /** 输入法组合期（组合中的拼音不是正文）。 */
  onComposition?: (composing: boolean) => void
  /** 内容变大 / 变小时报高度，页面据此调整 `height`。 */
  onContentHeight?: (height: number) => void
}

export function TextField(props: TextFieldProps) {
  const minHeight = props.minHeight ?? 36
  return (
    <Input
      testID={props.testID}
      multiline={props.multiline}
      submitBehavior={props.submitBehavior}
      value={props.value}
      placeholder={props.placeholder}
      style={{
        height: props.height,
        minHeight,
        maxHeight: props.maxHeight,
        paddingHorizontal: 10,
        paddingVertical: 8,
        borderRadius: RADIUS,
        backgroundColor: 'var(--input)',
        color: 'var(--foreground)',
        fontSize: 14,
        placeholderColor: 'var(--muted-foreground)',
        caretColor: 'var(--primary)',
      }}
      onChange={({ value }) => props.onChange(value)}
      onSubmit={({ text }) => props.onSubmit?.(text)}
      onCompositionChange={({ composing }) => props.onComposition?.(composing)}
      onContentSizeChange={({ size }) => props.onContentHeight?.(size.height)}
    />
  )
}
