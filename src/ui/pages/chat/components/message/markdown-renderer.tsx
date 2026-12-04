// @ts-nocheck
/**
 * Markdown 渲染（react-markdown + remark-gfm，代码高亮交给 `CodeBlock`）。
 *
 * ⚡ 流式性能两级：① rAF 节流把高频 chunk 合并到每帧一次；② 前缀冻结 —— 把「已定稿的块」与「正在增长的
 * 尾部」拆成两棵子树（见 `splitStablePrefix`），前缀被 memo 冻住，内容不变时整棵跳过 reconcile，每帧只重建
 * 尾部。此前每帧 reconcile 整篇文档是主要 CPU 来源；消息结束时整篇一次性渲染，保证最终结果不变。
 *
 * 🖼 图片走 `LocalImage`：AI 常返回「工作目录相对路径」甚至 `C:\…` 这样的本地绝对路径，
 * 直接塞进 `<img src>` 是一片空白（webview 加载不了 `file:`，相对路径相对的是页面而不是工作目录）。
 */
import { memo, useState, useRef, useEffect, useMemo } from 'react'
import ReactMarkdown from 'react-markdown'
import remarkGfm from 'remark-gfm'
import rehypeRaw from 'rehype-raw'
import rehypeSanitize, { defaultSchema } from 'rehype-sanitize'
import CodeBlock from './code-block'
import LocalImage from '@/ui/components/shared/LocalImage'
import { createPrefixSplitter } from './streamMarkdown'
import { attachDetailsFold } from './details-fold'
import { allowImageSrc } from './markdown-url'
import { handleMarkdownLinkClick } from './markdown-link'
import './markdown-renderer.scss'

/** 稳定的 remark 插件数组（避免每次渲染新建数组） */
const REMARK_PLUGINS = [remarkGfm]

/**
 * HTML 白名单 schema：默认 schema + 本项目已放行的资源协议。
 * - `img[src]`：与 `allowImageSrc` 同口径（本地相对路径 / file: / data: 都要能过），
 *   否则 markdown 里的 `<img>` 会被 sanitize 清空 src；
 * - `a[href]` 交 `handleMarkdownLinkClick` 接管，协议由它判，sanitize 只拦 `javascript:`。
 * sanitize 放在 raw 之后，脚本 / 事件属性 / style 标签等默认就在白名单外。
 */
const SANITIZE_SCHEMA = {
  ...defaultSchema,
  protocols: {
    ...defaultSchema.protocols,
    src: ['http', 'https', 'mailto', 'data', 'file'],
  },
  attributes: {
    ...defaultSchema.attributes,
    // 保留 img 上与 LocalImage 兼容的属性（react-markdown 会透传给 components.img）
    img: [...(defaultSchema.attributes?.img || []), 'src', 'alt', 'title', 'width', 'height'],
  },
}

/** 稳定的 rehype 插件数组 */
const REHYPE_PLUGINS = [rehypeRaw, [rehypeSanitize, SANITIZE_SCHEMA]]

/**
 * rAF 节流 content：streaming 时每帧最多更新一次（高频 content 变化被合并）；非 streaming 立即更新并取消 pending rAF。
 */
function useThrottledContent(content: string, streaming?: boolean): string {
  const [displayContent, setDisplayContent] = useState(content)
  const rafRef = useRef<number | null>(null)
  const latestRef = useRef(content)

  useEffect(() => {
    latestRef.current = content

    if (streaming) {
      // 流式模式：用 rAF 节流，只调度一次
      if (!rafRef.current) {
        rafRef.current = requestAnimationFrame(() => {
          rafRef.current = null
          setDisplayContent(latestRef.current)
        })
      }
    } else {
      // 非流式（已完成）：立即更新，取消 pending rAF
      if (rafRef.current) {
        cancelAnimationFrame(rafRef.current)
        rafRef.current = null
      }
      setDisplayContent(content)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [content, streaming])

  // 卸载时清理
  useEffect(() => {
    return () => {
      if (rafRef.current) {
        cancelAnimationFrame(rafRef.current)
        rafRef.current = null
      }
    }
  }, [])

  return displayContent
}

interface Props {
  content: string
  isUser?: boolean
  streaming?: boolean
  /**
   * 本地文件链接的宿主回调（`[下一个](next.md)` 这类相对/本地路径）。
   * 只有**文件预览**传（把链接解析到当前文件目录并开新标签）；聊天不传，保持原行为。
   */
  onLocalLink?: (href: string) => void
}

/** 绝对的 http(s) / 锚点 / mailto 等都不是「本地文件链接」；其余（`next.md`、`./a/b.md`、绝对路径）算 */
const NON_FILE_HREF = /^(https?:|#|mailto:|data:|javascript:)/i

function isLocalFileHref(href?: string | null): boolean {
  const text = (href ?? '').trim()
  return text !== '' && !NON_FILE_HREF.test(text)
}

function LinkRenderer({ href, onLocalLink, children, ...props }: any) {
  return (
    <button
      {...props}
      href={href}
      target="_blank"
      rel="noopener noreferrer"
      className="md-link"
      /*
       * http(s) 链接开在**右侧栏的网页标签**里（回复里点文档 / 仓库，看完顺手接着聊，也不用
       * 把窗口切成两个）；`#锚点` / 相对路径 / `mailto:` 与带修饰键的点击都不接管，保持原行为。
       * 没人接管（不在聊天页 / 用例里）时 `handleMarkdownLinkClick` 返回 false → 不 preventDefault。
       */
      onClick={(e: any) => {
        if (handleMarkdownLinkClick(e, href)) {
          e.preventDefault()
          return
        }
        /**
         * 本地文件链接（`[下一个](next.md)`）：只有**文件预览**场景传了 `onLocalLink` 才接管
         * （宿主把相对链接解析到当前文件目录并开新标签）。聊天回复不传 → 保持原行为；
         * 修饰键 / 非左键也不接管（与 handleMarkdownLinkClick 同一套口径）。
         */
        if (
          onLocalLink &&
          isLocalFileHref(href) &&
          e.button === 0 &&
          !e.ctrlKey && !e.metaKey && !e.shiftKey && !e.altKey
        ) {
          e.preventDefault()
          onLocalLink(href)
        }
      }}>
      {children}
    </button>
  )
}

/**
 * 纯渲染体：props 只有两个基本类型，内容不变时 memo 命中、React 整棵跳过（这正是「前缀冻结」能省掉
 * reconcile 的原因）。components 用 useMemo 按 streaming 缓存，保证引用稳定。
 */
const MarkdownBody = memo(function MarkdownBody({
  content,
  streaming,
  onLocalLink,
}: {
  content: string
  streaming?: boolean
  onLocalLink?: (href: string) => void
}) {
  const components = useMemo(
    () => ({
      code: (props: any) => <CodeBlock inlineCode {...props} streaming={streaming} />,
      img: ({ node, ...props }: any) => <LocalImage {...props} />,
      a: (props: any) => <LinkRenderer {...props} onLocalLink={onLocalLink} />,
      table: ({ children, ...props }: any) => (
        <div className="table-wrapper">
          <table {...props}>{children}</table>
        </div>
      ),
      ul: ({ children, ...props }: any) => (
        <ul className="md-ul" {...props}>
          {children}
        </ul>
      ),
      ol: ({ children, ...props }: any) => (
        <ol className="md-ol" {...props}>
          {children}
        </ol>
      ),
      li: ({ children, ...props }: any) => (
        <li className="md-li" {...props}>
          {children}
        </li>
      ),
      blockquote: ({ children, ...props }: any) => (
        <blockquote className="md-blockquote" {...props}>
          {children}
        </blockquote>
      ),
      h1: ({ children, ...props }: any) => (
        <h1 className="md-h1" {...props}>
          {children}
        </h1>
      ),
      h2: ({ children, ...props }: any) => (
        <h2 className="md-h2" {...props}>
          {children}
        </h2>
      ),
      h3: ({ children, ...props }: any) => (
        <h3 className="md-h3" {...props}>
          {children}
        </h3>
      ),
      h4: ({ children, ...props }: any) => (
        <h4 className="md-h4" {...props}>
          {children}
        </h4>
      ),
      hr: (props: any) => <hr className="md-hr" {...props} />,
      p: ({ children, ...props }: any) => (
        <p className="md-p" {...props}>
          {children}
        </p>
      ),
    }),
    [streaming, onLocalLink],
  )

  return (
    <ReactMarkdown
      remarkPlugins={REMARK_PLUGINS}
      rehypePlugins={REHYPE_PLUGINS}
      components={components}
      urlTransform={allowImageSrc}>
      {content}
    </ReactMarkdown>
  )
})

/** Markdown 渲染入口（用户消息不走 Markdown，直接原样输出）。 */
export default memo(function MarkdownRenderer({
  content,
  isUser,
  streaming,
  onLocalLink,
}: Props) {
  // rAF 节流：避免流式高频更新导致 ReactMarkdown 重复解析
  const displayContent = useThrottledContent(content, streaming)
  // 增量切分器：随组件存活，每帧只扫新增字节（见 `streamMarkdown.ts`）
  const splitter = useMemo(createPrefixSplitter, [])
  const rootRef = useRef<HTMLDivElement>(null)

  // 折叠块（<details>）开合过渡：事件委托挂一次，后续流式 / 虚拟列表重建的节点自动生效
  useEffect(() => {
    const el = rootRef.current
    return el ? attachDetailsFold(el) : undefined
  }, [])

  if (isUser) {
    return <>{displayContent}</>
  }

  // 流式隔离：已定稿前缀冻结，每帧只重建尾部
  if (streaming) {
    const [prefix, tail] = splitter.split(displayContent)
    if (prefix) {
      return (
        <div className="markdown-renderer" ref={rootRef}>
          <MarkdownBody content={prefix} streaming={streaming} onLocalLink={onLocalLink} />
          <MarkdownBody content={tail} streaming={streaming} onLocalLink={onLocalLink} />
        </div>
      )
    }
  }

  return (
    <div className="markdown-renderer" ref={rootRef}>
      <MarkdownBody content={displayContent} streaming={streaming} onLocalLink={onLocalLink} />
    </div>
  )
})
