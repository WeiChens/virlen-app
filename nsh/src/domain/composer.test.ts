// M5 验收之一/四：Enter 该不该发（四道闸 + 去首尾空白）。
//
// 这里每一条都对应一个用户能感知的坏结果：拼音被发出去、发出一句空气泡、
// 断链时草稿被清、双击 Enter 发两遍。

import { expect, test } from 'nsh/test'
import { decideSubmit } from './composer'

const base = { draft: '你好', composing: false, online: true, inFlight: false }

test('正常：发出去的是去掉首尾空白的那一份', () => {
  expect(decideSubmit({ ...base, draft: '  你好  ' })).toEqual({ kind: 'send', text: '你好' })
})

test('输入法组合中：即使草稿非空也不发（Enter 是选字）', () => {
  expect(decideSubmit({ ...base, composing: true })).toEqual({
    kind: 'ignore',
    reason: 'composing',
  })
})

test('全空白：不发（空白消息在电脑侧就是一条空气泡）', () => {
  expect(decideSubmit({ ...base, draft: '   \n\t ' })).toEqual({ kind: 'ignore', reason: 'empty' })
})

test('离线：不发，且不返回 text（调用方据此保留草稿）', () => {
  expect(decideSubmit({ ...base, online: false })).toEqual({ kind: 'ignore', reason: 'offline' })
})

test('在途：挡住双击 Enter 的重复发送', () => {
  expect(decideSubmit({ ...base, inFlight: true })).toEqual({
    kind: 'ignore',
    reason: 'in-flight',
  })
})

test('组合优先于离线：两件事同时成立时，先说的是「这是输入法的 Enter」', () => {
  expect(decideSubmit({ ...base, composing: true, online: false })).toEqual({
    kind: 'ignore',
    reason: 'composing',
  })
})
