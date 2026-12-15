/**
 * 排队消息条（AI 回复期间按 Enter 的输入，队列见 `ui/store/queuedMessageStore.ts`）：有内容才渲染。
 *
 * 点条目 = 取回输入框（出队、正文 / 附件回到输入框可再编辑）；✕ = 直接丢弃。只做展示与回调，
 * 恢复逻辑在父组件（它才拿得到 input 的 setValue / 附件 state）。
 */
import { observer } from 'mobx-react-lite'
import { t, tpl } from '@/ui/i18n'
import {
  getQueuedMessages,
  removeQueuedMessage,
} from '@/ui/store/queuedMessageStore'
import type { QueuedMessageItem } from '@/ui/store/queuedMessageStore'

/** 条目上附加的附件条数（正文以外的东西数一下，让用户知道这条不只是文字） */
function attachmentCount(item: QueuedMessageItem): number {
  return (
    (item.images?.length ?? 0) +
    (item.files?.length ?? 0) +
    (item.quotes?.length ?? 0) +
    (item.skills?.length ?? 0)
  )
}

export const QueueStrip = observer(function QueueStrip({
  sessionId,
  onRestore,
}: {
  sessionId?: string
  onRestore: (item: QueuedMessageItem) => void
}) {
  const items = sessionId ? getQueuedMessages(sessionId) : []
  if (!sessionId || items.length === 0) return null
  return (
    <div className="queue-strip">
      <div className="queue-strip-header">
        {tpl('排队 $__count__ 条 · 本轮结束后自动发送', { count: items.length })}
      </div>
      {items.map((item, index) => {
        const attach = attachmentCount(item)
        return (
          <div key={item.id} className="queue-strip-item">
            <button
              className="queue-strip-text"
              onClick={() => onRestore(item)}
              title={t('取回输入框')}
              type="button">
              <span className="queue-strip-index">{index + 1}</span>
              <span className="queue-strip-body">
                {item.content || t('（无文本）')}
              </span>
              {attach > 0 && (
                <span className="queue-strip-attach">+{attach}</span>
              )}
            </button>
            <button
              className="queue-strip-remove"
              onClick={() => removeQueuedMessage(sessionId, item.id)}
              title={t('移出队列')}
              type="button">
              ✕
            </button>
          </div>
        )
      })}
    </div>
  )
})

export default QueueStrip
