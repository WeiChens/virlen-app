// M6 验收之四/五/七：交互卡片的展示口径（按钮 / 正文 / 文案矩阵）+ 选择载荷组装。
//
// 这些判据的错法全是「界面看起来正常，但批错了东西」：高风险没标出来、
// 终端内确认多给了「暂存」、空回执被发出去。

import { expect, test } from 'nsh/test'
import type { InteractionDTO } from '../shared/remote/index'
import { answerActionError } from '../shared/remote/index'
import { choiceValue } from './answer-value'
import {
  answerNotice,
  canShelve,
  canSubmitChoice,
  denyLabel,
  interactionBody,
  interactionHeadline,
  primaryLabel,
  resolvedNotice,
  riskLabel,
  toggleChoice,
} from './interaction-view'

function dto(patch: Partial<InteractionDTO> = {}): InteractionDTO {
  return {
    interactionId: 'i1',
    sessionId: 's1',
    kind: 'authorization',
    createdAt: 1,
    tier: 'low',
    ...patch,
  }
}

test('标题行：提问 / 授权标题 / 终端内确认；高风险与「会话未知」各一个限定', () => {
  expect(interactionHeadline(dto({ kind: 'choice' }))).toMatchObject({
    label: 'AI 提问',
    high: false,
    global: false,
  })
  expect(interactionHeadline(dto({ title: '执行命令' })).label).toBe('执行命令')
  expect(interactionHeadline(dto({ title: '  ' })).label).toBe('授权确认')
  expect(interactionHeadline(dto({ presentation: 'terminal' })).label).toBe('终端内确认')
  expect(interactionHeadline(dto({ tier: 'high' })).high).toBe(true)
  expect(interactionHeadline(dto({ sessionId: '' })).global).toBe(true)
})

test('正文优先级：desc → command → question → （无内容）', () => {
  expect(interactionBody(dto({ desc: '脚本正文', command: 'rm -rf /' }))).toBe('脚本正文')
  expect(interactionBody(dto({ command: 'rm -rf /' }))).toBe('rm -rf /')
  expect(interactionBody(dto({ question: '选哪个？' }))).toBe('选哪个？')
  expect(interactionBody(dto())).toBe('（无内容）')
  // 空白串不算正文：否则高风险卡片会摆出一片空白让人「核对」
  expect(interactionBody(dto({ desc: '   ', command: '\n' }))).toBe('（无内容）')
})

test('按钮文案：提交 / 原样执行 / 允许；拒绝侧是「取消 / 拒绝」', () => {
  expect(primaryLabel(dto({ kind: 'choice' }))).toBe('提交')
  expect(primaryLabel(dto({ presentation: 'terminal' }))).toBe('原样执行')
  expect(primaryLabel(dto())).toBe('允许')

  expect(denyLabel(dto({ kind: 'choice' }))).toBe('取消')
  expect(denyLabel(dto())).toBe('拒绝')
})

test('暂存：只有授权 + 非终端内确认才有（与桌面 / 手机同一套按钮）', () => {
  expect(canShelve(dto())).toBe(true)
  expect(canShelve(dto({ presentation: 'terminal' }))).toBe(false)
  expect(canShelve(dto({ kind: 'choice' }))).toBe(false)

  // 授权场景里「画不画按钮」与「动作合不合法」必须一致，否则会出现点了没反应
  for (const example of [dto(), dto({ presentation: 'terminal' })]) {
    expect(canShelve(example)).toBe(answerActionError(example, 'shelve') === null)
  }
  // ⚠️ 提问型交互的 `shelve` 在协议上是**合法**的（共享包只禁 `allow`），
  // 但桌面 / 手机都没把它画出来（提问的两颗按钮就是「取消 / 提交」）。
  // 这里保持同一个按钮集，不因为协议允许就多开一个入口。
  expect(answerActionError(dto({ kind: 'choice' }), 'shelve')).toBeNull()
  expect(canShelve(dto({ kind: 'choice' }))).toBe(false)
})

test('选择切换：多选累加 / 再点取消；单选替换 / 再点清空', () => {
  expect(toggleChoice([], 'A', true)).toEqual(['A'])
  expect(toggleChoice(['A'], 'B', true)).toEqual(['A', 'B'])
  expect(toggleChoice(['A', 'B'], 'A', true)).toEqual(['B'])

  expect(toggleChoice([], 'A', false)).toEqual(['A'])
  expect(toggleChoice(['A'], 'B', false)).toEqual(['B'])
  expect(toggleChoice(['A'], 'A', false)).toEqual([])
})

test('提交闸：只有选择与自定义回复都空时才挡住', () => {
  expect(canSubmitChoice([], '')).toBe(false)
  expect(canSubmitChoice([], '   ')).toBe(false)
  expect(canSubmitChoice(['A'], '')).toBe(true)
  expect(canSubmitChoice([], '好的')).toBe(true)
})

test('应答被拒的五个原因各一句人话，未知原因不静默', () => {
  expect(answerNotice('not-found')).toBe('该请求已在电脑上处理（或已失效）')
  expect(answerNotice('already-settled')).toBe('该请求已在电脑上处理')
  expect(answerNotice('confirm-required')).toBe('这是高风险操作，需要二次确认后才能批准')
  expect(answerNotice('invalid-value')).toBe('选择内容不能为空')
  expect(answerNotice('unsupported-by-host')).toBe('电脑端不支持该操作')
  expect(answerNotice(undefined)).toBe('该请求已失效')
  // 五个原因五种文案（复制粘贴漏改的话这里会红）
  const all = (
    ['not-found', 'already-settled', 'confirm-required', 'invalid-value', 'unsupported-by-host'] as const
  ).map((reason) => answerNotice(reason))
  expect(new Set(all).size).toBe(5)
})

test('终态提示：电脑处理过要说一句，自己答的静默，过期优先说过期', () => {
  expect(resolvedNotice('host', 'allow')).toBe('电脑已处理')
  expect(resolvedNotice('host', undefined)).toBe('电脑已处理')
  expect(resolvedNotice('mobile', 'allow')).toBeNull()
  expect(resolvedNotice('host', 'expired')).toBe('已过期（电脑侧不再等待）')
})

test('风险等级：三种已知取值给人话，不认识的照原样显示（不藏风险）', () => {
  expect(riskLabel('safe')).toBe('安全')
  expect(riskLabel(' install ')).toBe('需安装')
  expect(riskLabel('dangerous')).toBe('危险')
  expect(riskLabel('weird')).toBe('weird')
  expect(riskLabel('  ')).toBeNull()
  expect(riskLabel(undefined)).toBeNull()
})

test('choose 载荷：用共享包规范化，空回执返回 null（不发 RPC）', () => {
  expect(choiceValue(['  A  ', ''], '  补充  ')).toEqual({
    selected: ['A'],
    customReply: '补充',
  })
  expect(choiceValue([], '只要这句')).toEqual({ selected: [], customReply: '只要这句' })
  expect(choiceValue([], '   ')).toBeNull()
})
