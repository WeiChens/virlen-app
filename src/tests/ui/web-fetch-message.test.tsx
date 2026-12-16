/**
 * WebFetchMessage —— web_fetch（网页抓取）卡片的展开态与折叠态。
 *
 * 三条口径：
 *   ① 折叠态一行：`METHOD url` + 状态码（≥400 用危险色）；
 *   ② 展开态头部卡：方法徽标 / 可点地址（外部浏览器打开，先确认）/ 复制正文按钮 +
 *      徽标行（状态码 / Content-Type / 字符数 / 截断）；正文按 `uiData.format` 分流：
 *      `markdown` → MarkdownRenderer（与聊天同一套），其余 → 等宽 `<pre>` 原文；
 *   ③ 旧消息（`uiData` 无 body / format）回落 `content` 原文；失败走 FailureBody。
 */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { renderToStaticMarkup } from 'react-dom/server'
import type { Message, ToolUseContent } from '@/types'

const { openUrlMock, proptMock } = vi.hoisted(() => ({
  openUrlMock: vi.fn(() => Promise.resolve()),
  proptMock: vi.fn(() => Promise.resolve(true)),
}))

vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: openUrlMock }))
vi.mock('@/ui/components/shared/MessageBox', () => ({
  MessageBox: { propt: proptMock },
}))

import WebFetchMessage from '@/ui/pages/chat/components/tool-call/WebFetchMessage'

;(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true

const inst = new WebFetchMessage()

function toolUse(input: Record<string, any> = {}) {
  return {
    type: 'tool_use',
    id: 'tc1',
    name: 'web_fetch',
    input: { url: 'https://docs.rs/tokio', ...input },
  } as ToolUseContent
}

function resultMessage(
  uiData?: Record<string, any>,
  over: Record<string, any> = {},
) {
  return {
    id: 'r1',
    role: 'tool',
    content: 'RAW_MODEL_TEXT',
    toolCallId: 'tc1',
    uiData,
    timestamp: 0,
    ...over,
  } as Message
}

function expand(uiData?: Record<string, any>, over: Record<string, any> = {}) {
  const host = document.createElement('div')
  document.body.appendChild(host)
  const root = createRoot(host)
  act(() => {
    root.render(
      inst.getExpandView({
        useContent: toolUse(),
        message: resultMessage(uiData, over),
        expand: true,
      }) as any,
    )
  })
  return {
    host,
    done: () => {
      act(() => root.unmount())
      host.remove()
    },
  }
}

describe('WebFetchMessage', () => {
  beforeEach(() => {
    openUrlMock.mockClear()
    proptMock.mockClear()
  })

  it('工具名 / 标签 / 短文本带状态码', () => {
    expect(inst.getToolName()).toBe('web_fetch')
    const html = renderToStaticMarkup(
      inst.getShortText({
        useContent: toolUse({ method: 'POST' }),
        message: resultMessage({ status: 200 }),
      }) as any,
    )
    expect(html).toContain('POST https://docs.rs/tokio')
    expect(html).toContain('200')
  })

  it('状态码 ≥400 用危险色', () => {
    const html = renderToStaticMarkup(
      inst.getShortText({
        useContent: toolUse(),
        message: resultMessage({ status: 404 }),
      }) as any,
    )
    expect(html).toContain('tool-short-danger')
  })

  it('折叠态不渲染（diyWrapper=true，未展开必须返回 null）', () => {
    const view = inst.getExpandView({
      useContent: toolUse(),
      message: resultMessage({ status: 200 }),
      expand: false,
    })
    expect(view).toBeNull()
  })

  it('Markdown 正文用 MarkdownRenderer 渲染（标题变 h1，不是原文 <pre>）', () => {
    const view = expand({
      url: 'https://docs.rs/tokio',
      method: 'GET',
      status: 200,
      contentType: 'text/html; charset=utf-8',
      format: 'markdown',
      totalChars: 12,
      truncated: false,
      body: '# Title\n\nHello **world**',
    })
    expect(view.host.querySelector('.web-fetch-url')?.textContent).toBe(
      'https://docs.rs/tokio',
    )
    expect(view.host.querySelector('.web-fetch-status')?.textContent).toBe('200')
    expect(view.host.querySelector('.web-fetch-badges')?.textContent).toContain(
      'text/html',
    )
    expect(view.host.querySelector('.web-fetch-md h1')?.textContent).toBe('Title')
    expect(view.host.querySelector('.web-fetch-text')).toBeNull()
    view.done()
  })

  it('纯文本正文走等宽 <pre>（JSON 原样展示）', () => {
    const view = expand({
      url: 'https://api.example.com/x',
      status: 200,
      contentType: 'application/json',
      format: 'text',
      body: '{"ok":true}',
    })
    expect(view.host.querySelector('.web-fetch-text')?.textContent).toBe(
      '{"ok":true}',
    )
    expect(view.host.querySelector('.web-fetch-md')).toBeNull()
    view.done()
  })

  it('旧消息（无 body/format）回落 content 原文', () => {
    const view = expand(undefined, { content: 'legacy raw body' })
    expect(view.host.querySelector('.web-fetch-text')?.textContent).toBe(
      'legacy raw body',
    )
    view.done()
  })

  it('点地址 → 确认后外部浏览器打开；取消不打开', async () => {
    const view = expand({ url: 'https://docs.rs/tokio', status: 200, body: 'x' })
    const urlEl = view.host.querySelector('.web-fetch-url') as HTMLElement
    await act(async () => {
      urlEl.dispatchEvent(new MouseEvent('click', { bubbles: true }))
    })
    expect(proptMock).toHaveBeenCalledTimes(1)
    expect(openUrlMock).toHaveBeenCalledWith('https://docs.rs/tokio')

    proptMock.mockResolvedValueOnce(false)
    openUrlMock.mockClear()
    await act(async () => {
      urlEl.dispatchEvent(new MouseEvent('click', { bubbles: true }))
    })
    expect(openUrlMock).not.toHaveBeenCalled()
    view.done()
  })

  it('失败走 FailureBody（errorKind 本地化）', () => {
    const html = renderToStaticMarkup(
      inst.getExpandView({
        useContent: toolUse(),
        message: resultMessage(
          { errorKind: 'timeout' },
          { isError: true, content: 'web_fetch timed out after 10s' },
        ),
        expand: true,
      }) as any,
    )
    expect(html).toContain('执行超时')
    expect(html).toContain('web_fetch timed out after 10s')
  })

  it('结果未回来时给占位，不崩', () => {
    const html = renderToStaticMarkup(
      inst.getExpandView({
        useContent: toolUse(),
        message: undefined,
        expand: true,
      }) as any,
    )
    expect(html).toContain('请求中')
  })

  it('空响应体提示', () => {
    const view = expand({ url: 'https://a.com', status: 204, body: '' }, {
      content: '',
    })
    expect(view.host.querySelector('.web-fetch-empty')?.textContent).toBe(
      '响应体为空',
    )
    view.done()
  })
})
