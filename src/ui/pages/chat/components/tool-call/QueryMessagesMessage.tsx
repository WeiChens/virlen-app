/**
 * QueryMessagesMessage — list_messages / read_messages 工具调用的消息展示。
 *
 * 折叠态一行：作用范围（时序区间 / 条数）或状态（按 `uiData.status` 本地化）。
 * 展开态按**结构化 `uiData`** 渲染（不再贴模型侧英文原文）：
 *   · list_messages（mode = 'list'）：可查询区间 + 时序清单
 *     （#seq / 角色 / 时间 / 调用的工具 / 摘要 / 消息 id，含翻页提示）；
 *   · read_messages（mode = 'window'）：窗口范围 + 逐条消息
 *     （正文、工具调用摘要、错误标记、附件提示、深度思考「已省略」标记）；
 *   · 早退状态（未压缩 / 已在上下文 / 未找到 / 关键词无命中 / 预算用尽 …）：一行本地化状态 + 区间信息。
 * 旧消息（没有 `uiData`）才回落 `content` 纯文本。
 *
 * 数据形状见 Rust `agent/native_tools/chat/{list_messages,read_messages}.rs` + `session_db/types.rs`
 * （`MessageTimelineItem` / `MessageBrief` 均按 camelCase 序列化）。
 */
import { t, tpl, getCurrentLanguage } from '@/ui/i18n'
import type { MessageRole } from '@/types'
import { ROLE_ICON, DEFAULT_ROLE_ICON, roleLabel } from '../sidebar/message-role'
import { IToolCallMessage, ToolMessageProps } from './IToolCallMessage'
import { FailureBody } from './failure-text'
import { copySearchText } from './search-results'

/** 时序概览项（`MessageTimelineItem`，list 模式 `items[]`） */
interface TimelineItem {
  seq: number
  id: string
  role: string
  timestamp?: number
  preview?: string
  toolNames?: unknown
}

/** 工具调用摘要（`ToolCallBrief`） */
interface ToolCallBrief {
  name: string
  inputBrief?: string
  inputTruncated?: boolean
}

/** 单条消息骨架（`MessageBrief`，window 模式 `messages[]`） */
interface BriefMessage {
  seq: number
  id: string
  role: string
  timestamp?: number
  text?: string
  textTruncated?: boolean
  hasAttachments?: boolean
  toolCalls?: unknown
  toolCallId?: string | null
  isError?: boolean | null
  hasReasoning?: boolean
}

/** `uiData`（成功 / 早退共用一个松结构，按 `mode` + `status` 分支读） */
interface QueryUi {
  mode?: string
  status?: string
  total?: number
  boundarySeq?: number | null
  hasMore?: boolean
  nextCursor?: number | null
  keyword?: string | null
  items?: unknown[]
  anchorSeq?: number
  startSeq?: number
  endSeq?: number
  clampedByBoundary?: boolean
  messages?: unknown[]
}

const asString = (v: unknown): string => (typeof v === 'string' ? v : '')
const asNumber = (v: unknown): number | null =>
  typeof v === 'number' && Number.isFinite(v) ? v : null

/** 时间戳 → 本地绝对时间（口径同消息详情弹窗：24 小时制） */
function timeText(ts: unknown): string {
  if (typeof ts !== 'number' || !Number.isFinite(ts) || ts <= 0) return ''
  return new Date(ts).toLocaleString(getCurrentLanguage(), { hour12: false })
}

function timelineOf(ui: QueryUi): TimelineItem[] {
  if (!Array.isArray(ui.items)) return []
  const out: TimelineItem[] = []
  for (const raw of ui.items) {
    if (!raw || typeof raw !== 'object') continue
    const r = raw as Record<string, unknown>
    const seq = asNumber(r.seq)
    const id = asString(r.id)
    if (seq === null || !id) continue
    out.push({
      seq,
      id,
      role: asString(r.role),
      timestamp: asNumber(r.timestamp) ?? undefined,
      preview: typeof r.preview === 'string' ? r.preview : undefined,
      toolNames: r.toolNames,
    })
  }
  return out
}

function toolCallsOf(raw: unknown): ToolCallBrief[] {
  if (!Array.isArray(raw)) return []
  const out: ToolCallBrief[] = []
  for (const item of raw) {
    if (!item || typeof item !== 'object') continue
    const r = item as Record<string, unknown>
    const name = asString(r.name)
    if (!name) continue
    out.push({
      name,
      inputBrief: typeof r.inputBrief === 'string' ? r.inputBrief : undefined,
      inputTruncated: r.inputTruncated === true,
    })
  }
  return out
}

function briefsOf(ui: QueryUi): BriefMessage[] {
  if (!Array.isArray(ui.messages)) return []
  const out: BriefMessage[] = []
  for (const raw of ui.messages) {
    if (!raw || typeof raw !== 'object') continue
    const r = raw as Record<string, unknown>
    const seq = asNumber(r.seq)
    const id = asString(r.id)
    if (seq === null || !id) continue
    out.push({
      seq,
      id,
      role: asString(r.role),
      timestamp: asNumber(r.timestamp) ?? undefined,
      text: typeof r.text === 'string' ? r.text : undefined,
      textTruncated: r.textTruncated === true,
      hasAttachments: r.hasAttachments === true,
      toolCalls: r.toolCalls,
      toolCallId: typeof r.toolCallId === 'string' ? r.toolCallId : null,
      isError: r.isError === true ? true : r.isError === false ? false : null,
      hasReasoning: r.hasReasoning === true,
    })
  }
  return out
}

/** 角色图标 + 本地化显示名（与「导入知识库」详情弹窗同一套词汇） */
function RoleTag({ role }: { role: string }) {
  return (
    <span className="tool-msg-role">
      {ROLE_ICON[role] ?? DEFAULT_ROLE_ICON} {roleLabel(role as MessageRole)}
    </span>
  )
}

/** 消息 id：点一下复制（模型侧靠 id 调 read_messages，界面里能直接拿走） */
function IdChip({ id }: { id: string }) {
  if (!id) return null
  return (
    <button
      type="button"
      className="tool-msg-id"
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

/** 视觉区间：`#1..#5`；上界缺失（未压缩）时给空串 */
function queryableRange(boundarySeq: number | null): string {
  if (boundarySeq === null) return ''
  const upper = boundarySeq - 1
  return upper >= 1 ? `#1..#${upper}` : ''
}

/** 早退状态 → 界面语言文案（旧消息没有 `status` 时不进这里） */
function statusText(ui: QueryUi): string {
  switch (asString(ui.status)) {
    case 'no_session':
      return t('没有活动对话')
    case 'unavailable':
      return t('消息历史不可用')
    case 'empty_conversation':
      return t('对话暂无消息')
    case 'not_compressed':
      return t('未压缩，无需查询')
    case 'not_found':
      return t('未找到该消息')
    case 'in_context':
      return t('已在上下文中')
    case 'budget_exceeded':
      return t('历史消息查询已达上限')
    case 'empty': {
      const keyword = asString(ui.keyword)
      return keyword
        ? tpl('没有匹配「$__kw__」的旧消息', { kw: keyword })
        : t('没有更早的历史消息')
    }
    default:
      return t('查询历史消息')
  }
}

/** 状态卡片：一行本地化状态 + 区间信息（锚点 / 可查询区间 / 会话总数） */
function StatusView({ ui }: { ui: QueryUi }) {
  const boundary = asNumber(ui.boundarySeq)
  const total = asNumber(ui.total)
  const anchor = asNumber(ui.anchorSeq)
  const range = queryableRange(boundary)
  return (
    <div
      className="tool-msg-view"
      role="region"
      aria-label={t('查询历史消息')}>
      <div className="tool-msg-status">{statusText(ui)}</div>
      {(range || anchor !== null || total !== null) && (
        <div className="tool-msg-chips">
          {anchor !== null && (
            <span className="tool-msg-chip">
              {tpl('锚点 $__anchor__', { anchor: `#${anchor}` })}
            </span>
          )}
          {range && (
            <span className="tool-msg-chip">
              {tpl('可查询区间 $__range__', { range })}
            </span>
          )}
          {total !== null && (
            <span className="tool-msg-chip">
              {tpl('会话共 $__count__ 条', { count: total })}
            </span>
          )}
        </div>
      )}
    </div>
  )
}

/** 时序清单的一行（list 模式） */
function TimelineRow({ item }: { item: TimelineItem }) {
  const time = timeText(item.timestamp)
  const tools = Array.isArray(item.toolNames)
    ? item.toolNames.filter((n): n is string => typeof n === 'string' && n.length > 0)
    : []
  return (
    <div className="tool-msg-item">
      <div className="tool-msg-item-head">
        <span className="tool-msg-seq">#{item.seq}</span>
        <RoleTag role={item.role} />
        {time && <span className="tool-msg-time">{time}</span>}
        <IdChip id={item.id} />
      </div>
      {tools.length > 0 && (
        <div className="tool-msg-tools">
          {tools.map((name, i) => (
            <span className="tool-msg-tool" key={`${i}-${name}`}>
              {name}
            </span>
          ))}
        </div>
      )}
      {item.preview && <div className="tool-msg-preview">{item.preview}</div>}
    </div>
  )
}

/** 单条消息（window 模式） */
function WindowMessage({ m }: { m: BriefMessage }) {
  const time = timeText(m.timestamp)
  const calls = toolCallsOf(m.toolCalls)
  const text = m.text ?? ''
  const toolCallId = m.toolCallId ?? ''
  return (
    <div className="tool-msg-item">
      <div className="tool-msg-item-head">
        <span className="tool-msg-seq">#{m.seq}</span>
        <RoleTag role={m.role} />
        {time && <span className="tool-msg-time">{time}</span>}
        <IdChip id={m.id} />
      </div>
      {calls.map((c, i) => (
        <div className="tool-msg-line tool-msg-call" key={`${i}-${c.name}`}>
          <span className="tool-msg-call-name">{c.name}</span>
          {c.inputBrief && (
            <code className="tool-msg-call-input">
              {c.inputBrief}
              {c.inputTruncated ? '…' : ''}
            </code>
          )}
        </div>
      ))}
      {toolCallId && (
        <div className="tool-msg-line">
          <span>{tpl('工具调用 ID：$__id__', { id: toolCallId })}</span>
          {m.isError === true && (
            <span className="tool-msg-flag is-error">{t('执行失败')}</span>
          )}
        </div>
      )}
      {m.hasReasoning === true && (
        <div className="tool-msg-line tool-msg-muted">
          {t('深度思考已省略')}
        </div>
      )}
      {text ? (
        <pre className="tool-msg-text">{text}</pre>
      ) : (
        <div className="tool-msg-line tool-msg-muted">{t('无正文内容')}</div>
      )}
      {m.textTruncated === true && (
        <div className="tool-msg-note">{t('正文已截断')}</div>
      )}
      {m.hasAttachments === true && (
        <div className="tool-msg-line tool-msg-muted">{t('含附件')}</div>
      )}
    </div>
  )
}

/** list 模式：可查询区间 + 时序清单 */
function ListView({ ui, content }: { ui: QueryUi; content: string }) {
  if (!Array.isArray(ui.items)) {
    // 极旧数据：有 uiData 但没有 items 数组 → 仍回落原文
    return content ? <pre className="tool-plain-text">{content}</pre> : null
  }
  const items = timelineOf(ui)
  const total = asNumber(ui.total) ?? items.length
  const range = queryableRange(asNumber(ui.boundarySeq))
  const keyword = asString(ui.keyword)
  const hasMore = ui.hasMore === true
  const cursor = asNumber(ui.nextCursor)

  return (
    <div
      className="tool-msg-view"
      role="region"
      aria-label={t('列出历史消息')}>
      <div className="tool-msg-head">
        <span className="tool-msg-title">{t('列出历史消息')}</span>
        {keyword && (
          <span className="tool-msg-keyword">
            {tpl('关键词 $__kw__', { kw: keyword })}
          </span>
        )}
        {range && (
          <span className="tool-msg-chip">
            {tpl('可查询区间 $__range__', { range })}
          </span>
        )}
        <span className="tool-msg-summary">
          {tpl('会话共 $__count__ 条', { count: total })}
        </span>
      </div>

      {items.length === 0 ? (
        <div className="tool-msg-empty">{t('暂无结果')}</div>
      ) : (
        <div className="tool-msg-list">
          {items.map((item, i) => (
            <TimelineRow key={`${i}-${item.seq}-${item.id}`} item={item} />
          ))}
        </div>
      )}

      {hasMore ? (
        <div className="tool-msg-note">
          {tpl('还有更早的消息 · 继续查询 cursor=$__cursor__', {
            cursor: cursor ?? '',
          })}
        </div>
      ) : (
        <div className="tool-msg-note">{t('已是可查询区间最早一页')}</div>
      )}
    </div>
  )
}

/** window 模式：窗口范围 + 逐条消息 */
function WindowView({ ui, content }: { ui: QueryUi; content: string }) {
  if (!Array.isArray(ui.messages)) {
    return content ? <pre className="tool-plain-text">{content}</pre> : null
  }
  const messages = briefsOf(ui)
  const start = asNumber(ui.startSeq)
  const end = asNumber(ui.endSeq)
  const anchor = asNumber(ui.anchorSeq)
  const total = asNumber(ui.total) ?? messages.length
  const range = start !== null && end !== null ? `#${start}–#${end}` : ''
  const copyText = messages
    .map((m) => {
      const head = `#${m.seq} [${roleLabel(m.role as MessageRole)}] ${timeText(m.timestamp)} (id: ${m.id})`
      return m.text ? `${head}\n${m.text}` : head
    })
    .join('\n\n')

  return (
    <div
      className="tool-msg-view"
      role="region"
      aria-label={t('读取历史消息')}>
      <div className="tool-msg-head">
        <span className="tool-msg-title">{t('读取历史消息')}</span>
        {range && (
          <span className="tool-msg-chip">
            {tpl('范围 $__range__', { range })}
          </span>
        )}
        {anchor !== null && (
          <span className="tool-msg-chip">
            {tpl('锚点 $__anchor__', { anchor: `#${anchor}` })}
          </span>
        )}
        <span className="tool-msg-summary">
          {tpl('会话共 $__count__ 条', { count: total })}
        </span>
        {messages.length > 0 && (
          <span className="tool-msg-actions">
            <button
              type="button"
              className="tool-msg-action"
              onClick={(e) => {
                e.stopPropagation()
                copySearchText(copyText)
              }}>
              {t('复制结果')}
            </button>
          </span>
        )}
      </div>

      {ui.clampedByBoundary === true && end !== null && (
        <div className="tool-msg-note">
          {tpl('窗口在 $__seq__ 处被截断（之后的消息已在上下文中）', {
            seq: `#${end}`,
          })}
        </div>
      )}

      {messages.length === 0 ? (
        <div className="tool-msg-empty">{t('暂无结果')}</div>
      ) : (
        <div className="tool-msg-list">
          {messages.map((m, i) => (
            <WindowMessage key={`${i}-${m.seq}-${m.id}`} m={m} />
          ))}
        </div>
      )}
    </div>
  )
}

class QueryMessagesMessage implements IToolCallMessage {
  getToolName(): string {
    return 'list_messages'
  }

  getToolLabel(type: string): string {
    return type === 'read_messages'
      ? t('读取历史消息')
      : t('列出历史消息')
  }

  getShortText(props: ToolMessageProps): React.ReactNode {
    try {
      const ui = props.message?.uiData as QueryUi | undefined
      if (!ui) {
        return t('查询历史消息')
      }
      const status = asString(ui.status)
      if (status && status !== 'success') {
        return <span className="tool-short-muted">{statusText(ui)}</span>
      }
      if (ui.mode === 'window') {
        const start = asNumber(ui.startSeq)
        const end = asNumber(ui.endSeq)
        if (start !== null && end !== null) {
          return (
            <span>
              {tpl('读取 $__range__', {
                range: `#${start}–#${end}`,
              })}
            </span>
          )
        }
        return <span className="tool-short-muted">{t('暂无结果')}</span>
      }
      const items = Array.isArray(ui.items) ? ui.items : []
      if (items.length === 0) {
        return <span className="tool-short-muted">{t('暂无结果')}</span>
      }
      const first = asNumber((items[0] as Record<string, unknown>)?.seq)
      const last = asNumber(
        (items[items.length - 1] as Record<string, unknown>)?.seq,
      )
      if (first === null || last === null) {
        return (
          <span>{tpl('共 $__count__ 项', { count: items.length })}</span>
        )
      }
      return (
        <span>
          {tpl('时序 $__range__（$__count__ 条）', {
            range: `#${first}–#${last}`,
            count: items.length,
          })}
        </span>
      )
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
    const ui = props.message?.uiData as QueryUi | undefined
    // 旧消息（无 uiData）：保持改造前的纯文本
    if (!ui) {
      return content ? <pre className="tool-plain-text">{content}</pre> : null
    }
    const status = asString(ui.status)
    if (status && status !== 'success') {
      return <StatusView ui={ui} />
    }
    return ui.mode === 'window' ? (
      <WindowView ui={ui} content={content} />
    ) : (
      <ListView ui={ui} content={content} />
    )
  }

  diyWrapper(): boolean {
    return true
  }
}

export default QueryMessagesMessage
