/**
 * QueryMessagesMessage — list_messages / read_messages 展开卡片（结构化 uiData 渲染）。
 *
 * 守五条：
 *   ① 有 `uiData.items` / `uiData.messages` 时，展开渲染的是**结构化清单/正文**，
 *      不再贴模型侧英文原文；
 *   ② 翻页提示（hasMore + nextCursor）与「最早一页」都来自 uiData；
 *   ③ `read_messages` 的工具调用摘要 / 错误 / 深度思考省略 / 截断标记都要出现；
 *   ④ 早退状态（未压缩 / 关键词无命中 …）按 `status` 本地化，不贴英文；
 *   ⑤ 旧消息（无 uiData）回落 content；收起时不渲染。
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { renderToStaticMarkup } from 'react-dom/server'
import QueryMessagesMessage from '@/ui/pages/chat/components/tool-call/QueryMessagesMessage'
import { t, tpl } from '@/ui/i18n'
import type { Message, ToolUseContent } from '@/types'

;(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT =
  true

const inst = new QueryMessagesMessage()

const listUse = (): ToolUseContent =>
  ({
    type: 'tool_use',
    id: 'tc1',
    name: 'list_messages',
    input: {},
  }) as ToolUseContent

const readUse = (): ToolUseContent =>
  ({
    type: 'tool_use',
    id: 'tc2',
    name: 'read_messages',
    input: { message_id: 'm3', window: [-1, 1] },
  }) as ToolUseContent

function resultMessage(
  uiData?: Record<string, any>,
  over: Record<string, any> = {},
): Message {
  return {
    id: 'r1',
    role: 'tool',
    content: 'RAW_MODEL_TEXT',
    uiData,
    timestamp: 0,
    ...over,
  } as Message
}

const renderView = (
  useContent: ToolUseContent,
  message?: Message,
  expand = true,
) =>
  renderToStaticMarkup(
    <>{inst.getExpandView({ useContent, message, expand }) as React.ReactNode}</>,
  )

const LIST_UI: Record<string, any> = {
  mode: 'list',
  status: 'success',
  total: 12,
  boundarySeq: 11,
  hasMore: true,
  nextCursor: 9,
  keyword: null,
  items: [
    {
      seq: 1,
      id: 'm1',
      role: 'user',
      timestamp: 1_700_000_000_000,
      preview: '你好，帮我看看这个文件',
      toolNames: [],
    },
    {
      seq: 2,
      id: 'm2',
      role: 'assistant',
      timestamp: 1_700_000_001_000,
      preview: '调用工具读文件',
      toolNames: ['read_file'],
    },
  ],
}

const WINDOW_UI: Record<string, any> = {
  mode: 'window',
  status: 'success',
  total: 6,
  anchorSeq: 3,
  startSeq: 2,
  endSeq: 4,
  boundarySeq: 6,
  clampedByBoundary: true,
  messages: [
    {
      seq: 2,
      id: 'm2',
      role: 'assistant',
      timestamp: 1_700_000_000_000,
      text: '调用 read_file 读取文件',
      textTruncated: false,
      hasAttachments: false,
      toolCalls: [
        { name: 'read_file', inputBrief: '{"path":"a.ts"}', inputTruncated: true },
      ],
      toolCallId: null,
      isError: null,
      hasReasoning: true,
    },
    {
      seq: 3,
      id: 'm3',
      role: 'tool',
      timestamp: 1_700_000_001_000,
      text: '',
      textTruncated: true,
      hasAttachments: true,
      toolCalls: [],
      toolCallId: 'tc1',
      isError: true,
      hasReasoning: false,
    },
  ],
}

describe('list_messages —— 展开视图渲染结构化时序', () => {
  it('有 uiData.items → 列出序号 / 摘要 / 工具 / id / 翻页提示，不出现模型侧英文', () => {
    const html = renderView(
      listUse(),
      resultMessage(LIST_UI, {
        content: 'Queryable history: #1..#10 (10 messages); conversation total: 12.',
      }),
    )
    expect(html).toContain('tool-msg-view')
    expect(html).toContain('#1')
    expect(html).toContain('#2')
    expect(html).toContain('你好，帮我看看这个文件')
    expect(html).toContain('调用工具读文件')
    expect(html).toContain('read_file')
    // 可查询区间 = boundarySeq - 1
    expect(html).toContain(tpl('可查询区间 $__range__', { range: '#1..#10' }))
    // 翻页提示带游标
    expect(html).toContain(
      tpl('还有更早的消息 · 继续查询 cursor=$__cursor__', { cursor: 9 }),
    )
    // 消息 id 可点复制
    expect(html).toContain(tpl('ID：$__id__', { id: 'm2' }))
    expect(html).not.toContain('Queryable history')
  })

  it('hasMore=false → 提示已是最早一页', () => {
    const html = renderView(
      listUse(),
      resultMessage({ ...LIST_UI, hasMore: false, nextCursor: null }),
    )
    expect(html).toContain(t('已是可查询区间最早一页'))
    expect(html).not.toContain('cursor=')
  })

  it('关键词查询 → 头部显示关键词', () => {
    const html = renderView(
      listUse(),
      resultMessage({ ...LIST_UI, keyword: '部署脚本' }),
    )
    expect(html).toContain(tpl('关键词 $__kw__', { kw: '部署脚本' }))
  })

  it('无 uiData.items（旧消息）→ 回落 content 原文', () => {
    const html = renderView(
      listUse(),
      resultMessage(undefined, { content: 'LEGACY_LIST_TEXT' }),
    )
    expect(html).toContain('LEGACY_LIST_TEXT')
  })

  it('折叠（expand=false）→ 什么都不渲染', () => {
    const html = renderView(listUse(), resultMessage(LIST_UI), false)
    expect(html).toBe('')
  })
})

describe('read_messages —— 展开视图渲染窗口消息', () => {
  it('有 uiData.messages → 渲染范围 / 正文 / 工具调用 / 错误 / 截断 / 附件 / 思考标记', () => {
    const html = renderView(
      readUse(),
      resultMessage(WINDOW_UI, {
        content: 'Window #2..#4 around anchor #3 (conversation total: 6).',
      }),
    )
    expect(html).toContain('tool-msg-view')
    expect(html).toContain(tpl('范围 $__range__', { range: '#2–#4' }))
    expect(html).toContain(tpl('锚点 $__anchor__', { anchor: '#3' }))
    expect(html).toContain('调用 read_file 读取文件')
    // 工具调用摘要（截断带省略号）
    expect(html).toContain('read_file')
    expect(html).toContain('a.ts')
    expect(html).toContain(tpl('工具调用 ID：$__id__', { id: 'tc1' }))
    expect(html).toContain(t('执行失败'))
    expect(html).toContain(t('深度思考已省略'))
    expect(html).toContain(t('正文已截断'))
    expect(html).toContain(t('含附件'))
    expect(html).toContain(t('无正文内容'))
    // 触及已压缩边界被裁剪的提示
    expect(html).toContain(
      tpl('窗口在 $__seq__ 处被截断（之后的消息已在上下文中）', { seq: '#4' }),
    )
    expect(html).not.toContain('Window #2..#4')
  })

  it('clampedByBoundary=false → 不出现截断提示', () => {
    const html = renderView(
      readUse(),
      resultMessage({ ...WINDOW_UI, clampedByBoundary: false }),
    )
    expect(html).not.toContain('处被截断')
  })

  it('无 uiData.messages（旧消息）→ 回落 content 原文', () => {
    const html = renderView(
      readUse(),
      resultMessage(undefined, { content: 'LEGACY_WINDOW_TEXT' }),
    )
    expect(html).toContain('LEGACY_WINDOW_TEXT')
  })
})

describe('早退状态 —— 按 status 本地化', () => {
  it('未压缩 → 本地化状态 + 会话条数，不出现英文原文', () => {
    const html = renderView(
      listUse(),
      resultMessage(
        { mode: 'list', status: 'not_compressed', total: 3 },
        { content: 'This conversation has not been compressed yet.' },
      ),
    )
    expect(html).toContain(t('未压缩，无需查询'))
    expect(html).toContain(tpl('会话共 $__count__ 条', { count: 3 }))
    expect(html).not.toContain('has not been compressed')
  })

  it('关键词无命中 → 文案带关键词，并给出可查询区间', () => {
    const html = renderView(
      listUse(),
      resultMessage(
        {
          mode: 'list',
          status: 'empty',
          total: 4,
          keyword: '不存在的词',
          boundarySeq: 5,
        },
        { content: 'No queryable message matches "不存在的词".' },
      ),
    )
    expect(html).toContain(tpl('没有匹配「$__kw__」的旧消息', { kw: '不存在的词' }))
    expect(html).toContain(tpl('可查询区间 $__range__', { range: '#1..#4' }))
    expect(html).not.toContain('No queryable message matches')
  })

  it('已在上下文 → 状态 + 锚点', () => {
    const html = renderView(
      readUse(),
      resultMessage({
        mode: 'window',
        status: 'in_context',
        anchorSeq: 6,
        boundarySeq: 6,
        total: 6,
      }),
    )
    expect(html).toContain(t('已在上下文中'))
    expect(html).toContain(tpl('锚点 $__anchor__', { anchor: '#6' }))
  })
})

describe('折叠态短文本', () => {
  it('window 成功 → 读取 #start–#end', () => {
    const html = renderToStaticMarkup(
      <>{inst.getShortText({ useContent: readUse(), message: resultMessage(WINDOW_UI) })}</>,
    )
    expect(html).toContain(tpl('读取 $__range__', { range: '#2–#4' }))
  })

  it('list 成功 → 时序区间 + 条数', () => {
    const html = renderToStaticMarkup(
      <>{inst.getShortText({ useContent: listUse(), message: resultMessage(LIST_UI) })}</>,
    )
    expect(html).toContain('#1–#2')
    expect(html).toContain('2')
  })

  it('早退状态 → 本地化状态（不是「读取 #undefined」）', () => {
    const html = renderToStaticMarkup(
      <>
        {inst.getShortText({
          useContent: readUse(),
          message: resultMessage({
            mode: 'window',
            status: 'budget_exceeded',
          }),
        })}
      </>,
    )
    expect(html).toContain(t('历史消息查询已达上限'))
  })
})

describe('消息 id 点击复制', () => {
  let host: HTMLDivElement
  let root: ReturnType<typeof createRoot>
  const writeText = vi.fn(() => Promise.resolve())

  beforeEach(() => {
    host = document.createElement('div')
    document.body.appendChild(host)
    root = createRoot(host)
    writeText.mockClear()
    Object.defineProperty(navigator, 'clipboard', {
      value: { writeText },
      configurable: true,
    })
    // 没有挂 Toast 宿主时 showToast 会打一条 console.error，这里压掉噪音
    vi.spyOn(console, 'error').mockImplementation(() => {})
  })

  afterEach(() => {
    act(() => root.unmount())
    host.remove()
    vi.restoreAllMocks()
  })

  it('点 ID 徽标 → 复制的就是消息 id', async () => {
    await act(async () => {
      root.render(
        <div>
          {
            inst.getExpandView({
              useContent: listUse(),
              message: resultMessage(LIST_UI),
              expand: true,
            }) as React.ReactNode
          }
        </div>,
      )
    })
    const chip = host.querySelector<HTMLButtonElement>('.tool-msg-id')!
    act(() => chip.click())
    await act(async () => {})
    expect(writeText).toHaveBeenCalledWith('m1')
  })
})
