// M3 验收之一：`pickEntrySession` 的六条口径（docs/nsh-client/03 §7）+ 两条边界。
//
// 纯函数，不需要链路：这里验的是「打开 App 落到哪个会话」，与 UI 无关。

import { expect, test } from 'nsh/test'
import type { SessionSummaryDTO } from '../shared/remote/index'
import { pickEntrySession } from './session-entry'

function session(
  id: string,
  updatedAt: number,
  extra: Partial<SessionSummaryDTO> = {},
): SessionSummaryDTO {
  return { id, title: id, updatedAt, ...extra }
}

test('空列表 → 没有可进入的会话', () => {
  expect(pickEntrySession([])).toBeUndefined()
})

test('有会话在工作（更旧）→ 进它，而不是最近更新的那个', () => {
  const picked = pickEntrySession([
    session('working-old', 10, { working: true }),
    session('recent', 99),
  ])
  expect(picked?.id).toBe('working-old')
})

test('多个会话在工作 → 取 updatedAt 最大的那个', () => {
  const picked = pickEntrySession([
    session('a', 10, { working: true }),
    session('b', 30, { working: true }),
    session('c', 20),
  ])
  expect(picked?.id).toBe('b')
})

test('没有会话在工作 → 取 updatedAt 最大的那个', () => {
  const picked = pickEntrySession([session('old', 5), session('new', 50), session('mid', 30)])
  expect(picked?.id).toBe('new')
})

test('时间并列 → 取列表里靠前的（不引入第二套排序）', () => {
  const picked = pickEntrySession([session('first', 20), session('second', 20)])
  expect(picked?.id).toBe('first')
})

test('已有当前会话且仍在列表里 → 原样返回（重连不该换会话）', () => {
  const picked = pickEntrySession(
    [session('busy', 99, { working: true }), session('mine', 1)],
    'mine',
  )
  expect(picked?.id).toBe('mine')
})

test('已有当前会话但已被删掉 → 重新选（不让界面停在幽灵会话上）', () => {
  const picked = pickEntrySession([session('other', 10)], 'gone')
  expect(picked?.id).toBe('other')
})

test('updatedAt 缺失 / 非数（坏 DTO）→ 不抛错，也不让它抢走「最近」', () => {
  const broken = { id: 'broken', title: 'broken' } as unknown as SessionSummaryDTO
  const picked = pickEntrySession([broken, session('ok', 1)])
  expect(picked?.id).toBe('ok')
  // 全是坏值时退化为「列表第一个」，而不是 undefined
  expect(pickEntrySession([broken])?.id).toBe('broken')
})
