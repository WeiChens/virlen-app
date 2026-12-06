// M4 验收之一：流式帧合并的三分支（docs/nsh-client/04 §7-2/3），纯函数直接验。
//
// 这里的每一条都对应一种「真机上会静默错位」的到达顺序 —— delta 拼错不会报错，只会显示
// 一段错乱的正文，所以判据必须靠用例钉住。

import { expect, test } from 'nsh/test'
import { applyStreamFrame, type StreamBuffer, type StreamFrame } from './stream-apply'

function frame(partial: Partial<StreamFrame> & { text: string }): StreamFrame {
  return { messageId: 'm1', seq: 1, mode: 'delta', final: false, ...partial }
}

function buffer(text: string, seq = 1, messageId = 'm1'): StreamBuffer {
  return { messageId, text, seq }
}

test('整帧（mode=full）：直接替换，不存在拼接风险', () => {
  const step = applyStreamFrame(buffer('abc'), frame({ mode: 'full', text: 'abcdef', seq: 2 }))
  expect(step.kind).toBe('replace')
  expect(step.kind === 'replace' ? step.buffer.text : '').toBe('abcdef')
})

test('增量全新尾段（offset == 本地长度）：追加', () => {
  const step = applyStreamFrame(buffer('abc'), frame({ text: 'def', offset: 3, seq: 2 }))
  expect(step.kind).toBe('append')
  expect(step.kind === 'append' ? step.buffer.text : '').toBe('abcdef')
})

test('完全重复的增量：正文不动，只推进 seq', () => {
  const step = applyStreamFrame(buffer('abcdef', 2), frame({ text: 'abcdef', offset: 0, seq: 3 }))
  expect(step.kind).toBe('ignore')
  const next = step.kind === 'ignore' ? step.buffer : null
  expect(next?.text).toBe('abcdef')
  // seq 要推进：否则下一帧的「seq 连续性」判断会永远不成立
  expect(next?.seq).toBe(3)
})

test('部分重叠的增量：只补尾巴', () => {
  const step = applyStreamFrame(buffer('abcdef'), frame({ text: 'defghi', offset: 3, seq: 2 }))
  expect(step.kind === 'append' ? step.buffer.text : '').toBe('abcdefghi')
})

test('缺了一段的增量：不拼，交给调用方拉全文重基准', () => {
  const step = applyStreamFrame(buffer('abc'), frame({ text: 'xyz', offset: 10, seq: 2 }))
  expect(step.kind).toBe('resync')
})

test('首帧就是增量且 offset=0：当作整段（base 为空）', () => {
  const step = applyStreamFrame(null, frame({ text: 'abc', offset: 0 }))
  expect(step.kind === 'append' ? step.buffer.text : '').toBe('abc')
})

test('首帧增量却从中间开始（offset>0）：重基准', () => {
  expect(applyStreamFrame(null, frame({ text: 'cde', offset: 2 })).kind).toBe('resync')
})

test('没有 offset 的增量：只能按 seq 连续性判断', () => {
  expect(applyStreamFrame(buffer('abc', 1), frame({ text: 'def', seq: 2 })).kind).toBe('append')
  // seq 跳号 = 中间少了一帧，接不上就重基准
  expect(applyStreamFrame(buffer('abc', 1), frame({ text: 'def', seq: 5 })).kind).toBe('resync')
})

test('换了一条消息：基准归零，不把上一条的正文接过来', () => {
  const step = applyStreamFrame(buffer('上一条的正文'), frame({ messageId: 'm2', text: '新消息', offset: 0 }))
  expect(step.kind === 'append' ? step.buffer.messageId : '').toBe('m2')
  expect(step.kind === 'append' ? step.buffer.text : '').toBe('新消息')
})

test('full → delta 混发：被改写回 full 时不产生重复正文', () => {
  const first = applyStreamFrame(null, frame({ mode: 'full', text: 'abc', seq: 1 }))
  const afterFull = first.kind === 'replace' ? first.buffer : null
  const second = applyStreamFrame(afterFull, frame({ text: 'de', offset: 3, seq: 2 }))
  const afterDelta = second.kind === 'append' ? second.buffer : null
  expect(afterDelta?.text).toBe('abcde')

  // 正文被改写（新正文不是旧正文的前缀）→ 电脑侧发整帧。整帧替换后不再拼接
  const third = applyStreamFrame(afterDelta, frame({ mode: 'full', text: 'abcde！', seq: 3 }))
  expect(third.kind === 'replace' ? third.buffer.text : '').toBe('abcde！')
})

test('收尾帧：不采纳它的正文（定稿以 message.added 为准）', () => {
  expect(applyStreamFrame(buffer('abc'), frame({ text: 'abcdef', offset: 3, final: true })).kind).toBe('final')
})
