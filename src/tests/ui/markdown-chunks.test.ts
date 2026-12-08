// @vitest-environment node
/**
 * `markdown-chunks.splitBlocks` —— 流式增量渲染的切块地基。
 *
 * 守的是一件**要么全对、要么渲染出错**的事：切开的块必须与整篇解析等价。
 * 这里不重复「等价性校验算法」的细节，而是把真实的坏情况逐条钉住：
 * - 该切的没切 → 性能退化（不报错，最难发现，所以也要守）；
 * - 不该切的切了 → 列表 / 表格 / raw HTML 被切坏（用户直接看见）。
 */
import { describe, expect, it } from 'vitest'
import remarkGfm from 'remark-gfm'
import { splitBlocks, type SplitOptions } from '@/ui/pages/chat/components/message/markdown-chunks'

/** 与渲染层同一套 remark 插件（只影响 mdast，切块校验要用） */
const GFM: SplitOptions = { remarkPlugins: [remarkGfm] }

const texts = (md: string, options?: SplitOptions) =>
  splitBlocks(md, true, options).blocks.map((b) => b.text)

describe('splitBlocks：基本行为', () => {
  it('空串 → 没有块，也不降级', () => {
    expect(splitBlocks('')).toEqual({ blocks: [], needsFullParse: false })
  })

  it('空行分隔的段落各成一块，最后一块是「还在生长」的尾块', () => {
    const { blocks, needsFullParse } = splitBlocks('第一段\n\n第二段')
    expect(needsFullParse).toBe(false)
    expect(blocks.map((b) => b.text.trimEnd())).toEqual(['第一段', '第二段'])
    expect(blocks.map((b) => b.open)).toEqual([false, true])
  })

  it('块 offset 自洽：每个块都是原文的一个连续切片', () => {
    const md = '# 标题\n\n段落一\n\n- a\n- b\n\n```ts\nconst a = 1\n```\n\n收尾段落'
    const { blocks } = splitBlocks(md, false, GFM)
    expect(blocks.length).toBeGreaterThan(1)
    for (const b of blocks) {
      expect(md.slice(b.start, b.end)).toBe(b.text)
    }
  })

  it('内容以换行结束时没有「开放尾块」（这一帧不是半句）', () => {
    const { blocks } = splitBlocks('第一段\n\n第二段\n')
    expect(blocks.every((b) => !b.open)).toBe(true)
  })
})

describe('splitBlocks：不该切的地方一个都不许切', () => {
  it('紧邻的列表项不是块边界', () => {
    expect(texts('- a\n- b\n- c')).toEqual(['- a\n- b\n- c'])
  })

  it('松散列表（空行分隔的列表项）仍是一个列表，不能切成两个 <ul>', () => {
    // 行级规则判 `verify`，由等价性校验拦住
    expect(texts('- a\n\n- b')).toEqual(['- a\n\n- b'])
  })

  it('同一引用块里的多段（`>` 空行）不能切成两个 <blockquote>', () => {
    expect(texts('> 第一段\n>\n> 第二段')).toEqual(['> 第一段\n>\n> 第二段'])
  })

  it('空行分隔的两个引用块（CommonMark 下本就是两个）可以切', () => {
    expect(texts('> 第一段\n\n> 第二段')).toEqual(['> 第一段\n\n', '> 第二段'])
  })

  it('未闭合的 <details> 会吞并后续段落：区域内不切', () => {
    const md = '<details>\n<summary>展开</summary>\n\n正文段落\n\n结尾段落'
    // 整篇解析时 rehype-raw 会把后面全部塞进 details，切开就会漏出来
    expect(texts(md)).toEqual([md])
  })

  it('<details> 闭合之后可以正常切', () => {
    const md = '<details>\n<summary>展开</summary>\n\n正文\n\n</details>\n\n后面的段落'
    const blocks = texts(md, GFM)
    expect(blocks.length).toBe(2)
    expect(blocks[1].trim()).toBe('后面的段落')
  })

  it('围栏代码块内部不切（含空行）', () => {
    const md = '```ts\nconst a = 1\n\nconst b = 2\n```'
    expect(texts(md)).toEqual([md])
  })

  it('GFM 表格内部不切', () => {
    const md = '| 列 | 值 |\n| --- | --- |\n| a | 1 |'
    expect(texts(md, GFM)).toEqual([md])
  })

  it('表格之后接段落（有空行）可以切，表格本身完整', () => {
    const blocks = texts('| 列 | 值 |\n| --- | --- |\n| a | 1 |\n\n结论段落', GFM)
    expect(blocks.length).toBe(2)
    expect(blocks[1].trim()).toBe('结论段落')
  })
})

describe('splitBlocks：必须整篇解析的结构', () => {
  it('链接引用定义（可写在文末而被前文引用）→ 降级', () => {
    const r = splitBlocks('见[文档][1]\n\n正文\n\n[1]: https://example.com')
    expect(r.needsFullParse).toBe(true)
    expect(r.blocks).toEqual([])
    expect(r.reason).toContain('引用定义')
  })

  it('脚注定义 → 降级', () => {
    const r = splitBlocks('正文[^1]\n\n[^1]: 脚注内容')
    expect(r.needsFullParse).toBe(true)
  })

  it('围栏代码块里的「像引用定义」的行不算（它在代码里）', () => {
    const r = splitBlocks('```\n[1]: https://example.com\n```\n\n正文')
    expect(r.needsFullParse).toBe(false)
  })
})

describe('splitBlocks：块 key 的稳定性（缓存能命中的前提）', () => {
  it('追加内容不会改变已有块的 key', () => {
    const base = '# 标题\n\n第一段\n\n第二段'
    const more = `${base}\n\n第三段`
    const before = splitBlocks(base).blocks.map((b) => b.key)
    const after = splitBlocks(more).blocks.map((b) => b.key)
    // 前缀里的块（除尾块外）key 必须原样保留，否则每帧都要重建整棵元素树
    expect(after.slice(0, before.length - 1)).toEqual(before.slice(0, -1))
  })

  it('尾块 key 仍在前缀里：只有「还在长的那一块」每帧重建', () => {
    const base = '# 标题\n\n第一段'
    const more = `${base} 正在追写`
    const before = splitBlocks(base, false).blocks
    const after = splitBlocks(more, false).blocks
    expect(after[0].key).toBe(before[0].key)
    // 第二段被改写了 → 同一 key、不同文本 → 重新解析（这是对的）
    expect(after[1].key).toBe(before[1].key)
    expect(after[1].text).not.toBe(before[1].text)
  })
})

describe('splitBlocks：异步追加的稳态', () => {
  it('逐字追写一篇长文：解析量是 O(块数 + 帧数)，而不是 O(块数 × 帧数)', () => {
    const doc =
      '# 标题\n\n段落一，比较长的一段正文。\n\n- 列表项 A\n- 列表项 B\n\n```ts\nconst a = 1\n```\n\n段落二。'
    /** 模拟渲染层的元素缓存：key → 上一次缓存的文本（只缓存闭合块） */
    const cache = new Map<string, string>()
    const everSeen = new Set<string>()
    let frames = 0
    let parsed = 0
    let naive = 0

    for (let i = 1; i <= doc.length; i++) {
      const { blocks } = splitBlocks(doc.slice(0, i), true, GFM)
      frames++
      naive += blocks.length
      const alive = new Set<string>()
      for (const b of blocks) {
        alive.add(b.key)
        everSeen.add(b.key)
        const hit = cache.get(b.key)
        if (!b.open && hit === b.text) continue // 命中：不送进 react-markdown
        parsed++
        if (!b.open) cache.set(b.key, b.text)
      }
      for (const k of [...cache.keys()]) if (!alive.has(k)) cache.delete(k)
    }

    // 无增量时每帧都要解析当时全部块（naive）；有缓存时只付「每个块第一次 + 每帧的尾块」
    expect(naive).toBeGreaterThan(parsed * 3)
    expect(parsed).toBeLessThanOrEqual(everSeen.size + frames)
  })
})
