/**
 * 会话行 / 折叠分组头上「只读运行时状态」的几枚小标记：新回复红点、待处理提问图标。
 *
 * ⚠️ 为什么必须各自 observer（2026-10 回归缺陷）：这些标记由 `renderSession` 画，
 * 而 `renderSession` 是在**分组组件**（非 observer）的渲染里被调用的 —— `ChatSidebar` 的
 * MobX 追踪在它自己的 render 返回时就结束了，在里面读 `hasNewReply` / `paused` 谁都不订阅。
 * 表现：AI 在别的会话跑完、窗口最小化或不在前台 → 回来时红点不亮，**动一下界面（凑巧触发
 * 重绘）才冒出来**。同 `SessionStatusFlag` 的坑（见 `sidebar/index.tsx`）。
 */
import { observer } from 'mobx-react-lite'
import { t } from '@/ui/i18n'
import { chatState } from '@/ui/store/chatState'
import { getSessionRuntime } from '@/ui/store/sessionRuntimeStore'

/** 非当前会话有新回复 → 会话行左侧红点 */
export const SessionNewReplyDot = observer(function SessionNewReplyDot({
  sessionId,
}: {
  sessionId: string
}) {
  // 当前会话正看着它，不算「新」（切走前那次激活已清过一次，这里只是兜底）
  if (chatState.value.currentSessionId === sessionId) return null
  if (!getSessionRuntime(sessionId).hasNewReply) return null
  return <span className="new-reply-dot" title={t('有新的回复')} />
})

/** 折叠分组头：组内任一会话有新回复（展开时每行自己会说话） */
export const GroupNewReplyDot = observer(function GroupNewReplyDot({
  sessionIds,
}: {
  sessionIds: string[]
}) {
  if (!sessionIds.some((id) => getSessionRuntime(id).hasNewReply)) return null
  return <span className="new-reply-dot" title={t('有新的回复')} />
})

/** 该会话停在一个待处理的提问上（run 还活着，等用户回答） */
export const SessionPausedMark = observer(function SessionPausedMark({
  sessionId,
}: {
  sessionId: string
}) {
  if (!getSessionRuntime(sessionId).paused) return null
  return (
    <span className="shelved-indicator" title={t('有待处理的提问')}>
      <svg className="icon" viewBox="0 0 1024 1024" version="1.1" xmlns="http://www.w3.org/2000/svg" width="200" height="200"><path d="M885.333333 85.333333H138.666667a53.393333 53.393333 0 0 0-53.333334 53.333334v746.666666a53.393333 53.393333 0 0 0 53.333334 53.333334h746.666666a53.393333 53.393333 0 0 0 53.333334-53.333334V138.666667a53.393333 53.393333 0 0 0-53.333334-53.333334z m-458.666666 618.666667a21.333333 21.333333 0 0 1-42.666667 0V320a21.333333 21.333333 0 0 1 42.666667 0z m213.333333 0a21.333333 21.333333 0 0 1-42.666667 0V320a21.333333 21.333333 0 0 1 42.666667 0z" fill="var(--accent-color)"></path></svg>
    </span>
  )
})
