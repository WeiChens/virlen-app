// 压缩摘要（`role:'summary'`）的投影与折叠态文案（纯函数，可单测）。
//
// 为什么不靠正文前缀认：`systemLabel` 那套 `[上下文摘要]` 是客端早年从桌面拷贝的口径，
// 而 core 写的摘要**没有**那个前缀（`raw` 以 `# Conversation history` 开头，`ai` 是模型自由文本）。

import { expect, test } from 'nsh/test'
import { reasoningOf, summaryView, toMessageDTOs } from './host-messages'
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
