// 上线后「该进哪一个会话」—— 纯函数，口径逐条对齐 `virlen-mobile/src/lib/session-entry.ts`。
//
// 两条优先级：
// 1. 有会话正在工作（`working === true`，电脑侧权威）→ 取其中 `updatedAt` 最大的 ——
//    用户上一个动作多半就是它，回来第一眼要看它的进展；
// 2. 否则取 `updatedAt` 最大的。
//
// ⚠️ **置顶绝不参与这个选择**。列表顺序是「置顶优先 → `updatedAt` 倒序」，于是 `sessions[0]`
// 往往是**置顶的老会话**，拿它当默认入口就变成「每次打开都去一个几天没动的会话」。
// 置顶的意思是「别让它被淹没」，不是「每次进来都回到它」。
//
// ⚠️ **已有当前会话时不切**：链路抖动 / 重连后的重新挂载都会再调一次本函数，
// 它必须把「用户正看的那个」原样还回去，否则重连一次就换一个会话。

import type { SessionSummaryDTO } from '../shared/remote/index'

/**
 * @param currentId 正在看的会话（可为空）。它仍在列表里时原样返回它。
 * @returns 没有可进入的会话时 `undefined`（调用方停在「无会话」空态）。
 */
export function pickEntrySession(
  sessions: readonly SessionSummaryDTO[],
  currentId?: string | null,
): SessionSummaryDTO | undefined {
  if (currentId) {
    const current = sessions.find((session) => session.id === currentId)
    if (current) return current
  }
  return mostRecent(sessions.filter((session) => session.working === true)) ?? mostRecent(sessions)
}

/**
 * `updatedAt` 最大的那个（并列取先出现的；空数组 → `undefined`）。
 *
 * 严格大于即「不替换」，所以并列时保持列表顺序 —— 电脑侧的顺序本身带语义，
 * 兜底路径不该引入第二套排序。`updatedAt` 缺失 / 非数按 `-Infinity` 处理，
 * 不会因为一条坏 DTO 就抛错（也不许它抢走「最近」）。
 */
function mostRecent(sessions: readonly SessionSummaryDTO[]): SessionSummaryDTO | undefined {
  let best: SessionSummaryDTO | undefined
  for (const session of sessions) {
    if (!best || timeOf(session) > timeOf(best)) best = session
  }
  return best
}

function timeOf(session: SessionSummaryDTO): number {
  return Number.isFinite(session.updatedAt) ? session.updatedAt : Number.NEGATIVE_INFINITY
}
