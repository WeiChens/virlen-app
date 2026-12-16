/**
 * search_files_by_name / search_text_in_files 展开卡片（结构化 uiData 渲染）。
 *
 * 守四条：
 *   ① 有 `uiData.items` 时，展开渲染的是命中清单（路径 / 行号 / 命中行），**不再贴模型侧英文**；
 *   ② `search_text_in_files` 的 `truncated` 必须出提示（模型侧文本说过，界面也要说）；
 *   ③ 旧消息没有 `uiData.items` 时回落 `content` 原文；
 *   ④ 点命中行 → `tool-file-open-service`（右侧面板打开）；折叠时不渲染。
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { renderToStaticMarkup } from 'react-dom/server'
import SearchFileByNameMessage from '@/ui/pages/chat/components/tool-call/SearchFileByNameMessage'
import SearchTextInFileMessage from '@/ui/pages/chat/components/tool-call/SearchTextInFileMessage'
import { setToolFileOpenHandler } from '@/services/tool-file-open-service'
import { t } from '@/ui/i18n'
import type { Message, ToolUseContent } from '@/types'

/** 编辑器服务（真实实现会拉 plugin-shell 起进程）—— 只断言「调没调 / 传了什么」 */
vi.mock('@/services/editor-service', () => ({
  editorService: {
    openFile: vi.fn(() => Promise.resolve({ ok: true })),
  },
}))
vi.mock('@/ui/components/shared/Toast', () => ({ showToast: vi.fn() }))

import { editorService } from '@/services/editor-service'
import { showToast } from '@/ui/components/shared/Toast'
import { copySearchText } from '@/ui/pages/chat/components/tool-call/search-results'

;(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT =
  true

const WORKSPACE = 'E:/repo'

const filesInst = new SearchFileByNameMessage()
const textInst = new SearchTextInFileMessage()

function filesUse(query = 'button'): ToolUseContent {
  return {
    type: 'tool_use',
    id: 'tc1',
    name: 'search_files_by_name',
    input: { query, path: WORKSPACE },
  } as ToolUseContent
}

function textUse(query = 'sendMessage'): ToolUseContent {
  return {
    type: 'tool_use',
    id: 'tc2',
    name: 'search_text_in_files',
    input: { query, path: WORKSPACE },
  } as ToolUseContent
}

function resultMessage(uiData?: Record<string, any>, over: Record<string, any> = {}): Message {
  return {
    id: 'r1',
    role: 'tool',
    content: 'RAW_MODEL_TEXT',
    uiData,
    timestamp: 0,
    ...over,
  } as Message
}

const FILES_UI = {
  query: 'button',
  rootPath: WORKSPACE,
  length: 2,
  items: [`${WORKSPACE}/src/Button.tsx`, `${WORKSPACE}/src/button.css`],
}

const TEXT_UI = {
  query: 'sendMessage',
  rootPath: WORKSPACE,
  length: 3,
  truncated: true,
  shown: 2,
  items: [
    { path: `${WORKSPACE}/src/chat.ts`, line: 42, text: 'export function sendMessage(text: string) {' },
    { path: `${WORKSPACE}/src/chat.ts`, line: 44, text: '  return sendMessageToServer(text)' },
  ],
}

const renderView = (inst: any, useContent: ToolUseContent, message?: Message, expand = true) =>
  renderToStaticMarkup(
    <>{inst.getExpandView({ useContent, message, expand }) as React.ReactNode}</>,
  )

describe('search_files_by_name —— 展开视图渲染结构化命中', () => {
  it('有 uiData.items → 列出命中路径，不出现模型侧英文原文', () => {
    const html = renderView(
      filesInst,
      filesUse(),
      resultMessage(FILES_UI, { content: '2 file(s) matching "button":' }),
    )
    expect(html).toContain('src/Button.tsx')
    expect(html).toContain('src/button.css')
    expect(html).toContain('button')
    expect(html).not.toContain('2 file(s) matching')
    expect(html).toContain('tool-search-view')
  })

  it('无 uiData.items（旧消息）→ 回落 content 原文', () => {
    const html = renderView(
      filesInst,
      filesUse(),
      resultMessage(undefined, { content: 'LEGACY_FILES_TEXT' }),
    )
    expect(html).toContain('LEGACY_FILES_TEXT')
  })

  it('空结果（items = []）→ 只说未找到，不再贴模型侧英文原文', () => {
    const html = renderView(
      filesInst,
      filesUse(),
      resultMessage(
        { query: 'button', rootPath: WORKSPACE, length: 0, items: [] },
        { content: 'No files matching "button" found in E:/repo.' },
      ),
    )
    expect(html).toContain(t('未找到匹配的文件'))
    expect(html).not.toContain('No files matching')
    expect(html).not.toContain('tool-search-fallback')
  })

  it('折叠（expand=false）→ 什么都不渲染', () => {
    const html = renderView(filesInst, filesUse(), resultMessage(FILES_UI), false)
    expect(html).toBe('')
  })
})

describe('search_text_in_files —— 展开视图渲染结构化命中', () => {
  it('有 uiData.items → 渲染路径 / 行号 / 命中行，并提示截断', () => {
    const html = renderView(
      textInst,
      textUse(),
      resultMessage(TEXT_UI, {
        content: '3 match(es) for "sendMessage":\n... (truncated, 3 total matches)',
      }),
    )
    expect(html).toContain('src/chat.ts')
    expect(html).toContain('42')
    expect(html).toContain('export function sendMessage')
    // 截断提示必须出现（模型侧说过，界面也要说）
    expect(html).toContain('tool-search-note')
    expect(html).toContain('已截断')
    expect(html).not.toContain('(truncated, 3 total matches)')
  })

  it('truncated=false → 不显示截断提示', () => {
    const ui = { ...TEXT_UI, truncated: false, length: 2, shown: 2 }
    const html = renderView(textInst, textUse(), resultMessage(ui))
    expect(html).not.toContain('tool-search-note')
  })

  it('无 uiData.items（旧消息）→ 回落 content 原文', () => {
    const html = renderView(
      textInst,
      textUse(),
      resultMessage(undefined, { content: 'LEGACY_TEXT_SEARCH' }),
    )
    expect(html).toContain('LEGACY_TEXT_SEARCH')
  })
})

describe('命中行点击 → 右侧面板打开', () => {
  let host: HTMLDivElement
  let root: ReturnType<typeof createRoot>
  const opened: string[] = []

  beforeEach(() => {
    host = document.createElement('div')
    document.body.appendChild(host)
    root = createRoot(host)
    opened.length = 0
    setToolFileOpenHandler((p) => opened.push(p))
  })

  afterEach(() => {
    act(() => root.unmount())
    host.remove()
    setToolFileOpenHandler(null)
  })

  it('点文件命中行 → 传出绝对路径', async () => {
    await act(async () => {
      root.render(
        <div>
          {filesInst.getExpandView({
            useContent: filesUse(),
            message: resultMessage(FILES_UI),
            expand: true,
          }) as React.ReactNode}
        </div>,
      )
    })
    const hit = host.querySelector<HTMLButtonElement>('.tool-search-hit.is-file')!
    act(() => hit.click())
    expect(opened).toEqual([`${WORKSPACE}/src/Button.tsx`])
  })

  it('点文本命中行 → 传出该命中的文件路径', async () => {
    await act(async () => {
      root.render(
        <div>
          {textInst.getExpandView({
            useContent: textUse(),
            message: resultMessage(TEXT_UI),
            expand: true,
          }) as React.ReactNode}
        </div>,
      )
    })
    const hit = host.querySelector<HTMLButtonElement>('.tool-search-hit.is-text')!
    act(() => hit.click())
    expect(opened).toEqual([`${WORKSPACE}/src/chat.ts`])
  })
})

describe('没有面板宿主 → 退到编辑器', () => {
  let host: HTMLDivElement
  let root: ReturnType<typeof createRoot>

  beforeEach(() => {
    host = document.createElement('div')
    document.body.appendChild(host)
    root = createRoot(host)
    setToolFileOpenHandler(null)
    vi.mocked(editorService.openFile).mockClear()
    vi.mocked(editorService.openFile).mockResolvedValue({ ok: true })
    vi.mocked(showToast).mockClear()
  })

  afterEach(() => {
    act(() => root.unmount())
    host.remove()
  })

  async function openTextHit() {
    await act(async () => {
      root.render(
        <div>
          {textInst.getExpandView({
            useContent: textUse(),
            message: resultMessage(TEXT_UI),
            expand: true,
          }) as React.ReactNode}
        </div>,
      )
    })
    const hit = host.querySelector<HTMLButtonElement>('.tool-search-hit.is-text')!
    await act(async () => {
      hit.click()
    })
  }

  it('文本命中 → 带行号调 editorService.openFile', async () => {
    await openTextHit()
    expect(editorService.openFile).toHaveBeenCalledWith({
      filePath: `${WORKSPACE}/src/chat.ts`,
      line: 42,
    })
    expect(showToast).not.toHaveBeenCalled()
  })

  it('编辑器没配置（ok=false）→ 提示打开失败', async () => {
    vi.mocked(editorService.openFile).mockResolvedValue({
      ok: false,
      message: 'editor not configured',
    })
    await openTextHit()
    expect(showToast).toHaveBeenCalledWith(t('打开失败'))
  })
})

describe('copySearchText —— 剪贴板兜底', () => {
  let exec: typeof document.execCommand
  let originalClipboard: PropertyDescriptor | undefined

  beforeEach(() => {
    vi.mocked(showToast).mockClear()
    // 没有异步剪贴板 → 走 execCommand 兜底
    originalClipboard = Object.getOwnPropertyDescriptor(navigator, 'clipboard')
    Object.defineProperty(navigator, 'clipboard', {
      value: undefined,
      configurable: true,
    })
    exec = document.execCommand
  })

  afterEach(() => {
    if (originalClipboard) {
      Object.defineProperty(navigator, 'clipboard', originalClipboard)
    }
    document.execCommand = exec
    document.querySelectorAll('textarea').forEach((el) => el.remove())
  })

  it('execCommand 抛异常 → 提示复制失败，且不把临时 textarea 漏在 DOM 里', () => {
    document.execCommand = () => {
      throw new Error('copy failed')
    }
    copySearchText('needle')
    expect(showToast).toHaveBeenCalledWith(t('复制失败'))
    expect(document.querySelector('textarea')).toBeNull()
  })

  it('execCommand 返回 true → 提示已复制，无残留节点', () => {
    document.execCommand = () => true
    copySearchText('needle')
    expect(showToast).toHaveBeenCalledWith(t('已复制到剪贴板'))
    expect(document.querySelector('textarea')).toBeNull()
  })
})
