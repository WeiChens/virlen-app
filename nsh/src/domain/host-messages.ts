// 引擎消息（`virlen-core` 的 `Message`）→ 复用 M4 行模型所需的 `MessageDTO`。
//
// 为什么要转换而不是另写一套行渲染：行拼装（连续工具合成一组、空正文不占行、折叠态不放正文）
// 在 M4 已经钉过用例，宿主再写一遍等于把同一批判据复制成第二份。这里只做字段搬运，
// 判据全部留在 `message-rows.ts`。
//
// ⚠️ 工具名 / 入参**只能**从发起它的 assistant 的 `toolCalls[]` 反查（引擎的 tool 消息里没有
// 工具名）。查不到就留空 —— 与手机端同一条纪律：不猜。

import type { MessageDTO } from '../shared/remote/index'
import { formatToolArgs, summarizeToolArgs } from '../shared/remote/index'

/** `virlen-core` 的 `Message`（serde camelCase，见 `agent/types.rs`）。 */
export interface EngineMessage {
  id: string
  role: string
  content: unknown
  toolCalls?: { id: string; name: string; input: unknown }[] | null
  reasoningContent?: string | null
  toolCallId?: string | null
  isError?: boolean | null
  timestamp: number
  streaming?: boolean | null
}

/** 正文是字符串或 parts[]（图片等富内容一期只取文本 part）。 */
export function textOf(content: unknown): string {
  if (typeof content === 'string') return content
  if (Array.isArray(content)) {
    return content
      .map((part) =>
        part && typeof part === 'object' && typeof (part as { text?: unknown }).text === 'string'
          ? (part as { text: string }).text
          : '',
      )
      .join('')
  }
  return ''
}

/** `assistant.toolCalls[]` 的索引：`toolCallId` → 名字与入参。 */
function callIndex(messages: readonly EngineMessage[]): Map<string, { name: string; input: unknown }> {
  const index = new Map<string, { name: string; input: unknown }>()
  for (const message of messages) {
    for (const call of message.toolCalls ?? []) {
      index.set(call.id, { name: call.name, input: call.input })
    }
  }
  return index
}

/**
 * 一条引擎消息 → `MessageDTO`；返回 `null` 表示**这条不显示**。
 *
 * 不显示的两类：`vision_image`（给模型看的注入消息，不是对话）与未知角色 ——
 * 让未知角色静默消失，比把它当用户消息塞进列表更安全（后者会污染上下文观感）。
 */
function convert(
  message: EngineMessage,
  calls: Map<string, { name: string; input: unknown }>,
): MessageDTO | null {
  if (message.role === 'vision_image') return null
  const role: MessageDTO['role'] | null =
    message.role === 'user'
      ? 'user'
      : message.role === 'assistant'
        ? 'assistant'
        : message.role === 'tool'
          ? 'tool'
          : message.role === 'summary' || message.role === 'feedback' || message.role === 'system'
            ? 'system'
            : null
  if (!role) return null

  const text = textOf(message.content)
  const call = message.toolCallId ? calls.get(message.toolCallId) : undefined
  const dto: MessageDTO = {
    id: message.id,
    role,
    text,
    createdAt: message.timestamp,
  }
  if (message.isError) dto.isError = true
  if (call) {
    dto.toolName = call.name
    const summary = summarizeToolArgs(call.name, call.input)
    if (summary) dto.toolArgs = summary
    const full = formatToolArgs(call.input)
    if (full) dto.toolArgsFull = full
  }
  return dto
}

export function toMessageDTOs(messages: readonly EngineMessage[]): MessageDTO[] {
  const calls = callIndex(messages)
  const out: MessageDTO[] = []
  for (const message of messages) {
    const dto = convert(message, calls)
    if (dto) out.push(dto)
  }
  return out
}

/** 流式定稿判据：引擎在正文追加期间把 `streaming` 置 true。 */
export function isStreaming(message: EngineMessage): boolean {
  return message.streaming === true
}
