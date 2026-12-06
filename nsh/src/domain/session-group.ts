// 侧栏的分组与过滤（纯函数，不碰信号）：今天 / 昨天 / 最近 7 天 / 更早 + 标题与工作目录搜索。
//
// 判据用**本地日历日**而不是固定毫秒窗口：固定 24h 会把「今天凌晨」划进昨天，与桌面端
// （按 `toDateString()` 分组）的口径不一致，用户看到的是「刚聊过的会话跑到昨天去了」。

export type SessionBucket = 'today' | 'yesterday' | 'week' | 'earlier'

/** 分组顺序与展示顺序是同一个数组：改这里就是改侧栏的从上到下。 */
export const SESSION_BUCKETS: readonly SessionBucket[] = ['today', 'yesterday', 'week', 'earlier']

export interface SessionGroup<T> {
  bucket: SessionBucket
  sessions: T[]
}

/** 分组只需要这两个字段：不绑到 `HostSession` 上，用例才能喂最少的形状。 */
interface Groupable {
  title?: string
  updatedAt: number
  workspace?: string | null
}

const DAY = 24 * 60 * 60 * 1000

function startOfDay(ms: number): number {
  const date = new Date(ms)
  date.setHours(0, 0, 0, 0)
  return date.getTime()
}

export function bucketOf(updatedAt: number, now: number): SessionBucket {
  const today = startOfDay(now)
  const day = startOfDay(updatedAt)
  if (day >= today) return 'today'
  if (day >= today - DAY) return 'yesterday'
  // 「最近 7 天」含昨天之前的那 6 天：今天 + 昨天 + 这 6 天 = 一周
  if (day >= today - 6 * DAY) return 'week'
  return 'earlier'
}

/** 分组：空组不出现（侧栏不该有一串没有行的标题），组内保持传入顺序（调用方已按更新时间降序）。 */
export function groupSessions<T extends Groupable>(
  sessions: readonly T[],
  now: number,
): SessionGroup<T>[] {
  const buckets = new Map<SessionBucket, T[]>(SESSION_BUCKETS.map((bucket) => [bucket, []]))
  for (const session of sessions) {
    buckets.get(bucketOf(session.updatedAt, now))!.push(session)
  }
  return SESSION_BUCKETS.map((bucket) => ({ bucket, sessions: buckets.get(bucket)! })).filter(
    (group) => group.sessions.length > 0,
  )
}

/** 搜索：标题 + 工作目录，大小写不敏感（英文模型名 / 路径会混大小写，中文本来就无大小写）。 */
export function filterSessions<T extends Groupable>(
  sessions: readonly T[],
  query: string,
): T[] {
  const needle = query.trim().toLowerCase()
  if (!needle) return [...sessions]
  return sessions.filter((session) =>
    `${session.title ?? ''}\n${session.workspace ?? ''}`.toLowerCase().includes(needle),
  )
}
