// 一个会话「怎么显示」—— 展示口径的唯一一份（列表行与会话页抬头共用）。
//
// 时间不在这里：直接用 `copied/time.ts` 的 `timeFormat` —— 桌面端会话列表用的就是它
// （`src/ui/pages/chat/components/sidebar/index.tsx` 的 `{timeFormat(session.updatedAt)}`），
// 再写一份「今天→HH:mm」的格式只会让同一个 updatedAt 在两处显示成两种样子
// （计划里原本叫 `domain/format-time.ts`，落地时并到这里，见 docs/nsh-client/03 §9.2）。

import type { SessionSummaryDTO } from '../shared/remote/index'
import { copy } from './copy'

/**
 * 标题（空串 / 全空白 → 「未命名会话」）。
 *
 * 电脑侧允许空标题（新会话还没起名），直接渲染就是一行空白 —— 用户看到的是「列表坏了」，
 * 而不是「这个会话没名字」。
 */
export function sessionTitle(session: Pick<SessionSummaryDTO, 'title'>): string {
  const title = session.title.trim()
  return title || copy.untitledSession
}
