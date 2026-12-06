// 「最近用过的目录」的判据：去重、排除当前会话、默认目录只出现一次、按使用顺序截断。

import { expect, test } from 'nsh/test'
import { recentWorkspaces } from './session-workspace'

test('按会话顺序去重：当前会话自己的目录不列，分隔符 / 大小写算同一个', () => {
  const sessions = [
    { id: 'a', workspace: 'E:\\code\\virlen\\' },
    { id: 'b', workspace: 'E:\\notes' },
    { id: 'c', workspace: 'e:/NOTES' },
    { id: 'd', workspace: null },
    { id: 'e', workspace: '   ' },
  ]
  const options = recentWorkspaces(sessions, {
    currentId: 'a',
    current: 'E:\\code\\virlen',
  })
  // a 是当前会话（按 id 与目录双重跳过）；c 与 b 是同一个目录（大小写 / 分隔符不同）
  // → 以先出现的写法为准
  expect(options.map((item) => item.path)).toEqual(['E:\\notes'])
  expect(options.every((item) => !item.isDefault)).toBe(true)

  // 不给 current 时只按 id 跳过当前会话（其他会话同目录的仍算一个不同的候选）
  const noCurrent = recentWorkspaces(sessions, { currentId: 'b' })
  expect(noCurrent.map((item) => item.path)).toEqual(['E:\\code\\virlen\\', 'e:/NOTES'])
})

test('端级默认目录单独一项、标 isDefault，且不与「用过」重复', () => {
  const sessions = [{ id: 'a', workspace: 'E:/code/virlen' }]
  const options = recentWorkspaces(sessions, { fallback: 'E:\\code\\virlen\\' })
  // 默认与列表里那个是同一个目录 → 只留默认那一项（标默认，不重复）
  expect(options.length).toBe(1)
  expect(options[0].isDefault).toBe(true)

  const mixed = recentWorkspaces(sessions, { fallback: 'E:\\other' })
  expect(mixed.map((item) => item.isDefault)).toEqual([true, false])
  expect(mixed[0].path).toBe('E:\\other')
})

test('没有默认目录也能列；超过 limit 就截断（列表是「最近几个」，不是全部）', () => {
  const sessions = Array.from({ length: 9 }, (_, index) => ({
    id: `s${index}`,
    workspace: `E:\\proj${index}`,
  }))
  expect(recentWorkspaces(sessions, { fallback: '' }).length).toBe(6)
  expect(recentWorkspaces(sessions, { limit: 2 }).length).toBe(2)
  expect(recentWorkspaces([], { fallback: '' })).toEqual([])
})
