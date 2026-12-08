/** 消息气泡：Markdown / 图片 / tool calls / 底部操作栏（复制 / 编辑 / 删除） */
import { t, tpl } from '@/ui/i18n'
import { useRowToggleHold } from '@/ui/hooks/useRowToggleHold'
import { type Message } from '@/types'
import CopySvg from '@/ui/components/icons/CopySvg'
import EditSvg from '@/ui/components/icons/EditSvg'
import DeleteSvg from '@/ui/components/icons/DeleteSvg'
import MarkdownRenderer from './markdown-renderer'
import './message-bubble.scss'
import { showToast } from '@/ui/components/shared/Toast'
import { timeFormat, formatDuration } from '@/utils/time'
import { agentElapsedMsOf } from '@/utils/messageMeta'
import { memo, useLayoutEffect, useRef, useState } from 'react'
import CollapsedSvg from '@/ui/components/icons/CollapsedSvg'
import ThinkSvg from '@/ui/components/icons/ThinkSvg'
import { ToolCallMessage } from '../tool-call'
import { changeBrief } from '../todo/brief'
import SummaryMessage from './summary-message'
import { MessageBox } from '@/ui/components/shared/MessageBox'
import { settingsState } from '@/ui/store'
import { v4 } from '@/utils/uuid'
import { showImagePreview } from '@/ui/components/shared/ImagePreview'
import FileChip from '@/ui/components/shared/FileChip'
import SkillChip from '@/ui/components/shared/SkillChip'
import QuickInputSvg from '@/ui/components/icons/QuickInputSvg'
import { Observer } from 'mobx-react-lite'
import { openPath } from '@tauri-apps/plugin-opener'
import { getFileBlocks, getQuoteBlocks, getSkillBlocks, messageHasVisibleContent } from '@/utils/messageContent'
import { imageDisplaySrc } from '@/domain/files/attachment-src'
import QuoteChip from '@/ui/components/shared/QuoteChip'
import ContextMenu, {
  useContextMenu,
  type ContextMenuItem,
} from '@/ui/components/shared/ContextMenu'
import {
  fileMenuItems,
  imageMenuItems,
  textMenuItems,
} from '@/ui/components/shared/ContextMenu/menus'

interface Props {
  message: Message
  onEdit?: (message: string) => void
  onDelete?: (messageId: string) => void
  /** 右键摘要「转移到新对话」：以当前会话为模板新建会话并切过去；不传则不展示该项 */
  onTransferSummary?: (messageId: string) => void
  /** 引用该消息（仅「有正文」的可引用） */
  onQuote?: (quote: {
    messageId: string
    role: 'user' | 'assistant'
    text: string
  }) => void
  /** 点击引用 chip：跳转定位到被引用的原消息 */
  onQuoteJump?: (messageId: string) => void
  /** 与 message.toolCalls 一一对应的工具结果（未完成处为 undefined） */
  toolResults?: (Message | undefined)[]
  /**
   * 不渲染 message.toolCalls 的工具卡片。
   * ⚠️ 只在「卡片由别处统一渲染」时才传（工具组段首正文），否则同一批卡片会渲染两遍。
   */
  omitToolCalls?: boolean
  /**
   * 「按住滚动偏移」：行内展开 / 收起超长正文会改行高，列表的跟底补偿会把阅读位置甩到消息末尾。
   * 不传 = 不按住（单测 / 独立渲染气泡时不需要）。
   */
  onHoldScrollOffset?: () => void
}

/**
 * 气泡对外的事件回调。抽出来是为了让「别处托管渲染同一颗气泡」的地方直接复用签名。
 */
export type MessageBubbleHandlers = Pick<
  Props,
  'onEdit' | 'onDelete' | 'onTransferSummary' | 'onQuote' | 'onQuoteJump'
>

/**
 * 右键目标：同一气泡里有多类可右键对象，同一时刻只开一个菜单，故用 target 区分。
 */
type MenuTarget =
  | { kind: 'text' }
  | { kind: 'summary' }
  | { kind: 'reasoning' }
  | { kind: 'image'; src: string }
  | { kind: 'file'; path: string; isDir?: boolean }
  | { kind: 'skill'; path: string }

/**
 * 用户气泡正文的折叠线（视口倍数）：自然高度 > 70vh 才折叠，折叠后只留 40vh（高度在 scss）。
 * 折叠态量到的仍是全文高度（scrollHeight 含被裁掉的部分），所以阈值比较可以反复做。
 */
const COLLAPSE_TRIGGER_RATIO = 0.7

function MessageBubble({
  message,
  onEdit,
  onDelete,
  onTransferSummary,
  onQuote,
  onQuoteJump,
  toolResults,
  omitToolCalls,
  onHoldScrollOffset,
}: Props) {
  const mkdRef = useRef<HTMLDivElement | null>(null)
  /** 深度思考文本容器（右键「全选」要选在这上面） */
  const reasoningRef = useRef<HTMLDivElement | null>(null)
  /** 右键菜单：各类目标共用一套 */
  const menu = useContextMenu<MenuTarget>()

  const isUser = message.role === 'user'
  const isTool = message.role === 'tool'
  const isAssistant = message.role === 'assistant'
  const isFeedback = message.role === 'feedback'
  const isSummary = message.role === 'summary'
  // 崩溃/退出打断的回复（Rust `repair_tail` 写入）：保留已产出的正文，但要让用户知道
  // 这不是模型说完了，而是一次被截断的输出。
  //
  // `uiData.pending` 是同一件事的**未修复形态**：引擎每轮开始会先落一条未定稿占位，
  // 进程被杀后它会带着半截正文留在库里（节流落库，见 `persist_streaming_text`）。
  // 只要看到这个标记就按「已中断」展示 —— 不依赖后端修复是否已经跑过/是否成功。
  const interruptedPending = message.uiData?.pending === true
  const interrupted = interruptedPending || message.uiData?.interrupted === true
  if (isTool) return null

  function getContent(renderer = true): string {
    if (typeof message.content === 'string') {
      if (isAssistant && !renderer) {
        return (mkdRef.current?.innerText || message.content).trim()
      }
      return message.content.trim()
    }
    return message.content
      .filter((block) => block.type === 'text')
      .map((block) => ('text' in block ? block.text : ''))
      .join('')
      .trim()
  }

  function hasImages(): boolean {
    if (typeof message.content === 'string') return false
    return message.content.some((block) => block.type === 'image_url')
  }

  function getImages(): string[] {
    if (typeof message.content === 'string') return []
    return message.content
      .filter((block) => block.type === 'image_url')
      .map((block) => ('image_url' in block ? block.image_url.url : ''))
      // 库里存的是 `attachment://<hash>.<ext>`（图片已外置）：渲染前翻译成自定义协议 URL。
      // `data:` / `http(s)` 等原样返回，因此新发消息与历史消息走同一条渲染路径。
      .map((url) => imageDisplaySrc(url))
  }

  /** 文件附件（只存路径，点击用系统默认程序打开） */
  const files = getFileBlocks(message.content)
  /** 本条消息引用的历史消息正文 */
  const quotes = getQuoteBlocks(message.content)
  /** 本条消息携带的技能（SKILL.md 全文） */
  const skills = getSkillBlocks(message.content)

  function handleCopy() {
    const content = getContent(false)
    navigator.clipboard
      ?.writeText(content)
      .then(() => {
        showToast(t('已复制到剪贴板'))
      })
      .catch(() => {
        const textarea = document.createElement('textarea')
        textarea.value = content
        document.body.appendChild(textarea)
        textarea.select()
        document.execCommand('copy')
        document.body.removeChild(textarea)
      })
  }

  /** 删除：二次确认后删本条及后续（操作栏按钮与右键菜单共用） */
  async function confirmDeleteMessage() {
    const confirmed = await MessageBox.warn(
      t('删除消息'),
      t('确认删除该消息及后续所有消息？'),
    )
    if (confirmed) {
      onDelete?.(message.id)
    }
  }

  /** 深度思考「全选」：把选区铺满思考内容（随后即可复制） */
  function selectAllReasoning() {
    const el = reasoningRef.current
    if (!el) return
    const range = document.createRange()
    range.selectNodeContents(el)
    const selection = window.getSelection()
    selection?.removeAllRanges()
    selection?.addRange(range)
  }

  /** 按右键对象组装菜单项；正文菜单与底部操作栏同源，避免两个入口行为分叉 */
  function buildMenuItems(target: MenuTarget): ContextMenuItem[] {
    switch (target.kind) {
      case 'image':
        return imageMenuItems(target.src)
      case 'file':
        return fileMenuItems(target.path, { isDir: target.isDir })
      case 'skill':
        // 技能引用：打开 / 编辑器打开都指向 SKILL.md，另补一个目录入口
        return [
          ...fileMenuItems(`${target.path}/SKILL.md`),
          {
            key: 'open-skill-dir',
            label: t('打开技能目录'),
            divider: true,
            onClick: () => {
              openPath(target.path).catch(() => showToast(t('打开失败')))
            },
          },
        ]
      case 'reasoning':
        // 选区优先，无选区则复制整段思考内容；「全选」便于两步拿到全部
        return textMenuItems(() => message.reasoningContent || '', {
          selectAll: selectAllReasoning,
        })
      case 'summary': {
        // 摘要不是模型产出的一条对话，只留「复制 / 转移到新对话 / 删除」。
        // 删除 summary = 放弃这次压缩，其后的对话一并清掉。
        const items: ContextMenuItem[] = [
          ...textMenuItems(() => getContent(false)),
        ]
        if (onTransferSummary) {
          items.push({
            key: 'transfer-to-new-chat',
            label: t('转移到新对话'),
            onClick: () => onTransferSummary(message.id),
          })
        }
        items.push({
          key: 'delete',
          label: t('删除'),
          divider: true,
          danger: true,
          onClick: confirmDeleteMessage,
        })
        return items
      }
      default: {
        const items = textMenuItems(() => getContent(false))
        if (onQuote && showContent) {
          items.push({
            key: 'quote',
            label: t('引用'),
            onClick: () =>
              onQuote({
                messageId: message.id,
                role: isUser ? 'user' : 'assistant',
                text: getContent(false),
              }),
          })
        }
        items.push({
          key: 'edit',
          label: t('编辑'),
          onClick: () => {
            onEdit?.(getContent(false))
          },
        })
        items.push({
          key: 'delete',
          label: t('删除'),
          divider: true,
          danger: true,
          onClick: confirmDeleteMessage,
        })
        return items
      }
    }
  }

  // assistant 只有 tool_calls 且无任何可见内容 → 紧凑 tool-call 卡片。
  // 判据走共享的 messageHasVisibleContent：与列表行模型同源，漂移会「非文本内容被一起藏掉」。
  const hasVisibleContent = messageHasVisibleContent(message)
  const showAsToolCall =
    isAssistant && !!message.toolCalls?.length && !hasVisibleContent
  // tool 消息内容只是纯结果文本，用简洁方式展示
  const showContent = getContent()

  /** 本轮 agent 循环总耗时（仅正常跑完的那一轮才有；见 `utils/messageMeta.ts`） */
  const agentElapsedMs = isAssistant ? agentElapsedMsOf(message) : undefined

  // 界面上是否真的在流式：未定稿占位（进程已死）不能继续当作「正在输出」，否则
  // 底部操作栏/徽标永不出现，用户看到的是一个永远在闪的光标。
  const streamingUi = message.streaming === true && !interruptedPending

  // 是否显示底部操作栏（streaming 中和纯 toolcall/无内容不显示）
  const showActions = !streamingUi && !showAsToolCall && !isTool

  const [showReasoning, setShowReasoning] = useState(false)
  const isReasoningTime =
    streamingUi && message.reasoningContent && !message.content
  const hideToolCallThink = settingsState.value.hideToolCallThink

  const hideMessageBubble =
    isAssistant &&
    message.toolCalls &&
    message.toolCalls.length > 0 &&
    !hasVisibleContent &&
    hideToolCallThink

  // 超长正文折叠（只针对用户气泡）。折叠只影响展示 —— 复制 / 编辑 / 引用仍拿全文。
  const [contentOverflow, setContentOverflow] = useState(false)
  const [contentExpanded, setContentExpanded] = useState(false)
  const collapsible = isUser && !!showContent
  const contentCollapsed = collapsible && contentOverflow && !contentExpanded
  /** 气泡根节点：收起后要把顶拉回视野（见 useRowToggleHold） */
  const { anchorRef: bubbleRef, beforeToggle } = useRowToggleHold<HTMLDivElement>(
    contentExpanded,
    onHoldScrollOffset,
  )

  useLayoutEffect(() => {
    if (!collapsible || contentExpanded) return
    const el = mkdRef.current
    if (!el) return
    const measure = () => {
      const over = el.scrollHeight > window.innerHeight * COLLAPSE_TRIGGER_RATIO
      // 只在结论变化时落 state：ResizeObserver 会反复回调
      setContentOverflow((prev) => (prev === over ? prev : over))
    }
    measure()
    // 折叠后自身高度被 max-height 钉死，光盯自己收不到回调 → 连带盯住子元素
    const ro =
      typeof ResizeObserver === 'undefined'
        ? null
        : new ResizeObserver(() => measure())
    if (ro) {
      ro.observe(el)
      for (const child of Array.from(el.children)) ro.observe(child)
    }
    // 视口高度本身就是阈值，窗口缩放必须复量
    window.addEventListener('resize', measure)
    return () => {
      ro?.disconnect()
      window.removeEventListener('resize', measure)
    }
  }, [collapsible, contentExpanded, showContent])

  // 压缩摘要：正文可能极长，只渲染可点击的提示条，全文放弹窗。必须能右键（删除 summary 即放弃压缩）。
  if (isSummary) {
    return (
      <>
        <SummaryMessage
          message={message}
          onContextMenu={(e) => menu.openAt(e, { kind: 'summary' })}
        />
        {menu.state && (
          <ContextMenu
            position={menu.state.position}
            items={buildMenuItems(menu.state.target)}
            onClose={menu.close}
          />
        )}
      </>
    )
  }

  // 任务清单变更（feedback）：消息流只留一行，清单统一在标题栏浮层里看。
  // content 里仍是全量清单文本（给模型读），右键复制 / 删除照旧可用。
  if (isFeedback && message.uiData?.type === 'todo') {
    return (
      <div className="message-todo-notice">
        <span className="ico">✎</span>
        <span>
          {tpl('你更新了任务清单 · $__brief__', {
            brief: changeBrief(message.uiData.changes),
          })}
        </span>
      </div>
    )
  }

  // 后台服务结束（feedback）：正文是给模型的英文报告，界面按 uiData 用界面语言重建。
  if (isFeedback && message.uiData?.type === 'service') {
    const ui = message.uiData
    const name = String(ui.name ?? '')
    const text =
      ui.killed === true
        ? tpl('后台服务「$__name__」已被终止', { name })
        : ui.returnCode != null
          ? tpl('后台服务「$__name__」已结束（退出码 $__code__）', {
            name,
            code: String(ui.returnCode),
          })
          : tpl('后台服务「$__name__」已结束', { name })
    return (
      <div className="message-service-notice">
        <span className="ico">◼</span>
        <span>{text}</span>
      </div>
    )
  }

  // 反馈消息：居中系统通知样式
  if (isFeedback) {
    return (
      <div className="message-feedback">
        <div className="feedback-content">
          <MarkdownRenderer
            content={getContent()}
            isUser={false}
            streaming={false}
          />
        </div>
      </div>
    )
  }

  return (
    <>
      {!hideMessageBubble && (
        <div
          ref={bubbleRef}
          className={`message-bubble ${isUser ? 'user' : isTool ? 'tool' : 'assistant'} ${showAsToolCall ? 'toolcall-only' : ''}`}>
          <div
            className="message-body"
            onContextMenu={(e) => menu.openAt(e, { kind: 'text' })}>
            {(isAssistant || isUser) && (
              <>
                {message.reasoningContent && (
                  <div className={`reasoning-block`}>
                    {showContent && (
                      <div
                        className="reasoning-header"
                        onClick={() => {
                          if (isReasoningTime) return
                          setShowReasoning((v) => !v)
                        }}>
                        <ThinkSvg className="reasoning-icon"></ThinkSvg>
                        <span>
                          {showContent
                            ? t('思考过程')
                            : streamingUi
                              ? t('思考中...')
                              : t('思考过程')}
                        </span>
                        {message.reasoningElapsedMs !== undefined && (
                          <span className="reasoning-elapsed">
                            {formatDuration(message.reasoningElapsedMs)}
                          </span>
                        )}
                        {!isReasoningTime && (
                          <CollapsedSvg
                            className={`collapsed-icon ${showReasoning ? 'collapsed' : ''}`}
                          />
                        )}
                      </div>
                    )}
                    {(showReasoning ||
                      isReasoningTime ||
                      (!showContent &&
                        (!settingsState.value.hideToolCallThink ||
                          !message.toolCalls?.length))) && (
                        <div className={`reasoning-text`} ref={reasoningRef}
                          onContextMenu={(e) =>
                            menu.openAt(e, { kind: 'reasoning' })
                          }>
                          <div
                            className={`line ${isReasoningTime ? 'reasoning' : ''}`}></div>
                          <MarkdownRenderer
                            content={message.reasoningContent}
                            isUser={false}
                            streaming={message.streaming}
                            docId={`${message.id}:reasoning`}
                          />
                        </div>
                      )}
                  </div>
                )}
                <div className="message-content-wrapper">
                  {quotes.length > 0 && (
                    <div className="message-quotes">
                      {quotes.map((q) => (
                        <QuoteChip
                          key={q.messageId}
                          role={q.role}
                          text={q.text}
                          messageId={q.messageId}
                          onClick={
                            onQuoteJump
                              ? () => onQuoteJump(q.messageId)
                              : undefined
                          }
                        />
                      ))}
                    </div>
                  )}
                  {skills.length > 0 && (
                    <div className="message-skills">
                      {skills.map((s, i) => (
                        <SkillChip
                          key={`${i}-${s.name}`}
                          // 卡片形态：header 之外还能看到技能描述（最多三行）
                          variant="card"
                          name={s.name}
                          path={s.path}
                          description={s.description}
                          chars={s.content.length}
                          onContextMenu={
                            // 无目录就不给菜单（fileMenuItems 需要一个能用的绝对路径）
                            s.path
                              ? (e) =>
                                menu.openAt(e, { kind: 'skill', path: s.path! })
                              : undefined
                          }
                          onClick={
                            s.path
                              ? () => {
                                openPath(s.path!).catch(() => { })
                              }
                              : undefined
                          }
                        />
                      ))}
                    </div>
                  )}
                  {showContent && (
                    <div
                      className={`message-content${contentCollapsed ? ' is-collapsed' : ''}`}
                      ref={mkdRef}>
                      <MarkdownRenderer
                        content={showContent}
                        isUser={isUser}
                        streaming={message.streaming}
                        docId={message.id}
                      />
                    </div>
                  )}
                  {collapsible && contentOverflow && (
                    <button
                      className={`message-content-more${contentExpanded ? ' is-expanded' : ''}`}
                      onClick={() => {
                        // 行高会变：先按住当前偏移，否则跟底补偿会把阅读位置甩到末尾
                        beforeToggle(!contentExpanded)
                        setContentExpanded((v) => !v)
                      }}>
                      <span>{contentExpanded ? t('收起') : t('显示更多')}</span>
                      <CollapsedSvg className="more-icon" />
                    </button>
                  )}
                  {hasImages() && (
                    <div className="message-images">
                      {getImages().map((url, i) => (
                        <img
                          key={i}
                          src={url}
                          alt={`image-${i}`}
                          className="message-image"
                          onContextMenu={(e) =>
                            menu.openAt(e, { kind: 'image', src: url })
                          }
                          onClick={() =>
                            showImagePreview({
                              src: url,
                              previewSrcList: getImages(),
                            })
                          }
                        />
                      ))}
                    </div>
                  )}
                  {files.length > 0 && (
                    <div className="message-files">
                      {files.map((f) => (
                        <FileChip
                          key={f.path}
                          path={f.path}
                          name={f.name}
                          isDir={f.isDir}
                          size={f.size}
                          onContextMenu={(e) =>
                            menu.openAt(e, {
                              kind: 'file',
                              path: f.path,
                              isDir: f.isDir,
                            })
                          }
                          onClick={() => {
                            openPath(f.path).catch(() => { })
                          }}
                        />
                      ))}
                    </div>
                  )}
                  {showActions && (
                    <div className="message-actions">
                      {interrupted && (
                        <span
                          className="action-interrupted"
                          title={t(
                            '回复在生成过程中被中断（应用退出或崩溃），已保留当时的输出',
                          )}>
                          {t('已中断')}
                        </span>
                      )}
                      {agentElapsedMs ? (
                        <span
                          className="action-elapsed"
                          title={t('本轮 AI 回复总耗时')}>
                          {tpl('耗时 $__time__', {
                            time: formatDuration(agentElapsedMs),
                          })}
                        </span>
                      ) : null}
                      <span className="action-time">
                        {timeFormat(message.timestamp)}
                      </span>
                      <Observer>
                        {() => {
                          function handleSaveToQuickInput() {
                            const text = getContent(false)
                            if (!text) return
                            const templates =
                              settingsState.value.quickInputTemplates
                            settingsState.setValue('quickInputTemplates', [
                              ...templates,
                              { id: v4(), text },
                            ])
                            showToast(t('已保存到快捷方式'))
                          }
                          return (
                            <>
                              {isUser &&
                                !showContent.includes('\n') &&
                                showContent.length <= 50 &&
                                !settingsState.value.quickInputTemplates.some(
                                  (t) => t.text === showContent,
                                ) && (
                                  <button
                                    className="action-btn"
                                    onClick={handleSaveToQuickInput}
                                    title={t('保存到快捷方式')}>
                                    <QuickInputSvg />
                                  </button>
                                )}
                            </>
                          )
                        }}
                      </Observer>
                      <button
                        className="action-btn"
                        onClick={handleCopy}
                        title={t('复制')}>
                        <CopySvg />
                      </button>
                      <button
                        className="action-btn"
                        title={t('编辑')}
                        onClick={() => {
                          onEdit?.(getContent(false))
                        }}>
                        <EditSvg />
                      </button>
                      {!isTool && (
                        <button
                          className="action-btn action-delete"
                          title={t('删除')}
                          onClick={confirmDeleteMessage}>
                          <DeleteSvg />
                        </button>
                      )}
                    </div>
                  )}
                </div>
              </>
            )}
          </div>
        </div>
      )}
      {/* 工具卡片：omitToolCalls 时由工具组渲染，这里不重复输出 */}
      {!omitToolCalls &&
        !!message.toolCalls?.length &&
        message.toolCalls.map((tc, i) => (
          <ToolCallMessage
            key={tc.id}
            message={tc}
            result={toolResults?.[i]}
            onHoldScrollOffset={onHoldScrollOffset}
          />
        ))}
      {/* 右键菜单：各类目标共用一套（同一时刻只开一个） */}
      {menu.state && (
        <ContextMenu
          position={menu.state.position}
          items={buildMenuItems(menu.state.target)}
          onClose={menu.close}
        />
      )}
    </>
  )
}

export default memo(MessageBubble)
