// copied from virlen-app/src/utils/time.ts @2026-10 — 一份快照，不随上游同步。
//
// 只搬 NSH 端要用的两条口径：`formatDuration`（耗时）与 `timeFormat`（消息/会话时间）。
// `formatCommitTime` 属 git 域（NSH 端一期没有 git），**故意没搬**。
// 语义要与桌面端一致时改这里后回看上游；纯展示差异（本期中文硬编码）是允许的分叉。

import { copy } from '../domain/copy'

/** 格式化耗时（如 850ms / 5.2s / 1m 05s），用于展示思考/工具执行耗时 */
export function formatDuration(ms: number): string {
  if (!Number.isFinite(ms) || ms < 0) return ''
  if (ms < 1000) return `${Math.round(ms)}ms`
  const seconds = ms / 1000
  if (seconds < 60) return `${seconds.toFixed(1)}s`
  const m = Math.floor(seconds / 60)
  const s = Math.round(seconds % 60)
  return `${m}m ${s}s`
}

/** 消息/会话列表的时间：刚刚 → N 分钟前 → N 小时前 → 昨天 → M/D H:mm → Y/M/D */
export function timeFormat(time: number): string {
  const nowDate = new Date()
  const now = nowDate.getTime()
  const date = new Date(time)
  const diff = now - time

  if (diff < 60 * 1000) return copy.justNow
  if (diff < 60 * 60 * 1000) {
    return copy.minutesAgo(Math.floor(diff / (60 * 1000)))
  }
  if (diff < 12 * 60 * 60 * 1000) {
    return copy.hoursAgo(Math.floor(diff / (60 * 60 * 1000)))
  }
  if (date.toDateString() === nowDate.toDateString()) {
    return copy.hoursAgo(Math.floor(diff / (60 * 60 * 1000)))
  }
  if (
    date.getFullYear() === nowDate.getFullYear() &&
    date.getMonth() === nowDate.getMonth() &&
    date.getDate() === nowDate.getDate() - 1
  ) {
    const minutes = date.getMinutes().toString().padStart(2, '0')
    return `${copy.yesterday} ${date.getHours()}:${minutes}`
  }
  const minutes = date.getMinutes().toString().padStart(2, '0')
  if (date.getFullYear() === nowDate.getFullYear()) {
    return `${date.getMonth() + 1}/${date.getDate()} ${date.getHours()}:${minutes}`
  }
  return `${date.getFullYear()}/${date.getMonth() + 1}/${date.getDate()}`
}
