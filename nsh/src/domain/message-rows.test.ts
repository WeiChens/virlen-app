// M4 验收之二：行拼装与工具卡片的显示口径（docs/nsh-client/04 §7-6/7）。
//
// 行模型是纯函数，于是「连续工具调用合成一组」「空正文不占行」「省略 ≠ 没有输出」
// 这些判据不用起界面就能钉住 —— 它们在真机上的错法都是「界面看起来不对，但没有任何报错」。

import { expect, test } from 'nsh/test'
import type { MessageDTO } from '../shared/remote/index'
import {
  buildRows,
  countLines,
  rendersNothing,
  systemLabel,
  tailSignature,
  toolGroupView,
  toolView,
} from './message-rows'

function msg(partial: Partial<MessageDTO> & { id: string; role: MessageDTO['role'] }): MessageDTO {
  return { text: '', createdAt: 0, ...partial }
}

function tool(id: string, partial: Partial<MessageDTO> = {}): MessageDTO {
  return msg({ id, role: 'tool', toolName: 'read_file', toolArgs: 'src/a.ts', ...partial })
}

test('空列表 → 没有行', () => {
  expect(buildRows([]).length).toBe(0)
})

test('两条连续工具调用合成一组，中间的空 assistant 不打断（真机上这是常态）', () => {
  const rows = buildRows([
    msg({ id: 'a', role: 'assistant', text: '' }),
    tool('t1'),
    msg({ id: 'a2', role: 'assistant', text: '' }),
    tool('t2'),
    msg({ id: 'u', role: 'user', text: '继续' }),
  ])
  expect(rows.length).toBe(2)
  expect(rows[0].kind).toBe('tools')
  expect(rows[0].kind === 'tools' ? rows[0].messages.length : 0).toBe(2)
  expect(rows[1].kind === 'message' ? rows[1].message.id : '').toBe('u')
})

test('只有一条工具调用时独立成行（不成组）', () => {
  const rows = buildRows([tool('t1')])
  expect(rows.length).toBe(1)
  expect(rows[0].kind).toBe('message')
})

test('有正文的 assistant 截断工具段', () => {
  const rows = buildRows([
    tool('t1'),
    msg({ id: 'a', role: 'assistant', text: '我读完了' }),
    tool('t2'),
    tool('t3'),
  ])
  expect(rows.map((row) => row.kind)).toEqual(['message', 'message', 'tools'])
})

test('空正文用户消息不占行；带引用的空正文要保留', () => {
  expect(rendersNothing(msg({ id: 'u', role: 'user', text: '   ' }))).toBe(true)
  const withQuote = msg({
    id: 'u2',
    role: 'user',
    text: '',
    quotes: [{ messageId: 'm0', role: 'assistant', text: '被引用的回答' }],
  })
  expect(rendersNothing(withQuote)).toBe(false)
  expect(buildRows([withQuote]).length).toBe(1)
})

test('系统消息（压缩摘要）永远占行', () => {
  const rows = buildRows([msg({ id: 's', role: 'system', text: '[上下文摘要] 前面聊了 A 与 B' })])
  expect(rows.length).toBe(1)
})

test('尾部签名：前插不变，往末尾的组里并进一条会变', () => {
  const members = [tool('t1'), tool('t2')]
  const before = buildRows(members)
  expect(tailSignature(before)).toBe('tools:t1#2')

  // 往末尾那个组里再加一条成员：key 不变、组变大 → 签名必须变（否则界面不跟随落底）
  const after = buildRows([...members, tool('t3')])
  expect(tailSignature(after) !== tailSignature(before)).toBe(true)

  // 前插（加载更早的消息）：尾部签名不变
  const older = buildRows([msg({ id: 'old', role: 'user', text: '很早以前' }), ...members])
  expect(tailSignature(older)).toBe(tailSignature(before))
})

test('工具卡片：有正文时报规模，正文为空且被省略时报「已省略」（不是「没有输出」）', () => {
  const withBody = toolView(tool('t1', { text: 'a\nb\nc\n' }))
  expect(withBody.size).toBe('3 行')
  expect(withBody.meta).toBe('3 行 · 6 字符')

  const omitted = toolView(tool('t2', { text: '', detail: 'omitted' }))
  expect(omitted.omitted).toBe(true)
  expect(omitted.size).toBe('输出已省略')
  expect(omitted.meta).toBe('')

  const empty = toolView(tool('t3', { text: '' }))
  expect(empty.omitted).toBe(false)
  expect(empty.size).toBe('')
})

test('工具卡片：deferred 与 omitted 是两种事实；成败只看 isError', () => {
  const deferred = toolView(tool('t1', { text: '', deferred: true }))
  expect(deferred.deferred).toBe(true)
  expect(deferred.omitted).toBe(false)

  expect(toolView(tool('t2', { text: 'ok' })).status).toBe('ok')
  expect(toolView(tool('t3', { text: '报错回显', isError: true })).status).toBe('error')
})

test('工具卡片：名字 / 入参拿不到时为 null（不猜）', () => {
  const view = toolView(msg({ id: 't', role: 'tool', text: 'x' }))
  expect(view.name).toBeNull()
  expect(view.args).toBeNull()
  expect(view.argsFull).toBeNull()
})

test('工具组：计数与总行数；全被省略时报「已省略」', () => {
  const group = toolGroupView([tool('t1', { text: 'a\nb' }), tool('t2', { text: 'c' })])
  expect(group.label).toBe('2 次工具调用')
  expect(group.size).toBe('共 3 行')
  expect(group.omitted).toBe(false)

  const omitted = toolGroupView([tool('t1', { text: '', detail: 'omitted' })])
  expect(omitted.size).toBe('输出已省略')
})

test('工具组：工具名预览去重保序，多于三个给省略号', () => {
  const named = (id: string, name: string): MessageDTO => ({ ...tool(id, { text: '' }), toolName: name })
  // 同名的重复调用只算一个（read_file × 3 不该列三遍）
  expect(toolGroupView([named('a', 'read_file'), named('b', 'read_file')]).names).toBe('read_file')
  // 按首次出现顺序
  expect(toolGroupView([named('a', 'grep'), named('b', 'read_file')]).names).toBe('grep · read_file')
  // 多于三个：只给前三个 + 省略号
  const many = toolGroupView([
    named('a', 'grep'),
    named('b', 'read_file'),
    named('c', 'edit_file'),
    named('d', 'execute_command'),
  ])
  expect(many.names).toBe('grep · read_file · edit_file …')
  // 名字拿不到时是空串（不编一个名字）
  expect(toolGroupView([msg({ id: 't1', role: 'tool', text: 'x' })]).names).toBe('')
})

test('系统消息：拆 [标签] 前缀；没有前缀就退化为「系统消息」', () => {
  const labelled = systemLabel({ text: '[上下文摘要] 前面聊了 A 与 B' })
  expect(labelled.tag).toBe('上下文摘要')
  expect(labelled.preview).toBe('前面聊了 A 与 B')

  const plain = systemLabel({ text: '普通系统文本' })
  expect(plain.tag).toBe('系统消息')
  expect(plain.preview).toBe('普通系统文本')
})

test('行数：末尾空行不算', () => {
  expect(countLines('a\nb\n')).toBe(2)
  expect(countLines('   ')).toBe(0)
  expect(countLines('a')).toBe(1)
})
