// 压缩摘要（`role:'summary'`）的投影与折叠态文案（纯函数，可单测）。
//
// 为什么不靠正文前缀认：`[上下文摘要]` 那套前缀来自桌面端的 systemLabel，
// 而 core 写的摘要**没有**那个前缀（`raw` 以 `# Conversation history` 开头，`ai` 是模型自由文本）。

import { expect, test } from 'nsh/test'
import {
  applyAssistantPatch,
  isInterrupted,
  isStreamingUi,
  reasoningElapsedOf,
  reasoningOf,
  summaryView,
  textOf,
  toMessageDTOs,
  type EngineMessage,
} from './host-messages'
import { buildRows } from './message-rows'

test('summary 消息：按 role 认，带出方式与压缩后占用', () => {
  const [dto] = toMessageDTOs([
    {
      id: 'sum-1',
      role: 'summary',
      content: '# Conversation history\n\n## User\n说了点什么',
      timestamp: 1,
      uiData: { compressMode: 'raw', contextTokens: 12500 },
    },
  ])
  expect(dto.summary).toBe(true)
  expect(dto.summaryMode).toBe('raw')
  expect(dto.summaryTokens).toBe(12500)
  // 行模型里它照常占一行（system 不会因空正文被丢掉，也不会并进工具组）
  expect(buildRows([dto]).length).toBe(1)

  const view = summaryView(dto)
  expect(view.tag).toBe('上下文已压缩')
  // 12500 → 12.5k（整数 k 不带多余的 .0，与 core `format_tokens` 同口径）
  expect(view.meta ?? '').toContain('正文压缩')
  expect(view.meta ?? '').toContain('压缩后约 12.5k')
})

test('summary 缺 uiData（老数据 / 手写）→ 只有标签，不编副标题', () => {
  const [dto] = toMessageDTOs([
    { id: 'sum-2', role: 'summary', content: '一段老摘要', timestamp: 1 },
  ])
  expect(dto.summary).toBe(true)
  expect(dto.summaryMode).toBeUndefined()
  expect(dto.summaryTokens).toBeUndefined()
  expect(summaryView(dto).meta).toBe(null)
})

test('非 summary 的系统消息不带压缩字段（照旧走 systemLabel）', () => {
  const [dto] = toMessageDTOs([
    { id: 'sys-1', role: 'system', content: '环境检查通过', timestamp: 1 },
  ])
  expect(dto.role).toBe('system')
  expect(dto.summary).toBeUndefined()
})

test('中断标记：`pending` 与 `interrupted` 都算「已中断」，且不再当成还在流式', () => {
  const [pending, repaired, live, plain] = toMessageDTOs([
    // 引擎落的未定稿占位还留在库里：进程崩在轮次中途，`streaming` 也没人清
    {
      id: 'p',
      role: 'assistant',
      content: '半截',
      timestamp: 1,
      streaming: true,
      uiData: { pending: true },
    },
    // `repair_tail` 修过的行：标成「已中断」，模型看到的是「这条被截断了」
    { id: 'r', role: 'assistant', content: '半截', timestamp: 2, uiData: { interrupted: true } },
    { id: 'l', role: 'assistant', content: '写完', timestamp: 3, streaming: true },
    { id: 'n', role: 'assistant', content: '正常', timestamp: 4 },
  ])
  expect(isInterrupted(pending)).toBe(true)
  expect(isInterrupted(repaired)).toBe(true)
  // 关键：库里留着 `streaming` 也不能算在跑 —— 否则重开崩掉的会话会看到光标一直闪
  expect(isStreamingUi(pending)).toBe(false)
  expect(isStreamingUi(plain)).toBe(false)
  expect(isInterrupted(live)).toBe(false)
  expect(isStreamingUi(live)).toBe(true)
})

test('思考过程与流式标记投影到 DTO；只有思考没有正文也占一行', () => {
  const [dto] = toMessageDTOs([
    {
      id: 'a1',
      role: 'assistant',
      content: '',
      reasoningContent: '先看一下目录，再决定下一步',
      timestamp: 1,
      streaming: true,
    },
  ])
  expect(reasoningOf(dto)).toBe('先看一下目录，再决定下一步')
  expect((dto as { streaming?: boolean }).streaming).toBe(true)
  // 空白思考不算内容（不凭空长出一行空气泡）
  const [blank] = toMessageDTOs([
    { id: 'a2', role: 'assistant', content: '', reasoningContent: '  \n ', timestamp: 2 },
  ])
  expect(reasoningOf(blank)).toBe('')
  expect(buildRows([blank]).length).toBe(0)
  // 有思考就要占行，否则界面上就是「发了消息、什么都不动」
  expect(buildRows([dto]).length).toBe(1)
})

/** 一条空的 assistant（引擎 `assistant_message_created` 的形状） */
function streaming(overrides: Partial<EngineMessage> = {}): EngineMessage {
  return { id: 'a1', role: 'assistant', content: '', timestamp: 1, streaming: true, ...overrides }
}

// 引擎流式期间只回增量（`patch.contentDelta` / `reasoningDelta`）：漏接的后果不是「慢一点」，
// 而是气泡在整轮结束前一直是空的 —— 这几条钉的就是那个「漏接」。
test('流式补丁：正文增量逐帧拼接到现有正文上', () => {
  let message = streaming()
  message = applyAssistantPatch(message, { contentDelta: '现在', streaming: true })
  expect(textOf(message.content)).toBe('现在')
  message = applyAssistantPatch(message, { contentDelta: '是下午三点', streaming: true })
  expect(textOf(message.content)).toBe('现在是下午三点')
  expect(message.streaming).toBe(true)
})

test('流式补丁：思考增量单独拼，正文不受影响', () => {
  let message = streaming()
  message = applyAssistantPatch(message, { reasoningDelta: '先看时', streaming: true })
  message = applyAssistantPatch(message, { reasoningDelta: '间。', streaming: true })
  expect(reasoningOf(toMessageDTOs([message])[0])).toBe('先看时间。')
  // 思考帧不带 `contentDelta`：正文必须保持原样（不能被清空）
  expect(textOf(message.content)).toBe('')
})

test('流式补丁：定稿帧的全文覆盖已拼的内容', () => {
  let message = streaming()
  message = applyAssistantPatch(message, { contentDelta: '半截', streaming: true })
  // 工具调用后的定稿帧 / 本轮结束帧：带全文 + streaming:false
  message = applyAssistantPatch(message, {
    content: '半截正文，已经定稿',
    reasoningContent: '先看时间。',
    streaming: false,
    reasoningElapsedMs: 1200,
  })
  expect(textOf(message.content)).toBe('半截正文，已经定稿')
  expect(message.streaming).toBe(false)
  const [dto] = toMessageDTOs([message])
  expect(reasoningOf(dto)).toBe('先看时间。')
  expect(reasoningElapsedOf(dto)).toBe(1200)
})

test('流式补丁：一帧里既有全文又有增量时以全文为准（不拼两遍）', () => {
  const message = applyAssistantPatch(streaming({ content: 'abc' }), {
    content: 'abcdef',
    contentDelta: 'def',
  })
  expect(textOf(message.content)).toBe('abcdef')
})

test('流式补丁：宿主不认识 / 不该改的字段原样保留', () => {
  const before = streaming({ content: '初始' })
  // usage / model 这类字段本端不消费：不因为「没接」就把已有字段抹掉
  const after = applyAssistantPatch(before, { usage: { total: 1 }, model: 'm1' })
  expect(textOf(after.content)).toBe('初始')
  expect(after.streaming).toBe(true)
  // 富内容消息（带图）不吃正文增量（否则字符串会盖掉块数组）
  const rich = applyAssistantPatch(
    streaming({ content: [{ type: 'text', text: '看图' }] }),
    { contentDelta: '不该拼上去' },
  )
  expect(Array.isArray(rich.content)).toBe(true)
})
