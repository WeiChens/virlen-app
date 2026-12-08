/**
 * `IncrementalMarkdown` —— 流式增量渲染的组件层。
 *
 * 守两件相反的事：
 * 1. **该省的**：追加内容时已定稿的块必须复用上一次的元素（`parsedBlocks` 只剩尾块）；
 * 2. **该对的**：分块渲染的 DOM 必须与「整篇一次渲染」逐节点一致（否则 `.markdown-renderer`
 *    下的 `>` / `+` / `:first-child` 选择器与用户看到的排版都会变）。
 *
 * 这里用**默认** `components`（不传 `CodeBlock`），因此不依赖 Monaco，纯 jsdom/happy-dom 可跑。
 */
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import Markdown from 'react-markdown'
import remarkGfm from 'remark-gfm'
import {
  IncrementalMarkdown,
  type IncStats,
} from '@/ui/pages/chat/components/message/incremental-markdown'

/** 与渲染层同一套 remark 插件（引用稳定，模块级） */
const REMARK = [remarkGfm]

// 不设它的话，`act()` 会在 React 19 下抛「current testing environment is not configured to support act」
;(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true

/**
 * 元素结构指纹：标签序列 + 非空白文本。
 *
 * 纯空白文本节点被跳过 —— `rehype-raw` 在整篇渲染时会在块之间塞 `\n` 文本节点，分块渲染
 * 天然没有；它们不生成盒子（普通块级布局），不属于差异。
 */
function outline(node: Node): string[] {
  const out: string[] = []
  for (const child of Array.from(node.childNodes)) {
    if (child.nodeType === Node.TEXT_NODE) {
      const text = (child as Text).data
      if (text.trim() !== '') out.push(`#text:${text}`)
      continue
    }
    if (child.nodeType !== Node.ELEMENT_NODE) continue
    const el = child as Element
    out.push(`<${el.tagName.toLowerCase()}>`)
    out.push(...outline(el))
    out.push(`</${el.tagName.toLowerCase()}>`)
  }
  return out
}

describe('IncrementalMarkdown', () => {
  let container: HTMLDivElement
  let root: ReturnType<typeof createRoot>
  let stats: IncStats | null

  beforeEach(() => {
    container = document.createElement('div')
    document.body.appendChild(container)
    root = createRoot(container)
    stats = null
  })

  afterEach(() => {
    act(() => root.unmount())
    container.remove()
  })

  /** 渲染一帧（流式）。容器由用例自己提供 —— 与 `markdown-renderer.tsx` 一样，
   *  IncrementalMarkdown 自己不包 wrapper。 */
  const render = (content: string, docId = 'doc-1') =>
    act(() =>
      root.render(
        <div className="md-root">
          <IncrementalMarkdown
            docId={docId}
            streaming
            content={content}
            remarkPlugins={REMARK}
            onStats={(s) => {
              stats = s
            }}
          />
        </div>,
      ),
    )

  /** 整篇一次渲染（对照组） */
  const renderWhole = (content: string) => {
    const host = document.createElement('div')
    document.body.appendChild(host)
    const r = createRoot(host)
    act(() =>
      r.render(
        <div className="md-root">
          <Markdown remarkPlugins={REMARK}>{content}</Markdown>
        </div>,
      ),
    )
    return { host, unmount: () => act(() => r.unmount()) }
  }

  it('追加内容时只重新解析尾块，已定稿的块复用元素', () => {
    // ⚠️ 分隔用的空行算在**前一块**里，所以第一帧必须把空行带上。
    // 少写这个 `\n` 的话，尾块会从「段落二\n」变成「段落二\n\n」（空行归属变了），
    // 那是真实行为（缓存靠 text 比较兜住，不会错，只是多陪一次解析），不是回归。
    render('# 标题\n\n段落一\n\n段落二\n\n')
    // 尾行是空行 → 三块都已闭合，首次全部要解析
    expect(stats?.parsedBlocks).toBe(3)
    expect(stats?.reusedBlocks).toBe(0)

    render('# 标题\n\n段落一\n\n段落二\n\n正在追写的段落')
    // 前三块命中缓存，只有新的尾块进 react-markdown
    expect(stats?.parsedBlocks).toBe(1)
    expect(stats?.reusedBlocks).toBe(3)

    // 再长一点：仍然只有尾块
    render('# 标题\n\n段落一\n\n段落二\n\n正在追写的段落又长了一点')
    expect(stats?.parsedBlocks).toBe(1)
    expect(stats?.reusedBlocks).toBe(3)

    // 累计解析字符数 ≈ 块数 × 各自长度，没有逐帧累加整篇
    expect(stats!.parsedChars).toBeLessThan(120)
  })

  it('换 docId 时缓存整表作废（换消息不会串味）', () => {
    const doc = '# 标题\n\n段落一\n\n段落二\n\n'
    render(doc, 'a')
    expect(stats?.parsedBlocks).toBe(3)

    render(doc, 'b')
    // 内容一样但文档换了：必须重新解析，不能把旧文档的元素搬过来
    expect(stats?.parsedBlocks).toBe(3)
    expect(stats?.reusedBlocks).toBe(0)
  })

  it('分块渲染的 DOM 与整篇一次渲染逐节点一致', () => {
    const doc = [
      '# 标题',
      '第一段正文，**加粗**与 `行内代码`。',
      '- 列表项 A\n- 列表项 B',
      '> 一段引用',
      '| 列 | 值 |\n| --- | --- |\n| a | 1 |',
      '```ts\nconst a = 1\n```',
      '收尾段落。',
    ].join('\n\n')

    render(doc, 'eq')
    const incremental = outline(container.querySelector('.md-root')!)

    const { host, unmount } = renderWhole(doc)
    const whole = outline(host.querySelector('.md-root')!)
    unmount()

    expect(incremental).toEqual(whole)
    expect(incremental.length).toBeGreaterThan(10)
  })

  it('引用定义（跨块生效）降级为整篇渲染：链接仍然成立', () => {
    render('见[文档][1]\n\n[1]: https://example.com', 'ref-def')
    const a = container.querySelector('a')
    expect(a?.getAttribute('href')).toBe('https://example.com')
    expect(a?.textContent).toBe('文档')
  })

  it('不包 wrapper：块直接挂在调用方的容器上（醒泡高度测量不被改）', () => {
    render('段落一\n\n段落二\n')
    expect(container.querySelectorAll('.md-root > p').length).toBe(2)
  })
})
