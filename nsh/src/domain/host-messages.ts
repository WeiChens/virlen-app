// 引擎消息（`virlen-core` 的 `Message`）→ 复用 M4 行模型所需的 `MessageDTO`。
//
// 为什么要转换而不是另写一套行渲染：行拼装（连续工具合成一组、空正文不占行、折叠态不放正文）
// 在 M4 已经钉过用例，宿主再写一遍等于把同一批判据复制成第二份。这里只做字段搬运，
// 判据全部留在 `message-rows.ts`。
//
// ⚠️ 工具名 / 入参**只能**从发起它的 assistant 的 `toolCalls[]` 反查（引擎的 tool 消息里没有
// 工具名）。查不到就留空 —— 与手机端同一条纪律：不猜。

import type { MessageDTO } from './host-dto'
import { formatToolArgs, summarizeToolArgs } from './tool-args'
import { copy } from './copy'

/**
 * 本端内部的 `MessageDTO`：多带一份**原始工具入参**。
 *
 * 为什么不能只靠 `toolArgsFull`：那是格式化后的 JSON 字符串，带着两处损失 ——
 * 超 5000 字符会中间省略（正好是 `write_file` 的大文件），路径也被缩短过。
 * 而工具卡的 diff（`domain/tool-diff.ts`）要的就是原文。
 *
 * 为什么不在 `MessageDTO` 上加字段：那是与桌面端对齐的展示投影（`domain/host-dto.ts`），
 * 加一个只有本端用的字段只会让契约漂移。所以只在本地类型上加，
 * 消费方一律走 `toolInputOf()`（唯一的取值口径，不直接转）。
 */
export interface HostMessageDTO extends MessageDTO {
  toolInput?: unknown
  /**
   * 这条消息带的图片引用（`attachment://…` 或 `data:`），顺序与 content 里的块一致。
   *
   * 为什么不放进 `MessageDTO`：那是与桌面端对齐的展示投影，而图片引用是本端自己的口径。
   * 取值只走 `imagesOf()`。
   */
  images?: string[]
  /**
   * 这条是压缩产物（`role:'summary'`）。
   *
   * 为什么不靠正文前缀判（`systemLabel` 里的 `[上下文摘要]`）：core 的摘要**没有**那个前缀
   * （`raw` 以 `# Conversation history` 开头，`ai` 是模型自由文本）—— 按前缀认只会认不出来。
   */
  summary?: boolean
  /** 压缩方式（`ui_data.compressMode`）；老数据 / 手写的 summary 没有 */
  summaryMode?: 'ai' | 'raw'
  /** 压缩后的上下文占用（`ui_data.contextTokens`，本地估算） */
  summaryTokens?: number
  /**
   * 这一轮在生成过程中被打断（core 的 `ui_data.pending` / `ui_data.interrupted`）。
   *
   * 取值只走 `isInterrupted()`：判据在 `convert` 里落成这一个布尔，界面不各自去读 uiData。
   */
  interrupted?: boolean
  /**
   * 思考过程（引擎的 `reasoningContent`；思考类模型才有）。
   *
   * 为什么不放进 `MessageDTO`：那是与桌面端对齐的展示投影，思考过程只在本端这一层加。
   * 取值只走 `reasoningOf()`。
   */
  reasoning?: string
  /** 这条还在流式追加（引擎的 `streaming`）：思考区据此说「思考中」而不是一个已定的时长 */
  streaming?: boolean
  /** 思考用时（毫秒，引擎的 `reasoningElapsedMs`）：只有「思考结束」之后的那几帧才带 */
  reasoningElapsed?: number
}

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
  /** 思考用时（毫秒）：引擎在「思考结束」时算好，随之后的帧一起下发 */
  reasoningElapsedMs?: number | null
  /** core 的 `ui_data` 原样：压缩标记与崩溃标记都在这里，没有的键就是没有 */
  uiData?: {
    compressMode?: string
    contextTokens?: number
    /** 引擎在轮次开始落的**未定稿占位**：库里还留着它 = 进程在那轮中途退出 */
    pending?: boolean
    /** `repair_tail` 修过的行：这一轮被中断，正文可能只有半截 */
    interrupted?: boolean
  } | null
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

/**
 * 正文里的图片引用（`attachment://…` 或 `data:`）。
 *
 * 只收这两种：引擎只认 `attachment://` 引用（其余 url 原样交给 Provider），而远程图片 / 本地路径
 * 在本端无从加载 —— 收了也只会渲染成一块空白。
 */
export function imageRefsOf(content: unknown): string[] {
  if (!Array.isArray(content)) return []
  const refs: string[] = []
  for (const part of content) {
    if (!part || typeof part !== 'object') continue
    const block = part as { type?: unknown; image_url?: { url?: unknown } }
    if (block.type !== 'image_url') continue
    const url = block.image_url?.url
    if (typeof url !== 'string' || !url) continue
    if (!url.startsWith('attachment://') && !url.startsWith('data:')) continue
    refs.push(url)
  }
  return refs
}

/** 这条消息的图片引用（没有就是空表）。 */
export function imagesOf(message: MessageDTO): readonly string[] {
  return (message as HostMessageDTO).images ?? []
}

/** 思考过程全文（没有就是空串）；界面上不应该凭它猜「思考了多久」。 */
export function reasoningOf(message: MessageDTO): string {
  return (message as HostMessageDTO).reasoning ?? ''
}

/**
 * 思考用时（毫秒，`null` = 引擎还没算出来）。
 *
 * 只取引擎给的值：思考刚开始的那几秒没有这个数（引擎在「思考结束」时才算），
 * 界面在它缺席时什么都不显示 —— 不自己拿时间戳减一个出来。
 */
export function reasoningElapsedOf(message: MessageDTO): number | null {
  const value = (message as HostMessageDTO).reasoningElapsed
  return typeof value === 'number' && value >= 0 ? value : null
}

/**
 * 这一轮是不是在生成过程中被打断。
 *
 * 两个标记同义（都来自 core 的 `ui_data`）：`pending` = 引擎落的未定稿占位还留在库里
 * （进程崩在轮次中途），`interrupted` = `repair_tail` 已经把那一行修成了「已中断」。
 */
function hasInterruptMark(ui: EngineMessage['uiData']): boolean {
  return ui?.pending === true || ui?.interrupted === true
}

/** 中断标记（`false` = 正常消息）。界面取这一条，不各自去读 `uiData`。 */
export function isInterrupted(message: MessageDTO): boolean {
  return (message as HostMessageDTO).interrupted === true
}

/**
 * 还在写的那一条（真流式）。
 *
 * 被中断的那条库里可能还带着 `streaming: true`（未定稿占位就是这么落的）—— 不能当成在跑：
 * 否则重开一条崩掉的会话会看见光标一直闪、动作条永远不出来。桌面端同一条判据
 * （`streamingUi = message.streaming && !interruptedPending`）。
 */
export function isStreamingUi(message: MessageDTO): boolean {
  return (message as HostMessageDTO).streaming === true && !isInterrupted(message)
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
): HostMessageDTO | null {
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
  const dto: HostMessageDTO = {
    id: message.id,
    role,
    text,
    createdAt: message.timestamp,
  }
  const images = imageRefsOf(message.content)
  if (images.length > 0) dto.images = images
  if (message.role === 'summary') {
    dto.summary = true
    const mode = message.uiData?.compressMode
    if (mode === 'ai' || mode === 'raw') dto.summaryMode = mode
    const tokens = message.uiData?.contextTokens
    if (typeof tokens === 'number' && tokens > 0) dto.summaryTokens = tokens
  }
  if (message.isError) dto.isError = true
  if (typeof message.reasoningContent === 'string' && message.reasoningContent.trim()) {
    dto.reasoning = message.reasoningContent
  }
  if (typeof message.reasoningElapsedMs === 'number' && message.reasoningElapsedMs >= 0) {
    dto.reasoningElapsed = message.reasoningElapsedMs
  }
  if (hasInterruptMark(message.uiData)) dto.interrupted = true
  if (message.streaming === true) dto.streaming = true
  if (call) {
    dto.toolName = call.name
    dto.toolInput = call.input
    const summary = summarizeToolArgs(call.name, call.input)
    if (summary) dto.toolArgs = summary
    const full = formatToolArgs(call.input)
    if (full) dto.toolArgsFull = full
  }
  return dto
}

export function toMessageDTOs(messages: readonly EngineMessage[]): HostMessageDTO[] {
  const calls = callIndex(messages)
  const out: HostMessageDTO[] = []
  for (const message of messages) {
    const dto = convert(message, calls)
    if (dto) out.push(dto)
  }
  return out
}

/**
 * 工具调用的**原始入参**（没有就是 `undefined`）。
 *
 * 只有本端投影带这个字段（`HostMessageDTO`）；入参是 `MessageDTO` 的地方（行模型与客端共用）
 * 取不到是正常的，所以转换只发生在这一个函数里。
 */
export function toolInputOf(message: MessageDTO): unknown {
  return (message as HostMessageDTO).toolInput
}

/** 流式定稿判据：引擎在正文追加期间把 `streaming` 置 true。 */
export function isStreaming(message: EngineMessage): boolean {
  return message.streaming === true
}

/**
 * 把一帧 `assistant_message_updated` 的补丁合并进那条消息（纯函数，输入不改、输出新对象）。
 *
 * 引擎**流式期间只回增量**（`agent/llm_round.rs` 的 `flush_stream_state`，约 33ms 一帧）：
 * `contentDelta` 拼在现有正文后面、`reasoningDelta` 拼在现有思考后面。若每帧回全量，
 * 单帧载荷会随正文变长而线性增长（O(n²)）—— 所以这里的拼接不是可选项，漏了它就是「气泡一直是空的，
 * 直到这一轮结束重拉库才出现」。
 *
 * 定稿帧（工具调用后 / 本轮结束）反过来带**全文** `content` / `reasoningContent`，整条覆盖；
 * 思考快照被模型改写时也是 `reasoningContent` 覆盖。
 *
 * 一帧里同时有全文与增量时**以全文为准**：桌面端（`services/chat/event-handler.ts` 的
 * `resolveAssistantPatch`）写的是「增量优先」，而那样会把已经含在全文里的那一段再拼一遍（正文翻倍）。
 * 引擎现实里不会发这种帧，这里只选一个不会错的方向，不镜像那个写法。
 */
export function applyAssistantPatch(
  message: EngineMessage,
  patch: Record<string, unknown>,
): EngineMessage {
  const next: EngineMessage = { ...message }
  const full = patch.content
  if (typeof full === 'string' || Array.isArray(full)) {
    next.content = full
  } else if (typeof patch.contentDelta === 'string' && typeof next.content === 'string') {
    // 富内容（图片块）不吃增量：那种消息的正文只能由全文帧改
    next.content = next.content + patch.contentDelta
  }
  if (typeof patch.reasoningContent === 'string') {
    next.reasoningContent = patch.reasoningContent
  } else if (typeof patch.reasoningDelta === 'string') {
    next.reasoningContent = `${next.reasoningContent ?? ''}${patch.reasoningDelta}`
  }
  if (typeof patch.streaming === 'boolean') next.streaming = patch.streaming
  if (Array.isArray(patch.toolCalls)) {
    next.toolCalls = patch.toolCalls as EngineMessage['toolCalls']
  }
  if (typeof patch.reasoningElapsedMs === 'number') {
    next.reasoningElapsedMs = patch.reasoningElapsedMs
  }
  return next
}

/** 12500 → 12.5k（与 core `format_tokens` 同口径：整数 k 不带多余的 .0）。 */
function formatTokens(tokens: number): string {
  if (tokens < 1000) return String(tokens)
  const k = tokens / 1000
  return Number.isInteger(k) ? `${k.toFixed(0)}k` : `${k.toFixed(1)}k`
}

/**
 * 摘要卡的折叠态文案：标签 + 副标题（`null` = 这条不带任何副标题信息）。
 *
 * 正文不进这里：它可能是**几万字符**（正文压缩的产物），折叠态只给一行预览
 * （预览由 `systemLabel` 从正文取第一行），点开才渲染全文。
 */
export function summaryView(message: MessageDTO): { tag: string; meta: string | null } {
  const dto = message as HostMessageDTO
  const mode =
    dto.summaryMode === 'ai'
      ? copy.hostCompressModeAi
      : dto.summaryMode === 'raw'
        ? copy.hostCompressModeRaw
        : ''
  const tokens = dto.summaryTokens ? copy.hostSummaryTokens(formatTokens(dto.summaryTokens)) : ''
  const meta = [mode, tokens].filter(Boolean).join(' · ')
  return { tag: copy.hostSummaryTag, meta: meta || null }
}
