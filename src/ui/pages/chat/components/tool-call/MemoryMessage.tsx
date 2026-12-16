/**
 * MemoryMessage — memory_search / memory_recall / memory_write 工具调用的消息展示。
 *
 * 折叠行：做了什么（检索词 / 目标 id / 新记忆摘要）+ 结果状态（从 `uiData` 读，按界面语言重建）。
 * 展开：按**结构化 `uiData`** 渲染（不再贴模型侧英文原文，旧消息没有对应字段才回落 `content`）：
 *   · memory_search：查询词 + 命中条数 + 条目清单（分类 / 级别 / 命中次数 / 来源日 / 摘要 / 可复制 id）
 *     + 被项目作用域藏起来的条数；
 *   · memory_recall：分类 / 级别 / 停用标记 / 详情状态（无详情 · 详情读不到的原因）+ 正文；
 *   · memory_write：实际存下的摘要 + 存储范围（项目 / 全局）+ 查重结论
 *     （已存在未新建 / 取代并归档旧版 / 与永久记忆冲突未覆盖）+ 详情与截断状态；
 *   · 早退（存储不可用 / 参数错误）：本地化说明。
 *
 * 数据形状见 Rust `agent/memory/tools.rs`（search / recall / write 的 `ui_data`）。
 * ⚠️ 记忆正文是用户内容，只在本组件里展示，不进埋点（与 Rust 侧口径一致）。
 */
import { t, tpl } from '@/ui/i18n'
import { kindLabel, levelLabel } from '@/ui/pages/Settings/memory/labels'
import { IToolCallMessage, ToolMessageProps } from './IToolCallMessage'
import { FailureBody } from './failure-text'
import { copySearchText } from './search-results'

/** 一行里摘要最多显示多少字符（超出截断，完整内容在展开视图） */
const SHORT_SUMMARY_CHARS = 30

/** search 命中的一条记忆（`memory_ui_item`） */
interface MemoryItem {
  id: string
  level: string
  kind: string
  summary: string
  sourceDay?: string
  hits?: number
  hasDetail?: boolean
}

/** `uiData`（三种 mode + 早退共用，按 `mode` 分支读） */
interface MemoryUi {
  mode?: string
  available?: boolean
  error?: string
  param?: string
  value?: string
  allowed?: string
  query?: string
  count?: number
  hiddenByScope?: number
  items?: unknown[]
  memoryId?: string
  found?: boolean
  level?: string
  kind?: string
  summary?: string
  body?: string
  bodyChars?: number
  hasDetail?: boolean
  detailRead?: boolean
  detailErrorKind?: string | null
  detailError?: string | null
  disabled?: boolean
  chars?: number
  projectPath?: string | null
  truncated?: boolean
  deduped?: boolean
  replaces?: string | null
  similarity?: number | null
  conflictMemoryId?: string | null
}

const asString = (v: unknown): string => (typeof v === 'string' ? v : '')
const asNumber = (v: unknown): number | null =>
  typeof v === 'number' && Number.isFinite(v) ? v : null

function itemsOf(ui: MemoryUi): MemoryItem[] {
  if (!Array.isArray(ui.items)) return []
  const out: MemoryItem[] = []
  for (const raw of ui.items) {
    if (!raw || typeof raw !== 'object') continue
    const r = raw as Record<string, unknown>
    const summary = asString(r.summary)
    if (!summary) continue
    out.push({
      id: asString(r.id),
      level: asString(r.level),
      kind: asString(r.kind),
      summary,
      sourceDay: asString(r.sourceDay),
      hits: asNumber(r.hits) ?? undefined,
      hasDetail: r.hasDetail === true,
    })
  }
  return out
}

/** 参数错误 / 存储不可用 → 界面语言文案 */
function errorText(ui: MemoryUi): string {
  switch (asString(ui.error)) {
    case 'missing_param':
      return tpl('缺少必填参数：$__param__', { param: asString(ui.param) })
    case 'invalid_param':
      return tpl('参数 $__param__ 的值「$__value__」无效（允许：$__allowed__）', {
        param: asString(ui.param),
        value: asString(ui.value),
        allowed: asString(ui.allowed),
      })
    default:
      return t('解析异常')
  }
}

/** 记忆 id：点一下复制（模型侧靠 id 调 memory_recall，界面里也能直接拿走） */
function IdChip({ id }: { id: string }) {
  if (!id) return null
  return (
    <button
      type="button"
      className="tool-mem-id"
      title={t('复制 ID')}
      onClick={(e) => {
        // 外层（工具调用行）点了会折叠，行内点击必须拦下来
        e.stopPropagation()
        copySearchText(id)
      }}>
      {tpl('ID：$__id__', { id })}
    </button>
  )
}

/** 分类 / 级别小片（分类名与「设置 → 记忆」同一套词汇） */
function KindChip({ kind }: { kind: string }) {
  if (!kind) return null
  return <span className="tool-mem-kind">{kindLabel(kind)}</span>
}

function LevelChip({ level }: { level: string }) {
  if (!level) return null
  const cls = `tool-mem-level ${level === 'permanent' ? 'is-permanent' : ''}`
  return <span className={cls}>{levelLabel(level)}</span>
}

/** 检索结果的一条记忆 */
function MemoryCard({ item }: { item: MemoryItem }) {
  const hits = asNumber(item.hits) ?? 0
  return (
    <div className="tool-mem-item">
      <div className="tool-mem-item-head">
        <KindChip kind={item.kind} />
        <LevelChip level={item.level} />
        {item.hasDetail === true && (
          <span className="tool-mem-chip">{t('有详情')}</span>
        )}
        {hits > 0 && (
          <span className="tool-mem-chip">
            {tpl('命中 $__count__ 次', { count: hits })}
          </span>
        )}
        {item.sourceDay && (
          <span className="tool-mem-chip">
            {tpl('来源 $__day__', { day: item.sourceDay })}
          </span>
        )}
        <IdChip id={item.id} />
      </div>
      <div className="tool-mem-text">{item.summary}</div>
    </div>
  )
}

/** memory_search：命中清单 */
function SearchView({ ui, content }: { ui: MemoryUi; content: string }) {
  if (!Array.isArray(ui.items)) {
    // 旧数据：没有结构化 items → 保持改造前的纯文本
    return content ? <pre className="tool-plain-text">{content}</pre> : null
  }
  const items = itemsOf(ui)
  const query = asString(ui.query)
  const hidden = asNumber(ui.hiddenByScope) ?? 0
  const count = asNumber(ui.count) ?? items.length
  return (
    <div className="tool-mem-view" role="region" aria-label={t('检索记忆')}>
      <div className="tool-mem-head">
        <span className="tool-mem-title">{t('检索记忆')}</span>
        {query && <span className="tool-mem-keyword">{query}</span>}
        <span className="tool-mem-summary">
          {count > 0
            ? tpl('$__count__ 条记忆', { count })
            : t('无匹配记忆')}
        </span>
      </div>

      {items.length > 0 ? (
        <div className="tool-mem-list">
          {items.map((item, i) => (
            <MemoryCard key={`${i}-${item.id}-${item.summary}`} item={item} />
          ))}
        </div>
      ) : (
        <div className="tool-mem-empty">{t('无匹配记忆')}</div>
      )}

      {hidden > 0 && (
        <div className="tool-mem-note">
          {tpl('另有 $__count__ 条匹配属于其他项目，在当前工作区已隐藏', {
            count: hidden,
          })}
        </div>
      )}
    </div>
  )
}

/** memory_recall：单条记忆正文 */
function RecallView({ ui, content }: { ui: MemoryUi; content: string }) {
  const id = asString(ui.memoryId)
  if (ui.found !== true) {
    return (
      <div className="tool-mem-view" role="region" aria-label={t('读取记忆详情')}>
        <div className="tool-mem-head">
          <span className="tool-mem-title">{t('读取记忆详情')}</span>
          <IdChip id={id} />
        </div>
        <div className="tool-mem-empty">{t('没有找到这条记忆')}</div>
      </div>
    )
  }
  // 旧数据没有 `body`（正文只在模型侧英文句子里）→ 保持原样贴原文
  if (typeof ui.body !== 'string') {
    return content ? <pre className="tool-plain-text">{content}</pre> : null
  }
  const body = ui.body
  const hasDetail = ui.hasDetail === true
  const detailRead = ui.detailRead === true
  const summary = asString(ui.summary)
  const bodyChars = asNumber(ui.bodyChars) ?? body.length
  const detailError = asString(ui.detailError)
  return (
    <div className="tool-mem-view" role="region" aria-label={t('读取记忆详情')}>
      <div className="tool-mem-head">
        <span className="tool-mem-title">{t('读取记忆详情')}</span>
        <KindChip kind={asString(ui.kind)} />
        <LevelChip level={asString(ui.level)} />
        <span className="tool-mem-summary">
          {tpl('$__count__ 字符', { count: bodyChars })}
        </span>
        <IdChip id={id} />
      </div>

      {ui.disabled === true && (
        <div className="tool-mem-note is-error">
          {t('该记忆已停用，不会注入新会话')}
        </div>
      )}
      {!hasDetail && (
        <div className="tool-mem-muted">{t('该记忆没有详情，摘要即全文')}</div>
      )}
      {hasDetail && !detailRead && (
        <div className="tool-mem-note">
          {t('详情读取失败，以下为摘要')}
          {ui.detailErrorKind === 'kb_unavailable'
            ? ` · ${t('知识库不可用，无法读取详情')}`
            : detailError
              ? ` · ${detailError}`
              : ''}
        </div>
      )}
      {detailRead && summary && (
        <div className="tool-mem-muted">
          {tpl('摘要：$__summary__', { summary })}
        </div>
      )}

      <pre className="tool-mem-body">{body}</pre>
    </div>
  )
}

/** memory_write：写入结果 */
function WriteView({
  ui,
  input,
  content,
}: {
  ui: MemoryUi
  input: Record<string, unknown>
  content: string
}) {
  const storedSummary = asString(ui.summary)
  const inputSummary = asString(input?.summary)
  // 极旧数据既没有 uiData.summary 也没有入参摘要 → 保持原样贴原文
  if (typeof ui.summary !== 'string' && typeof input?.summary !== 'string') {
    return content ? <pre className="tool-plain-text">{content}</pre> : null
  }
  const summary = storedSummary || inputSummary
  const id = asString(ui.memoryId)
  const projectPath = asString(ui.projectPath)
  const replaces = asString(ui.replaces)
  const similarity = asNumber(ui.similarity)
  const conflict = asString(ui.conflictMemoryId)
  const hasDetail = ui.hasDetail === true
  const wantDetail = asString(input?.detail).length > 0
  const chars = asNumber(ui.chars)
  return (
    <div className="tool-mem-view" role="region" aria-label={t('写入记忆')}>
      <div className="tool-mem-head">
        <span className="tool-mem-title">{t('写入记忆')}</span>
        <KindChip kind={asString(ui.kind)} />
        <LevelChip level={asString(ui.level)} />
        {hasDetail && <span className="tool-mem-chip">{t('已保存详情')}</span>}
        {chars !== null && (
          <span className="tool-mem-summary">
            {tpl('$__count__ 字符', { count: chars })}
          </span>
        )}
        <IdChip id={id} />
      </div>

      <div className="tool-mem-text">{summary}</div>

      {ui.deduped === true && (
        <div className="tool-mem-note">{t('已存在相同记忆，未新建条目')}</div>
      )}
      {replaces && (
        <div className="tool-mem-note">
          {tpl('已归档旧记忆 $__id__（相似度 $__sim__）', {
            id: replaces,
            sim: similarity !== null ? similarity.toFixed(2) : '—',
          })}
        </div>
      )}
      {conflict && (
        <div className="tool-mem-note is-error">
          {tpl('与永久记忆 $__id__ 冲突，未覆盖', { id: conflict })}
        </div>
      )}
      {!hasDetail && wantDetail && (
        <div className="tool-mem-note">{t('详情未能保存（仅保存了摘要）')}</div>
      )}
      {ui.truncated === true && (
        <div className="tool-mem-note">{t('摘要超长已截断')}</div>
      )}

      <div className="tool-mem-chips">
        <span className="tool-mem-chip">
          {projectPath
            ? tpl('项目 $__path__', { path: projectPath })
            : t('全局（跨项目通用）')}
        </span>
      </div>
    </div>
  )
}

class MemoryMessage implements IToolCallMessage {
  getToolName(): string {
    return 'memory_search'
  }

  getToolLabel(type: string): string {
    const labels: Record<string, string> = {
      memory_search: t('检索记忆'),
      memory_recall: t('读取记忆详情'),
      memory_write: t('写入记忆'),
    }
    return labels[type] || t('长期记忆')
  }

  getShortText(props: ToolMessageProps): React.ReactNode {
    try {
      const type = props.useContent.name
      const input = (props.useContent.input ?? {}) as any
      const ui = props.message?.uiData as MemoryUi | undefined

      // 无本地存储（库打不开 / 浏览器环境）：如实说明，而不是显示「0 条结果」
      if (ui?.available === false) {
        return <span className="tool-short-muted">{t('记忆功能不可用')}</span>
      }

      // 参数错误：直接说哪个参数不对（不再显示「检索「」」这种空壳）
      if (ui?.mode === 'error') {
        return <span className="tool-short-muted">{errorText(ui)}</span>
      }

      if (type === 'memory_search') {
        const count = ui?.count
        const parts = [tpl('检索「$__query__」', { query: input?.query ?? '' })]
        if (count === 0) parts.push(t('无匹配记忆'))
        else if (typeof count === 'number') parts.push(tpl('$__count__ 条记忆', { count }))
        return <span>{parts.join(' · ')}</span>
      }

      if (type === 'memory_recall') {
        const id = ui?.memoryId ?? input?.memory_id ?? ''
        const parts = [tpl('读取 $__id__', { id })]
        // 「有链接但读不到详情」和「本来就没有详情」是两件事，分别显示
        if (ui?.found === false) parts.push(t('没有找到这条记忆'))
        if (ui?.found !== false && ui?.hasDetail === false) parts.push(t('该记忆没有详情'))
        if (ui?.disabled === true) parts.push(t('已停用'))
        return <span>{parts.join(' · ')}</span>
      }

      const raw = asString(ui?.summary) || asString(input?.summary)
      const short =
        raw.length > SHORT_SUMMARY_CHARS
          ? raw.slice(0, SHORT_SUMMARY_CHARS) + '…'
          : raw
      const parts = [tpl('保存「$__summary__」', { summary: short })]
      if (ui?.deduped === true) parts.push(t('已存在'))
      return <span>{parts.join(' · ')}</span>
    } catch {
      return t('解析异常')
    }
  }

  getExpandView(props: ToolMessageProps): React.ReactNode {
    if (!props.expand) {
      return <></>
    }
    const content = asString(props.message?.content)
    if (props.message?.isError) {
      return <FailureBody ui={props.message.uiData} content={content} />
    }
    const ui = props.message?.uiData as MemoryUi | undefined
    // 旧消息（无 uiData）：保持改造前的纯文本
    if (!ui) {
      return content ? <pre className="tool-plain-text">{content}</pre> : null
    }
    if (ui.available === false) {
      return (
        <div
          className="tool-mem-view"
          role="region"
          aria-label={t('长期记忆')}>
          <div className="tool-mem-empty">{t('记忆功能不可用')}</div>
        </div>
      )
    }
    if (ui.mode === 'error') {
      return (
        <div
          className="tool-mem-view"
          role="region"
          aria-label={t('长期记忆')}>
          <div className="tool-mem-note">{errorText(ui)}</div>
        </div>
      )
    }
    if (ui.mode === 'search') {
      return <SearchView ui={ui} content={content} />
    }
    if (ui.mode === 'recall') {
      return <RecallView ui={ui} content={content} />
    }
    if (ui.mode === 'write') {
      const input = (props.useContent.input ?? {}) as Record<string, unknown>
      return <WriteView ui={ui} input={input} content={content} />
    }
    return content ? <pre className="tool-plain-text">{content}</pre> : null
  }

  diyWrapper(): boolean {
    return true
  }
}

export default MemoryMessage
