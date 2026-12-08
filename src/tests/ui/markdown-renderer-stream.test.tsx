/**
 * `MarkdownRenderer` 的**流式分支**端到端接线：rAF 节流 → 按块增量 → `CodeBlock`。
 *
 * 为什么单独守接线：`markdown-incremental.test.tsx` 用默认 `components` 验增量核心，
 * `markdown-html` / `code-block-hooks` 验非流式整篇；**两者串起来**（流式 + 项目自己的
 * `components`，其中 `code` 会拉起 `CodeBlock` / Monaco）没有任何用例覆盖 ——
 * 而这段正是「用户真正看到的那条路」。
 *
 * Monaco 在 jsdom 里起不来（缺 `CSS.escape`），与 `code-block-hooks.test.tsx` 同一套 mock。
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import MarkdownRenderer from '@/ui/pages/chat/components/message/markdown-renderer'

vi.mock('@/ui/components/code-preview/CodePreview', () => ({
  default: ({ code }: any) => <pre className="mock-code-preview">{code}</pre>,
}))

;(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true

/** 等一帧 rAF 节流（happy-dom 的 rAF 走宏任务） */
const flushFrame = () => new Promise((resolve) => setTimeout(resolve, 24))

describe('MarkdownRenderer（streaming）', () => {
  let container: HTMLDivElement
  let root: ReturnType<typeof createRoot>
  let errors: string[]
  let origConsoleError: typeof console.error

  beforeEach(() => {
    errors = []
    origConsoleError = console.error
    console.error = (...args: any[]) => {
      errors.push(args.map((a) => (a && a.message) || String(a)).join(' '))
    }
    container = document.createElement('div')
    document.body.appendChild(container)
    root = createRoot(container)
  })

  afterEach(() => {
    console.error = origConsoleError
    act(() => root.unmount())
    container.remove()
  })

  it('逐帧追加：段落 / 表格 / 代码块都渲染出来，且不报错', async () => {
    const frames = [
      '第一段正文。\n\n',
      '第一段正文。\n\n第二段正文，**加粗**。\n\n',
      '第一段正文。\n\n第二段正文，**加粗**。\n\n| 列 | 值 |\n| --- | --- |\n| a | 1 |\n\n',
      '第一段正文。\n\n第二段正文，**加粗**。\n\n| 列 | 值 |\n| --- | --- |\n| a | 1 |\n\n```ts\nconst a = 1\n```',
    ]
    for (const content of frames) {
      await act(async () => {
        root.render(<MarkdownRenderer content={content} streaming docId="m-1" />)
        await flushFrame()
      })
    }

    expect(container.querySelectorAll('.md-p').length).toBe(2)
    expect(container.querySelector('table')).toBeTruthy()
    // 流式期间代码块走 `<pre>` 兜底（不挂 Monaco），避免闪烁与长任务
    expect(container.querySelector('.code-streaming-fallback')).toBeTruthy()
    expect(errors).toEqual([])
  })

  it('切到 streaming=false（定稿）：内容不变、DOM 不跑偏', async () => {
    const content = '第一段。\n\n| 列 | 值 |\n| --- | --- |\n| a | 1 |'
    await act(async () => {
      root.render(<MarkdownRenderer content={content} streaming docId="m-2" />)
      await flushFrame()
    })
    const paragraphsStreaming = container.querySelectorAll('.md-p').length
    const tableStreaming = !!container.querySelector('table')

    await act(async () => {
      root.render(<MarkdownRenderer content={content} streaming={false} docId="m-2" />)
    })

    expect(container.querySelectorAll('.md-p').length).toBe(paragraphsStreaming)
    expect(!!container.querySelector('table')).toBe(tableStreaming)
    expect(errors).toEqual([])
  })
})
