// M4 验收之三：窗口运算（去重 / 插入位置 / 两阶段补细节）。
//
// 这三件事的错法全是静默的：同 id 两条会让列表 key 冲突；前插落到尾部会让历史跑到最新消息
// 后面；补细节整窗换引用会让列表白重建。纯函数直接验，不必起链路。

import { expect, test } from 'nsh/test'
import type { MessageDTO } from '../shared/remote/index'
import { dedupeMessages, insertionIndexFor, mergeDetails, needsDetail } from './message-window'

function msg(partial: Partial<MessageDTO> & { id: string }): MessageDTO {
  return { role: 'assistant', text: '', createdAt: 0, ...partial }
}

test('去重：保留首次出现的那一条与它的位置', () => {
  const list = [msg({ id: 'a', text: '第一份' }), msg({ id: 'b' }), msg({ id: 'a', text: '第二份' })]
  const kept = dedupeMessages(list)
  expect(kept.length).toBe(2)
  expect(kept[0].text).toBe('第一份')
  expect(kept.map((m) => m.id)).toEqual(['a', 'b'])
})

test('去重：无重复时原样返回入参（渲染路径上每帧都跑，换引用会白重建）', () => {
  const list = [msg({ id: 'a' }), msg({ id: 'b' })]
  expect(dedupeMessages(list)).toBe(list)
})

test('插入位置：按 createdAt 插到第一条更新的之前（否则前插会落到尾部）', () => {
  const window = [msg({ id: 'b', createdAt: 200 }), msg({ id: 'c', createdAt: 300 })]
  expect(insertionIndexFor(window, { createdAt: 100 })).toBe(0)
  expect(insertionIndexFor(window, { createdAt: 250 })).toBe(1)
  expect(insertionIndexFor(window, { createdAt: 400 })).toBe(2)
  // 时间戳相同 → 插到它们之后（同批消息的相对顺序保持稳定）
  expect(insertionIndexFor(window, { createdAt: 200 })).toBe(1)
})

test('补细节的判据：deferred / 正文 / 入参有变化才替换', () => {
  const local = msg({ id: 'a', text: '' })
  expect(needsDetail(local, msg({ id: 'a', text: '' }))).toBe(false)
  expect(needsDetail(local, msg({ id: 'a', text: '完整输出' }))).toBe(true)
  expect(needsDetail(local, msg({ id: 'a', text: '', deferred: true }))).toBe(true)
  expect(
    needsDetail(local, msg({ id: 'a', text: '', toolArgsFull: '{\n  "path": "a"\n}' })),
  ).toBe(true)
  expect(needsDetail(msg({ id: 'a', text: 'x', detail: 'omitted' }), msg({ id: 'a', text: 'x' }))).toBe(
    true,
  )
})

test('补细节：只覆盖已存在的同 id 条目，不新增不删除', () => {
  const local = [msg({ id: 'a', text: '' }), msg({ id: 'b', text: '本地的 b' })]
  const full = [
    msg({ id: 'a', text: '完整输出', toolArgsFull: '{"path":"a"}' }),
    msg({ id: 'c', text: '窗口外的新消息' }),
  ]
  const merged = mergeDetails(local, full)
  expect(merged.changed).toBe(true)
  expect(merged.messages.map((m) => m.id)).toEqual(['a', 'b'])
  expect(merged.messages[0].text).toBe('完整输出')
  expect(merged.messages[0].toolArgsFull).toBe('{"path":"a"}')
  // 本地已有内容不被「尾部窗口」抹掉
  expect(merged.messages[1].text).toBe('本地的 b')
})

test('补细节：没有实质变化时原样返回（不触发重渲染）', () => {
  const local = [msg({ id: 'a', text: '一样的' })]
  const merged = mergeDetails(local, [msg({ id: 'a', text: '一样的' })])
  expect(merged.changed).toBe(false)
  expect(merged.messages).toBe(local)
})
