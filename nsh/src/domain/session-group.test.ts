// 侧栏分组与搜索的判据（边界都在这里钉住：改分档口径时这两条必须先说话）。

import { expect, test } from 'nsh/test'
import { bucketOf, filterSessions, groupSessions } from './session-group'

// 固定一个「今天」：2026-10-08 15:00 本地时间（用本地构造，测试不依赖时区）
const NOW = new Date(2026, 9, 8, 15, 0, 0).getTime()
const at = (day: number, hour = 12): number => new Date(2026, 9, day, hour, 0, 0).getTime()

test('按本地日历日分档：今天 / 昨天 / 最近 7 天 / 更早', () => {
  expect(bucketOf(at(8, 0), NOW)).toBe('today')
  expect(bucketOf(NOW, NOW)).toBe('today')
  // 昨天 23:59 与今天 00:00 分属两档（固定 24h 窗口会把它们混在一起）
  expect(bucketOf(at(7, 23), NOW)).toBe('yesterday')
  expect(bucketOf(at(7, 0), NOW)).toBe('yesterday')
  expect(bucketOf(at(6), NOW)).toBe('week')
  expect(bucketOf(at(2), NOW)).toBe('week')
  expect(bucketOf(at(1), NOW)).toBe('earlier')
})

test('分组保持组顺序与组内顺序，空组不出现', () => {
  const sessions = [
    { id: 'a', updatedAt: at(1) },
    { id: 'b', updatedAt: at(8, 9) },
    { id: 'c', updatedAt: at(8, 14) },
    { id: 'd', updatedAt: at(4) },
  ]
  const groups = groupSessions(sessions, NOW)

  expect(groups.map((group) => group.bucket)).toEqual(['today', 'week', 'earlier'])
  // 组内顺序就是传入顺序（调用方已经按更新时间降序）：b 在 c 前面
  expect(groups[0].sessions.map((session) => session.id)).toEqual(['b', 'c'])
  expect(groups[1].sessions.map((session) => session.id)).toEqual(['d'])
})

test('置顶的会话单独一组且排在最前（不进时间分组）', () => {
  const sessions = [
    { id: 'old', updatedAt: at(1), pinned: true },
    { id: 'new', updatedAt: at(8, 14) },
  ]
  const groups = groupSessions(sessions, NOW)

  expect(groups.map((group) => group.bucket)).toEqual(['pinned', 'today'])
  // 置顶与时间无关：一个月前的会话置顶后也在最上面
  expect(groups[0].sessions.map((session) => session.id)).toEqual(['old'])
})

test('归档的会话默认不出现（空查询也不出现）', () => {
  const sessions = [
    { id: 'a', title: '甲', updatedAt: NOW },
    { id: 'b', title: '乙', updatedAt: NOW, archived: true },
  ]

  expect(filterSessions(sessions, '').map((s) => s.id)).toEqual(['a'])
  expect(filterSessions(sessions, '乙').map((s) => s.id)).toEqual([])
  // 打开「显示已归档」后才回到搜索与列表里
  expect(filterSessions(sessions, '', { showArchived: true }).map((s) => s.id)).toEqual(['a', 'b'])
  expect(filterSessions(sessions, '乙', { showArchived: true }).map((s) => s.id)).toEqual(['b'])
})

test('搜索标题与工作目录，大小写不敏感；空查询等于不过滤', () => {
  const sessions = [
    { id: 'a', title: '修 DeepSeek 401', updatedAt: NOW, workspace: 'E:\\code\\virlen' },
    { id: 'b', title: '写文档', updatedAt: NOW, workspace: 'E:\\notes' },
    { id: 'c', title: '', updatedAt: NOW, workspace: null },
  ]

  expect(filterSessions(sessions, '').length).toBe(3)
  expect(filterSessions(sessions, '   ').length).toBe(3)
  expect(filterSessions(sessions, 'deepseek').map((s) => s.id)).toEqual(['a'])
  expect(filterSessions(sessions, '文档').map((s) => s.id)).toEqual(['b'])
  // 工作目录也参与匹配：用户常按「哪个项目」找会话
  expect(filterSessions(sessions, 'Virlen').map((s) => s.id)).toEqual(['a'])
  expect(filterSessions(sessions, '没有这个').length).toBe(0)
})
