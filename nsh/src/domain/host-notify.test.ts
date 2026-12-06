// 通知判据的边界：什么时候打扰、id 怎么造怎么解、正文怎么截。

import { expect, test } from 'nsh/test'
import {
  NOTIFY_PREVIEW_CHARS,
  approvalNotificationId,
  parseNotificationId,
  previewText,
  runNotificationId,
  shouldNotify,
} from './host-notify'

test('只在窗口不在前台时打扰（与桌面端 decide_remind 同口径）', () => {
  expect(shouldNotify({ focused: true })).toBe(false)
  expect(shouldNotify({ focused: false })).toBe(true)
})

test('通知 id 可造可解：run:<会话> / ask:<审批>，认不出的一律 null', () => {
  expect(runNotificationId('s1')).toBe('run:s1')
  expect(parseNotificationId('run:s1')).toEqual({ kind: 'run', key: 's1' })
  expect(approvalNotificationId('r1')).toBe('ask:r1')
  expect(parseNotificationId('ask:r1')).toEqual({ kind: 'ask', key: 'r1' })
  // 坏 id：空串 / 空 key / 不认识的种类 / 没有分隔符
  expect(parseNotificationId('')).toBe(null)
  expect(parseNotificationId('run:')).toBe(null)
  expect(parseNotificationId('other:1')).toBe(null)
  expect(parseNotificationId('nosep')).toBe(null)
})

test('预览：多行折一行、超长截断加省略号、空串留空', () => {
  expect(previewText('第一行\n第二行')).toBe('第一行 第二行')
  expect(previewText('   ')).toBe('')
  // 恰好在上限内不截（多一个字才截）：通知正文的「差一个字」不该改变形态
  expect(previewText('字'.repeat(NOTIFY_PREVIEW_CHARS)).endsWith('…')).toBe(false)
  const cut = previewText('字'.repeat(NOTIFY_PREVIEW_CHARS + 1))
  expect(cut.length).toBe(NOTIFY_PREVIEW_CHARS + 1)
  expect(cut.endsWith('…')).toBe(true)
})
