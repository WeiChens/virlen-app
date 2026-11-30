/**
 * KnowledgeBaseMessage — 知识库工具调用的消息展示组件
 *
 * 支持六个知识库工具的统一展示：
 * - search_knowledge_base：搜索知识库
 * - list_knowledge_bases：列出知识库
 * - list_knowledge_base_documents：列出文档
 * - get_knowledge_base_document：获取文档内容
 * - write_to_knowledge_base：写入知识库
 * - delete_knowledge_base_document：删除文档
 *
 * 一行显示：工具名称 + 关键参数摘要
 * 展开显示：结构化 `uiData` 按界面语言重建的内容（失败走 `errorKind`，见 `./failure-text`）
 *
 * `uiData` 里那批「文本说了界面看不见」的字段在这里落地：
 * - `search_knowledge_base`：`query` / `knowledge_base_id` / `top_k` / 每条命中的 `chunk_index`；
 * - `list_knowledge_bases`：`chunkCount` / `documentTitles`（前 20 个标题）/ `titlesError`；
 * - `list_knowledge_base_documents`：每条文档的 `error`（索引失败原因）。
 *
 * 样式一律走 style.scss 的类（主题令牌）：这里不写内联 px 字号，也不写死色值 ——
 * 内联 px 用不了 `var()`，「设置 → 字体大小 / 主题色」都跟不动（口径见 theme.scss 的字号等级一节）。
 * 折叠态那一行用共用的 `.tool-short-*` 片段，展开态用 `.kb-*`。
 */
import { t, tpl } from '@/ui/i18n'
import { IToolCallMessage, ToolMessageProps } from './IToolCallMessage'
import { failureReason, FailureBody } from './failure-text'
import CodeBlock from '../message/code-block'

interface SearchResultItem {
  id: string
  document_name: string
  document_id: string
  /** 片段在文档里的序号（Rust `ChunkResult::chunk_index`） */
  chunk_index?: number
  score: number
  snippet: string
}

interface KnowledgeBaseItem {
  id: string
  name: string
  description: string
  documentCount: number
  /** 分块总数（文本里写着 “Chunks: N”，以前界面看不到） */
  chunkCount?: number
  /** 前 N 个文档标题（与文本同一个预算，见 Rust `MAX_TITLES_PER_KB`） */
  documentTitles?: string[]
  /** 读文档列表失败的原因（`null` = 读成功） */
  titlesError?: string | null
}

interface DocumentItem {
  id: string
  file_name: string
  file_type: string
  chunk_count: number
  status: string
  /** 索引失败原因（`status === 'error'` 时有值） */
  error?: string | null
}

class KnowledgeBaseMessage implements IToolCallMessage {
  getToolName(): string {
    return 'knowledge_base'
  }

  getToolLabel(type: string): string {
    const labels: Record<string, string> = {
      search_knowledge_base: t('搜索知识库'),
      list_knowledge_bases: t('列出知识库'),
      list_knowledge_base_documents: t('列出文档'),
      get_knowledge_base_document: t('获取文档内容'),
      write_to_knowledge_base: t('写入知识库'),
      delete_knowledge_base_document: t('删除文档'),
    }
    return labels[type] || t('知识库')
  }

  getShortText(props: ToolMessageProps): string | React.ReactNode {
    try {
      // 失败（缺参 / RAG 未初始化 / 检索失败）：折叠行直接说原因，不摆一个“0 条结果”
      const failed = props.message?.isError
        ? failureReason(props.message.uiData as any)
        : null
      if (failed) return failed

      const input = props.useContent.input as any
      const type = props.useContent.name

      switch (type) {
        case 'search_knowledge_base': {
          const query: string = input?.query ?? ''
          const kbId: string = input?.knowledge_base_id ?? ''
          const uiData = props.message?.uiData as
            | { length?: number; results?: unknown[] }
            | undefined
          const count =
            uiData?.length ??
            (Array.isArray(uiData?.results) ? uiData.results.length : undefined)
          return (
            <div className="tool-short-row">
              <span className="tool-short-em">{query}</span>
              <span className="tool-short-muted">
                {count !== undefined
                  ? tpl('— $__count__ 条结果', { count })
                  : tpl('ID: $__id__', { id: kbId.slice(0, 8) + '...' })}
              </span>
            </div>
          )
        }

        case 'list_knowledge_bases': {
          const uiData = props.message?.uiData as
            | { length?: number; knowledgeBases?: KnowledgeBaseItem[] }
            | undefined
          const count = uiData?.length ?? 0
          return (
            tpl('共 $__count__ 个知识库', { count })
          )
        }

        case 'list_knowledge_base_documents': {
          const kbId: string = input?.knowledge_base_id ?? ''
          const uiData = props.message?.uiData as
            | { length?: number }
            | undefined
          const count = uiData?.length ?? 0
          return (
            tpl('ID: $__id__ · $__count__ 个文档', {
              id: kbId.slice(0, 8) + '...',
              count,
            })
          )
        }

        case 'get_knowledge_base_document': {
          const docId: string = input?.document_id ?? ''
          return (
            tpl('文档 ID: $__id__', { id: docId.slice(0, 8) + '...' })
          )
        }

        case 'write_to_knowledge_base': {
          const docName: string = input?.document_name ?? ''
          const uiData = props.message?.uiData as
            | { chunk_count?: number }
            | undefined
          const chunks = uiData?.chunk_count
          return (
            <div className="tool-short-row">
              <span className="tool-short-em">{docName}</span>
              {chunks !== undefined && (
                <span className="tool-short-muted">
                  {tpl('— $__count__ 个片段', { count: chunks })}
                </span>
              )}
            </div>
          )
        }

        case 'delete_knowledge_base_document': {
          const docId: string = input?.document_id ?? ''
          return (
            <span className="tool-short-danger">
              {tpl('文档 ID: $__id__', { id: docId.slice(0, 8) + '...' })}
            </span>
          )
        }

        default:
          return ''
      }
    } catch {
      return t('解析异常')
    }
  }

  getExpandView(props: ToolMessageProps): React.ReactNode {
    const content = props.message?.content as string | undefined
    if (props.message?.isError) {
      // 缺参（`invalid_argument`）/ 服务未初始化（`rag_unavailable`）/ 检索写入删除失败…
      return <FailureBody ui={props.message.uiData} content={content} />
    }
    try {
      const type = props.useContent.name
      const uiData = props.message?.uiData as any

      // 没有任何可渲染的东西（旧消息 / 宿主回退路径）
      if (!content && !uiData) {
        return <div className="kb-empty-state">{t('无返回数据')}</div>
      }

      // 针对 search_knowledge_base 做结构化渲染
      if (type === 'search_knowledge_base' && uiData) {
        const results = (uiData.results ?? []) as SearchResultItem[]
        // 「没检索到」是正常结论，不是失败 —— 空列表也要有话说
        if (results.length === 0) {
          return (
            <div className="kb-empty-state">
              {tpl('「$__query__」没有命中任何片段', {
                query: String(uiData.query ?? '').trim(),
              })}
            </div>
          )
        }
        return (
          <div className="kb-search-results-list">
            {/* 查询条件与候选数：文本里有，界面上也得有（防止“看的是哪次检索”说不清） */}
            {uiData.top_k != null && (
              <div className="kb-results-meta">
                {tpl('检索「$__query__」· 取前 $__topk__ 条 · 命中 $__count__ 条', {
                  query: String(uiData.query ?? '').trim(),
                  topk: Number(uiData.top_k),
                  count: results.length,
                })}
              </div>
            )}
            {results.map((item, index) => (
              <div key={item.id} className="kb-search-result-item">
                <div className="kb-search-result-header">
                  <span className="kb-search-result-index">#{index + 1}</span>
                  <span className="kb-search-result-doc">
                    {item.document_name}
                  </span>
                  <span className="kb-search-result-score">
                    {tpl('$__score__%', {
                      score: (item.score * 100).toFixed(0),
                    })}
                  </span>
                </div>
                <div className="kb-search-result-id">
                  {/* 片段序号：同一篇文档命中多块时靠它定位 */}
                  {item.chunk_index != null
                    ? tpl('文档 ID: $__id__ · 片段 #$__index__', {
                        id: item.document_id,
                        index: Number(item.chunk_index),
                      })
                    : tpl('文档 ID: $__id__', { id: item.document_id })}
                </div>
                <div className="kb-search-result-snippet">{item.snippet}</div>
              </div>
            ))}
          </div>
        )
      }

      // 针对 list_knowledge_bases 做结构化渲染
      if (type === 'list_knowledge_bases' && uiData) {
        const kbs = (uiData.knowledgeBases ?? []) as KnowledgeBaseItem[]
        if (kbs.length === 0) {
          return <div className="kb-empty-state">{t('还没有知识库')}</div>
        }
        return (
          <div className="kb-list-results">
            {kbs.map((kb, index) => {
              const titles = Array.isArray(kb.documentTitles)
                ? kb.documentTitles
                : []
              const total = Number(kb.documentCount ?? 0)
              return (
                <div key={kb.id} className="kb-list-item">
                  <div className="kb-list-item-header">
                    <span className="kb-list-item-index">#{index + 1}</span>
                    <span className="kb-list-item-name">{kb.name}</span>
                  </div>
                  <div className="kb-list-item-id">
                    {tpl('ID: $__id__', { id: kb.id })}
                  </div>
                  {kb.description && (
                    <div className="kb-list-item-desc">{kb.description}</div>
                  )}
                  {/* 文档数与分块数：文本里一直写着「Documents / Chunks」两项 */}
                  <div className="kb-list-item-meta">
                    {kb.chunkCount != null
                      ? tpl('$__docs__ 个文档 · $__chunks__ 个片段', {
                          docs: total,
                          chunks: Number(kb.chunkCount),
                        })
                      : tpl('$__count__ 个文档', { count: total })}
                  </div>
                  {/* 文档标题清单（文本里最多前 20 个，界面以前一个都看不到） */}
                  {titles.length > 0 && (
                    <ul className="kb-list-item-titles">
                      {titles.map((title, i) => (
                        <li key={`${i}-${title}`}>{title}</li>
                      ))}
                    </ul>
                  )}
                  {titles.length > 0 && total > titles.length && (
                    <div className="kb-list-item-more">
                      {tpl('仅列出前 $__shown__ 个（共 $__total__ 个）', {
                        shown: titles.length,
                        total,
                      })}
                    </div>
                  )}
                  {/* 读标题失败 ≠ 这个库没有文档：以前被静默吞成空列表 */}
                  {kb.titlesError && (
                    <div className="kb-list-item-error">
                      {tpl('读取文档列表失败：$__error__', {
                        error: kb.titlesError,
                      })}
                    </div>
                  )}
                </div>
              )
            })}
          </div>
        )
      }

      // 针对 list_knowledge_base_documents 做结构化渲染
      if (type === 'list_knowledge_base_documents' && uiData) {
        const docs = (uiData.documents ?? []) as DocumentItem[]
        if (docs.length === 0) {
          return <div className="kb-empty-state">{t('该知识库还没有文档')}</div>
        }
        return (
          <div className="kb-doc-list-results">
            {docs.map((doc, index) => (
              <div key={doc.id} className="kb-doc-item">
                <div className="kb-doc-item-header">
                  <span className="kb-doc-item-index">#{index + 1}</span>
                  <span className="kb-doc-item-name" title={doc.file_name}>
                    {doc.file_name}
                  </span>
                  <span className={`kb-doc-item-status status-${doc.status}`}>
                    {doc.status === 'ready'
                      ? t('就绪')
                      : doc.status === 'processing'
                        ? t('处理中')
                        : t('错误')}
                  </span>
                </div>
                <div className="kb-doc-item-id">
                  {tpl('ID: $__id__ · $__type__ · $__count__ 个片段', {
                    id: doc.id,
                    type: doc.file_type,
                    count: doc.chunk_count,
                  })}
                </div>
                {/* 索引失败的原因：以前界面只有「错误」两个字 */}
                {doc.error && (
                  <div className="kb-doc-item-error">
                    {tpl('索引失败：$__error__', { error: doc.error })}
                  </div>
                )}
              </div>
            ))}
          </div>
        )
      }

      // 兜底：使用 CodeBlock 展示原始内容
      return (
        <CodeBlock
          width={'100%'}
          maxHeight={600}
          showLineNumbers={false}>
          {content}
        </CodeBlock>
      )
    } catch {
      return <div className="error">{t('解析异常')}</div>
    }
  }

  diyWrapper(): boolean {
    return false
  }
}

export default KnowledgeBaseMessage
