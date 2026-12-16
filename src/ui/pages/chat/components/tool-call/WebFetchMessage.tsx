/**
 * WebFetchMessage — web_fetch（网页抓取）的消息展示。
 *
 * 折叠态一行：`METHOD url` + 状态码；
 * 展开态一张卡片：请求地址 / 状态码 / 类型 / 字符数（元信息）+ 抓到的**正文**：
 *  - `uiData.format === 'markdown'`（HTML 已转成 Markdown）→ Markdown 渲染（与聊天同一套渲染器）；
 *  - 其余（JSON / 纯文本 / htmlToMd=false）→ 等宽 `<pre>` 原文，保留换行；
 *  - 旧消息（`uiData` 没有 `body`，只有 `content` 的纯英文原句）→ 回落 `content` 原文。
 *
 * ⚠️ 正文是**不可信外部文本**：Markdown 走 `MarkdownRenderer`（内部 rehype-sanitize 白名单），
 * 纯文本一律字符串插值进 `<pre>`，绝不 `dangerouslySetInnerHTML`。
 */
import { t, tpl } from '@/ui/i18n'
import { showToast } from '@/ui/components/shared/Toast'
import { MessageBox } from '@/ui/components/shared/MessageBox'
import CopySvg from '@/ui/components/icons/CopySvg'
import { useAutoCenter } from '@/ui/hooks/useAutoCenter'
import { openUrl } from '@tauri-apps/plugin-opener'
import MarkdownRenderer from '../message/markdown-renderer'
import { IToolCallMessage, ToolMessageProps } from './IToolCallMessage'
import { FailureBody } from './failure-text'

/** `uiData`（成功侧；字段见 Rust `web/web_fetch.rs::WebFetch::present`） */
interface WebFetchUi {
  url?: string
  method?: string
  status?: number
  contentType?: string
  /** 正文格式：`markdown`（HTML 已转换）/ `text`（JSON、纯文本、禁 htmlToMd 时的 HTML） */
  format?: string
  totalChars?: number
  truncated?: boolean
  /** 抓到的正文（可能已截断，截断时带一句提示） */
  body?: string
}

const asString = (v: unknown): string => (typeof v === 'string' ? v : '')
const asNumber = (v: unknown): number | null =>
  typeof v === 'number' && Number.isFinite(v) ? v : null

/** 复制正文（clipboard 不可用时退到 execCommand，与 ParseDocumentMessage 同款） */
function copyText(text: string) {
  navigator.clipboard
    ?.writeText(text)
    .then(() => showToast(t('已复制到剪贴板')))
    .catch(() => {
      const textarea = document.createElement('textarea')
      textarea.value = text
      document.body.appendChild(textarea)
      textarea.select()
      document.execCommand('copy')
      document.body.removeChild(textarea)
    })
}

/** 外部浏览器打开（先确认，与旧卡片同一口径） */
async function openExternal(url: string) {
  const flag = await MessageBox.propt(
    t('外部浏览器打开'),
    tpl('是否打开网站 $__url__?', { url }),
  )
  if (!flag) return
  openUrl(url).catch(() => showToast(t('打开失败')))
}

/** 状态码语义色（2xx 绿 / 4xx·5xx 红 / 3xx 和其余用中性色） */
function statusClass(status: number | null): string {
  if (status == null) return ''
  if (status >= 200 && status < 300) return 'is-ok'
  if (status >= 400) return 'is-error'
  return ''
}

/** 元信息徽标行：状态码 / Content-Type / 字符数 / 截断提示 */
function MetaBadges({
  ui,
  body,
  status,
}: {
  ui: WebFetchUi
  body: string
  status: number | null
}) {
  const contentType = asString(ui.contentType)
  const total = asNumber(ui.totalChars) ?? body.length
  return (
    <div className="web-fetch-badges">
      {status != null && (
        <span
          className={
            [
              'web-fetch-badge',
              'web-fetch-status',
              statusClass(status) === 'is-ok' ? 'is-ok' : '',
              statusClass(status) === 'is-error' ? 'is-error' : '',
            ]
              .filter(Boolean)
              .join(' ')
          }>
          {status}
        </span>
      )}
      {contentType && (
        <span className="web-fetch-badge" title={contentType}>
          {contentType.split(';')[0].trim()}
        </span>
      )}
      {total > 0 && (
        <span className="web-fetch-badge">
          {tpl('$__count__ 字符', { count: total })}
        </span>
      )}
      {ui.truncated === true && (
        <span className="web-fetch-badge is-warn">✂️ {t('已截断')}</span>
      )}
    </div>
  )
}

/**
 * 展开视图根组件：只承载需要 hook 的渲染（autoCenter 只能在顶层无条件调用），
 * 挂载本身等价于一次用户手势（折叠时 getExpandView 返回 null）。
 */
function WebFetchView({
  url,
  ui,
  body,
  format,
}: {
  url: string
  ui: WebFetchUi
  body: string
  format: 'markdown' | 'text'
}) {
  const rootRef = useAutoCenter()
  const status = asNumber(ui.status)
  const method = asString(ui.method) || 'GET'

  const isMarkdown = format === 'markdown' && body.trim() !== ''
  return (
    <div className="web-fetch-view" ref={rootRef}>
      <div className="web-fetch-head">
        <span className="web-fetch-method">{method}</span>
        <span
          className="web-fetch-url"
          title={url}
          role="button"
          tabIndex={0}
          onClick={(e) => {
            e.stopPropagation()
            void openExternal(url)
          }}
          onKeyDown={(e) => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault()
              e.stopPropagation()
              void openExternal(url)
            }
          }}>
          {url}
        </span>
        <span className="web-fetch-head-actions">
          {!!body && (
            <button
              className="web-fetch-icon-btn"
              title={t('复制正文')}
              aria-label={t('复制正文')}
              onClick={(e) => {
                // 卡片外层（工具调用行）点了会折叠，按钮上的点击必须拦下来
                e.stopPropagation()
                copyText(body)
              }}>
              <CopySvg fill="currentColor" />
            </button>
          )}
        </span>
      </div>

      <MetaBadges ui={ui} body={body} status={status} />

      {isMarkdown ? (
        <div className="web-fetch-md">
          <MarkdownRenderer content={body} />
        </div>
      ) : body ? (
        <pre className="web-fetch-text">{body}</pre>
      ) : (
        <div className="web-fetch-empty">{t('响应体为空')}</div>
      )}
    </div>
  )
}

class WebFetchMessage implements IToolCallMessage {
  getToolName(): string {
    return 'web_fetch'
  }

  getToolLabel(): string {
    return t('网络请求')
  }

  getShortText(props: ToolMessageProps): string | React.ReactNode {
    try {
      const { url, method = 'GET' } = props.useContent.input as any
      const ui = props.message?.uiData as WebFetchUi | undefined
      const status = asNumber(ui?.status)
      return (
        <div className="tool-short-row">
          <span className="tool-short-em">{`${method} ${url}`}</span>
          {status != null && (
            <span
              className={status >= 400 ? 'tool-short-muted tool-short-danger' : 'tool-short-muted'}>
              {status}
            </span>
          )}
        </div>
      )
    } catch {
      return t('解析异常')
    }
  }

  getExpandView(props: ToolMessageProps): React.ReactNode {
    // `diyWrapper()` 为 true：外层不判 `expand`，必须自己早退（否则折叠时也会整卡渲染）
    if (!props.expand) return null
    if (props.message?.isError) {
      return (
        <FailureBody
          ui={props.message.uiData}
          content={props.message.content}
        />
      )
    }

    const input = (props.useContent?.input ?? {}) as Record<string, unknown>
    const ui = (props.message?.uiData ?? {}) as WebFetchUi
    const url = asString(ui.url) || asString(input.url)
    const content = asString(props.message?.content)

    // 结果还没回来：占位（避免展开后一片空白）
    if (!props.message) {
      return (
        <div className="web-fetch-view">
          <div className="web-fetch-pending">{t('请求中…')}</div>
        </div>
      )
    }

    // 正文：新消息走 `uiData.body`；旧消息（无 body 字段）回落 `content`
    const body = asString(ui.body) || content
    // 格式：只有明确标了 markdown 才按 Markdown 渲染（旧消息一律原文）
    const format: 'markdown' | 'text' = ui.format === 'markdown' ? 'markdown' : 'text'

    return <WebFetchView url={url} ui={ui} body={body} format={format} />
  }

  diyWrapper(): boolean {
    // 自绘卡片（头部 / 边框 / 宽度上限），不使用 .tool-call-expand-view 的 fit-content 包裹
    return true
  }
}

export default WebFetchMessage
