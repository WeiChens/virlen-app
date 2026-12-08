/**
 * IncrementalMarkdown —— 流式正文的「按块缓存」渲染壳（切块逻辑在 `markdown-chunks.ts`）。
 *
 * 为什么需要它（性能体检 §11.121）：流式回复每帧都换 content，而 `react-markdown` 收到新
 * children 就把**整篇**重新 `parse → run → toJsxRuntime`。旧的「前缀冻结」把文档切成
 * 「[已定稿前缀][正在增长的尾部]」两段，但前缀是一个**整体字符串**：分界点往前挪一格，
 * 前缀就变成新字符串 → memo 失效 → 整个前缀重新解析一次。所以它只是把「每帧 O(全文)」
 * 降成了「每次分界点移动 O(全文)」，长回复依旧卡（列表 / 引用 / 表格一出现更是干脆不切）。
 *
 * 本组件的做法是**按块缓存元素对象**：
 * - 已闭合的块（`Block.open === false`）只要文本不变，就复用上次创建的 React 元素引用 ——
 *   React 收到同一个引用 → 整棵子树跳过 reconcile，DOM 原地不动；
 * - 只有「尾块」（还在追写的最后一块）每帧重新解析，这是语义上唯一正确的选择；
 * - 每个块的元素自带 `key`、直接作为容器的子节点，**不额外包一层 div** ——
 *   最终 DOM 结构与「整篇一次渲染」完全一致（不会破坏 `.markdown-renderer > p`、
 *   `p + p`、`:first-child` 这类选择器）。
 *
 * ⚠️ 三条接入约束（踩了都会静默退化或串味）：
 * 1. `components` / `remarkPlugins` / `rehypePlugins` / `markdownProps` **必须引用稳定**：
 *    它们是元素缓存的失效条件，每次渲染新建对象 = 缓存永远命中不了（正确但白干）。
 * 2. `docId` 变化（换了一条消息）会整表丢弃：消息 id 变了还复用旧块的元素，就是串味。
 * 3. 容器**不能**设 `display: flex/grid`：整篇渲染时块之间有 `rehype-raw` 产生的空白文本
 *    节点，分块渲染没有；普通块级布局里这些空白不生成盒子、无影响，flex/grid 下才有意义。
 */
import { memo, useEffect, useMemo, type ReactNode } from 'react'
import Markdown from 'react-markdown'
import { splitBlocks } from './markdown-chunks'

type MarkdownProps = React.ComponentProps<typeof Markdown>

export interface IncStats {
  /** 本次渲染真正送进 react-markdown 的块数 */
  parsedBlocks: number
  /** 本次渲染直接复用（完全没解析）的块数 */
  reusedBlocks: number
  /** 本缓存生命周期内累计解析的字符数 */
  parsedChars: number
  /** 本次渲染的派生耗时（毫秒） */
  splitMs: number
}

interface Props {
  content: string
  /**
   * 「同一份文档」的标识：变化即**整表作废**。聊天里传消息 id ——
   * 换消息时缓存必须丢，否则旧块元素会被搬到新消息下面。
   */
  docId?: string
  /** 是否仍在流式输出。它决定 `components` 的渲染结果（代码块流式走 `<pre>`），
   *  所以本值变化时整表重建 —— 一次性 O(n)，与「结束后整篇渲染一次」成本相同。 */
  streaming?: boolean
  components?: MarkdownProps['components']
  remarkPlugins?: MarkdownProps['remarkPlugins']
  rehypePlugins?: MarkdownProps['rehypePlugins']
  /** 其余透传给 react-markdown 的 props（`urlTransform` 等）。**必须引用稳定**。 */
  markdownProps?: Partial<Omit<MarkdownProps, 'children'>>
  /** 每次提交后的统计回调（线上观测 / 用例断言「稳态只解析尾块」） */
  onStats?: (stats: IncStats) => void
}

interface CacheEntry {
  text: string
  node: ReactNode
}

/**
 * 一次「缓存生命周期」内的可变状态。
 *
 * 它由 `useMemo` 创建：依赖变化 = 上一批元素不能再复用（换文档 / 流式结束 / 渲染配置变了）
 * → 换一个新的空表。放在 memo 里而不是 ref 里，是为了让「什么时候失效」这件事在依赖数组里
 * 一眼可见，也避免 render 阶段读写 ref。
 */
interface RenderState {
  /** 块文本 → 已渲染元素 */
  cache: Map<string, CacheEntry>
  /** 本缓存生命周期内累计解析的字符数 */
  totalParsedChars: number
  /** 最近一次渲染的统计（供提交后的 effect 读取） */
  last: IncStats
}

const EMPTY_STATS: IncStats = { parsedBlocks: 0, reusedBlocks: 0, parsedChars: 0, splitMs: 0 }

/**
 * 单块渲染器 —— 整个组件里唯一真正调用 react-markdown 的地方。
 *
 * 命中缓存时连这个元素都不会重建（直接复用上次的元素对象），所以 memo 只是兜底；
 * 真正省掉的是「创建一整棵新元素树 + diff」。
 */
const BlockView = memo(function BlockView({
  text,
  components,
  remarkPlugins,
  rehypePlugins,
  markdownProps,
}: {
  text: string
  components?: Props['components']
  remarkPlugins?: Props['remarkPlugins']
  rehypePlugins?: Props['rehypePlugins']
  markdownProps?: Props['markdownProps']
}) {
  return (
    <Markdown
      {...markdownProps}
      components={components}
      remarkPlugins={remarkPlugins}
      rehypePlugins={rehypePlugins}>
      {text}
    </Markdown>
  )
})

export const IncrementalMarkdown = memo(function IncrementalMarkdown({
  content,
  docId = 'default',
  streaming = true,
  components,
  remarkPlugins,
  rehypePlugins,
  markdownProps,
  onStats,
}: Props) {
  // react-markdown 的类型允许 null，splitBlocks 只接受数组
  const remarkForSplit = (remarkPlugins ?? undefined) as readonly unknown[] | undefined
  const rehypeForSplit = (rehypePlugins ?? undefined) as readonly unknown[] | undefined

  // 依赖里的每一项都会改变「已缓存元素是否还能用」：
  //   docId      —— 换了一份文档
  //   streaming  —— 代码块等组件的渲染结果变了
  //   components / 插件 / markdownProps —— 渲染配置变了
  // 所以它们不是「没用到」而是「一变化就整表作废」。
  const state = useMemo<RenderState>(
    () => ({ cache: new Map(), totalParsedChars: 0, last: EMPTY_STATS }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [docId, streaming, components, remarkPlugins, rehypePlugins, markdownProps],
  )

  const { blocks, needsFullParse } = useMemo(
    () =>
      splitBlocks(content, true, {
        remarkPlugins: remarkForSplit,
        rehypePlugins: rehypeForSplit,
      }),
    [content, remarkForSplit, rehypeForSplit],
  )

  const rendered = useMemo<ReactNode[]>(() => {
    const t0 = performance.now()
    const cache = state.cache

    // 病态结构（链接引用定义 / 脚注定义）：退化为整篇渲染。仍然每次全量解析，
    // 但至少不会渲染出错 —— 正确性优先。
    if (needsFullParse) {
      cache.clear()
      state.totalParsedChars += content.length
      state.last = {
        parsedBlocks: 1,
        reusedBlocks: 0,
        parsedChars: state.totalParsedChars,
        splitMs: performance.now() - t0,
      }
      return []
    }

    const out: ReactNode[] = []
    const alive = new Set<string>()
    let parsed = 0
    let reused = 0
    let parsedChars = 0

    for (const b of blocks) {
      alive.add(b.key)
      const hit = cache.get(b.key)
      if (!b.open && hit && hit.text === b.text) {
        // 命中：复用上一次创建的元素对象（引用相同 → React 整棵跳过）
        out.push(hit.node)
        reused++
        continue
      }

      const node = (
        <BlockView
          key={b.key}
          text={b.text}
          components={components}
          remarkPlugins={remarkPlugins}
          rehypePlugins={rehypePlugins}
          markdownProps={markdownProps}
        />
      )
      // 尾块（open）不进缓存：它下一帧就不是同一段文本了
      if (!b.open) cache.set(b.key, { text: b.text, node })
      out.push(node)
      parsed++
      parsedChars += b.text.length
    }

    // 清理已经不存在于文本里的块缓存，避免长会话内存泄漏
    for (const key of cache.keys()) {
      if (!alive.has(key)) cache.delete(key)
    }

    state.totalParsedChars += parsedChars
    state.last = {
      parsedBlocks: parsed,
      reusedBlocks: reused,
      parsedChars: state.totalParsedChars,
      splitMs: performance.now() - t0,
    }
    return out
  }, [
    blocks,
    needsFullParse,
    content,
    components,
    remarkPlugins,
    rehypePlugins,
    markdownProps,
    state,
  ])

  // 提交阶段结束后上报统计（此时 DOM 已更新）
  useEffect(() => {
    onStats?.(state.last)
  })

  if (needsFullParse) {
    return (
      <Markdown
        {...markdownProps}
        components={components}
        remarkPlugins={remarkPlugins}
        rehypePlugins={rehypePlugins}>
        {content}
      </Markdown>
    )
  }

  // ⚠️ **不包 wrapper**：调用方（`markdown-renderer.tsx`）外层已有 `.markdown-renderer`，
  // 这里再套一层 div 会让第一个/最后一个块的 margin 不再穿透到容器外 ——
  // 气泡高度测量（`contentOverflow`）与虚拟列表 `measureElement` 都会跟着漂。
  return <>{rendered}</>
})
