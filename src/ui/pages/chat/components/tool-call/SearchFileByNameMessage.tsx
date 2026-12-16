/**
 * search_files_by_name —— 展开视图：命中的**文件清单**（不再是模型侧英文原文）。
 *
 * `uiData`（Rust `search/search_files_by_name.rs::present`）：
 *   `{ query, rootPath, length, items: string[] }` — `items` 是命中文件的绝对路径。
 * 展开后按列表渲染：每行可点 → 右侧面板打开（没有宿主退编辑器）；底部显示命中总数。
 * 旧消息（没有 `items`）才回落 `content` 原文。
 */
import { t, tpl } from '@/ui/i18n'
import { toShortPath } from '@/utils/common'
import { chatState, sessionStore, settingsState } from '@/ui/store'
import { IToolCallMessage, ToolMessageProps } from './IToolCallMessage'
import { FailureBody } from './failure-text'
import { copySearchText, openSearchHit } from './search-results'

/** `uiData`（成功侧；字段见 Rust `search/search_files_by_name.rs::present`） */
interface SearchFilesUi {
  query?: string
  rootPath?: string
  length?: number
  items?: unknown[]
}

const asString = (v: unknown): string => (typeof v === 'string' ? v : '')
const asNumber = (v: unknown): number | null =>
  typeof v === 'number' && Number.isFinite(v) ? v : null

function itemPathsOf(ui: SearchFilesUi | undefined): string[] {
  if (!ui || !Array.isArray(ui.items)) return []
  return ui.items.filter((p): p is string => typeof p === 'string' && p.length > 0)
}

/** 命中文件清单（可点 → 右侧面板打开；没有宿主退编辑器） */
function SearchFilesList({
  items,
  workspace,
}: {
  items: string[]
  workspace: string
}) {
  return (
    <div className="tool-search-list" role="list">
      {items.map((path, i) => (
        <button
          key={`${i}-${path}`}
          type="button"
          role="listitem"
          className="tool-search-hit is-file"
          title={path}
          onClick={(e) => {
            // 卡片外层（工具调用行）点了会折叠，行内点击必须拦下来
            e.stopPropagation()
            openSearchHit(path, workspace)
          }}>
          <span className="tool-search-hit-path">
            {toShortPath(path, workspace)}
          </span>
        </button>
      ))}
    </div>
  )
}

class SearchFileByNameMessage implements IToolCallMessage {
  getToolName(): string {
    return 'search_files_by_name'
  }
  getToolLabel(_type: string): string {
    return t('搜索文件')
  }
  getShortText(props: ToolMessageProps): React.ReactNode {
    try {
      const { query = '', path = '.' } = props.useContent.input as any
      const ui = props.message?.uiData as SearchFilesUi | undefined
      const length = asNumber(ui?.length) ?? null
      const workspace =
        sessionStore.getSession(chatState.value.currentSessionId)?.workspace ||
        settingsState.value.defaultWorkspace
      const shortRoot = toShortPath(path, workspace)
      const findStr = tpl('目录 $__path__ 搜索 ', {
        path: shortRoot,
      })
      return (
        <div className="tool-short-row">
          <span>{findStr}</span>
          <span className="tool-short-em">{query}</span>
          {length !== null && (
            <span className="tool-short-muted">
              {tpl(' 找到 $__count__ 项', { count: length })}
            </span>
          )}
        </div>
      )
    } catch {
      return t('解析异常')
    }
  }
  getExpandView(props: ToolMessageProps): React.ReactNode {
    if (!props.expand) {
      return <></>
    }
    if (props.message?.isError) {
      // `search_failed` / `cancelled` / 缺参：按 `errorKind` 本地化
      return (
        <FailureBody
          ui={props.message.uiData}
          content={props.message.content}
        />
      )
    }
    const ui = props.message?.uiData as SearchFilesUi | undefined
    const content = asString(props.message?.content)

    // 旧消息（没有结构化 items）：保持改造前的纯文本
    if (!ui || !Array.isArray(ui.items)) {
      return (
        <pre className="tool-plain-text tool-search-fallback">{content}</pre>
      )
    }

    const items = itemPathsOf(ui)
    const workspace =
      sessionStore.getSession(chatState.value.currentSessionId)?.workspace ||
      settingsState.value.defaultWorkspace ||
      ''
    const total = asNumber(ui.length) ?? items.length
    const root = asString(ui.rootPath)
    const query = asString(ui.query)

    return (
      <div className="tool-search-view" role="region" aria-label={t('搜索结果')}>
        <div className="tool-search-head">
          <span className="tool-search-title">{t('搜索文件')}</span>
          {root && (
            <span className="tool-search-root" title={root}>
              {toShortPath(root, workspace)}
            </span>
          )}
          {query && <span className="tool-search-query">{query}</span>}
          <span className="tool-search-summary">
            {items.length > 0
              ? tpl('共 $__count__ 项', { count: total })
              : t('未找到匹配的文件')}
          </span>
          {items.length > 0 && (
            <span className="tool-search-actions">
              <button
                type="button"
                className="tool-search-action"
                onClick={(e) => {
                  e.stopPropagation()
                  copySearchText(items.join('\n'))
                }}>
                {t('复制路径')}
              </button>
            </span>
          )}
        </div>
        {items.length > 0 ? (
          <SearchFilesList items={items} workspace={workspace} />
        ) : (
          // 空结果（`items = []`）：只说「未找到」—— 不把模型侧英文原文再贴一遍
          //（原文只在旧消息既没 `items` 字段时回落，那一条已在上面早退了）
          <div className="tool-search-empty">{t('未找到匹配的文件')}</div>
        )}
      </div>
    )
  }
  diyWrapper(): boolean {
    return true
  }
}

export default SearchFileByNameMessage
