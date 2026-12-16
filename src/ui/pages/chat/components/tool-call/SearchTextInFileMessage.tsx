/**
 * search_text_in_files —— 展开视图：**命中的文本片段**（路径:行号 + 命中行）。
 *
 * `uiData`（Rust `search/search_text_in_files.rs::present`）：
 *   `{ query, rootPath, length, truncated, shown, items: [{ path, line, text }] }`
 * 不再把模型侧的英文原文贴进 `<pre>`；命中行点一下 → 右侧面板打开该文件。
 * `truncated` 时底部提示「仅显示前 N 项（共 M 项）」—— 模型侧文本早已说过，
 * 以前界面只看得到英文。
 * 旧消息（没有 `items` 数组）才回落 `content` 原文。
 */
import { t, tpl } from '@/ui/i18n'
import { toShortPath } from '@/utils/common'
import { chatState, sessionStore, settingsState } from '@/ui/store'
import { IToolCallMessage, ToolMessageProps } from './IToolCallMessage'
import { FailureBody } from './failure-text'
import {
  LineBadge,
  copySearchText,
  openSearchHit,
  truncatedNote,
} from './search-results'

/** 一条命中（字段见 Rust `present` 的 `items[]`） */
interface TextHit {
  path: string
  line?: number
  text?: string
}

/** `uiData`（成功侧） */
interface SearchTextUi {
  query?: string
  rootPath?: string
  length?: number
  truncated?: boolean
  shown?: number
  items?: unknown[]
}

const asString = (v: unknown): string => (typeof v === 'string' ? v : '')
const asNumber = (v: unknown): number | null =>
  typeof v === 'number' && Number.isFinite(v) ? v : null

function hitsOf(ui: SearchTextUi | undefined): TextHit[] {
  if (!ui || !Array.isArray(ui.items)) return []
  const out: TextHit[] = []
  for (const raw of ui.items) {
    if (!raw || typeof raw !== 'object') continue
    const r = raw as Record<string, unknown>
    const path = asString(r.path)
    if (!path) continue
    out.push({
      path,
      line: asNumber(r.line) ?? undefined,
      text: typeof r.text === 'string' ? r.text : undefined,
    })
  }
  return out
}

/** 命中行：等宽，保留原行空白与超长折行 */
function HitText({ text }: { text?: string }) {
  if (text === undefined || text === null || text === '') {
    return <span className="tool-search-hit-text is-empty">{t('（空行）')}</span>
  }
  return <span className="tool-search-hit-text">{text}</span>
}

/** 单条命中（可点 → 右侧面板打开） */
function HitRow({
  hit,
  workspace,
}: {
  hit: TextHit
  workspace: string
}) {
  return (
    <button
      type="button"
      role="listitem"
      className="tool-search-hit is-text"
      title={hit.path}
      onClick={(e) => {
        // 外层（工具调用行）点了会折叠，行内点击必须拦下来
        e.stopPropagation()
        openSearchHit(hit.path, workspace, hit.line)
      }}>
      <LineBadge line={hit.line} />
      <code className="tool-search-hit-code">
        <HitText text={hit.text} />
      </code>
    </button>
  )
}

/** 按文件分组（命中通常集中在少数文件里，一组一个路径抬头） */
function groupByPath(hits: TextHit[]): { path: string; rows: TextHit[] }[] {
  const groups: { path: string; rows: TextHit[] }[] = []
  let current: { path: string; rows: TextHit[] } | null = null
  for (const hit of hits) {
    if (!current || current.path !== hit.path) {
      current = { path: hit.path, rows: [] }
      groups.push(current)
    }
    current.rows.push(hit)
  }
  return groups
}

class SearchTextInFileMessage implements IToolCallMessage {
  diyWrapper(): boolean {
    return true
  }
  getToolName(): string {
    return 'search_text_in_files'
  }
  getToolLabel(_type: string): string {
    return t('搜索关键字')
  }
  getShortText(props: ToolMessageProps): string | React.ReactNode {
    try {
      const { path = '.', query } = props.useContent.input as any
      const ui = props.message?.uiData as SearchTextUi | undefined
      const length = asNumber(ui?.length)
      const workspace =
        sessionStore.getSession(chatState.value.currentSessionId)?.workspace ||
        settingsState.value.defaultWorkspace
      const shortRoot = toShortPath(path, workspace)
      return (
        <div className="tool-short-row">
          <span>{tpl('在 $__path__ 中搜索', { path: shortRoot })}</span>
          <span className="tool-short-em">{query}</span>
          {length !== null && (
            <span className="tool-short-muted">
              {tpl(' 找到$__count__项', { count: length })}
            </span>
          )}
          {ui?.truncated === true && (
            <span className="tool-short-muted">✂️ {t('已截断')}</span>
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
    const ui = props.message?.uiData as SearchTextUi | undefined
    const content = asString(props.message?.content)

    // 旧消息（没有 items）：保持改造前的纯文本
    if (!ui || !Array.isArray(ui.items)) {
      return (
        <pre className="tool-plain-text tool-search-fallback">{content}</pre>
      )
    }

    const hits = hitsOf(ui)
    const workspace =
      sessionStore.getSession(chatState.value.currentSessionId)?.workspace ||
      settingsState.value.defaultWorkspace ||
      ''
    const total = asNumber(ui.length) ?? hits.length
    const shown = asNumber(ui.shown) ?? hits.length
    const root = asString(ui.rootPath)
    const query = asString(ui.query)
    const groups = groupByPath(hits)
    const note = truncatedNote(ui.truncated, shown, total)
    const copyText = hits
      .map((h) => `${h.path}:${h.line ?? ''}  ${(h.text ?? '').trim()}`)
      .join('\n')

    return (
      <div className="tool-search-view" role="region" aria-label={t('搜索结果')}>
        <div className="tool-search-head">
          <span className="tool-search-title">{t('搜索关键字')}</span>
          {root && (
            <span className="tool-search-root" title={root}>
              {toShortPath(root, workspace)}
            </span>
          )}
          {query && <span className="tool-search-query">{query}</span>}
          <span className="tool-search-summary">
            {hits.length > 0
              ? tpl('共 $__count__ 处命中', { count: total })
              : t('未找到匹配的内容')}
          </span>
          {hits.length > 0 && (
            <span className="tool-search-actions">
              <button
                type="button"
                className="tool-search-action"
                onClick={(e) => {
                  e.stopPropagation()
                  copySearchText(copyText)
                }}>
                {t('复制结果')}
              </button>
            </span>
          )}
        </div>

        {groups.length > 0 ? (
          <div className="tool-search-groups">
            {groups.map((group, gi) => (
              <div className="tool-search-group" key={`${gi}-${group.path}`}>
                <div className="tool-search-group-path" title={group.path}>
                  {toShortPath(group.path, workspace)}
                </div>
                <div className="tool-search-list" role="list">
                  {group.rows.map((hit, i) => (
                    <HitRow
                      key={`${i}-${hit.line ?? ''}`}
                      hit={hit}
                      workspace={workspace}
                    />
                  ))}
                </div>
              </div>
            ))}
          </div>
        ) : (
          <div className="tool-search-empty">{t('未找到匹配的内容')}</div>
        )}

        {note && <div className="tool-search-note">{note}</div>}
      </div>
    )
  }
}

export default SearchTextInFileMessage
