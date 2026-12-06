// M5 验收之四：运行态渲染矩阵（docs/nsh-client/05 §7-4/5/6/7）。
//
// 这张矩阵的错法全是静默的：少显示一行、多显示一行都不报错，只是界面在骗人
// （「看起来卡死」/「明明没在跑却说正在执行」）。所以逐格钉住。

import { expect, test } from 'nsh/test'
import type { RuntimeDTO } from '../shared/remote/index'
import {
  RUNNING_TOOLS_MAX,
  canStop,
  formatChars,
  runningToolLabel,
  runningToolsView,
  runtimeBanners,
  tailView,
} from './runtime-view'

function runtime(patch: Partial<RuntimeDTO> = {}): RuntimeDTO {
  return { working: true, ...patch }
}

test('都在空：working 且无更具体的话 → 「正在思考…」', () => {
  const view = tailView(runtime())
  expect(view.kind).toBe('thinking')
  expect(view.text).toBe('正在思考…')
})

test('paused：既不显示「正在思考…」，也不显示 runningTools', () => {
  const view = tailView(
    runtime({ paused: true, runningTools: [{ toolCallId: 'c1', name: 'read_file' }] }),
  )
  expect(view.kind).toBe('none')
  expect(view.rows).toHaveLength(0)
  expect(view.text).toBe('')
})

test('不 working：什么都不显示（残留的 runningTools 也不能当成正在跑）', () => {
  const view = tailView({ working: false, runningTools: [{ toolCallId: 'c1', name: 'read_file' }] })
  expect(view.kind).toBe('none')
})

test('toolProgress：说「正在生成工具调用 X · 1.2k 字符…」，没有字符数时不报 0', () => {
  const withChars = tailView(runtime({ toolProgress: { name: 'write_file', chars: 1234 } }))
  expect(withChars.kind).toBe('tool-progress')
  expect(withChars.text).toBe('正在生成工具调用 write_file · 1.2k 字符…')

  const noChars = tailView(runtime({ toolProgress: { name: 'write_file', chars: 0 } }))
  expect(noChars.text).toBe('正在生成工具调用 write_file…')
})

test('runningTools 超过 3 条 → 3 行 + 「等 N 个工具」', () => {
  const tools = Array.from({ length: 5 }, (_, i) => ({ toolCallId: `c${i}`, name: 'read_file' }))
  const view = tailView(runtime({ runningTools: tools }))
  expect(view.kind).toBe('running-tools')
  expect(view.rows).toHaveLength(RUNNING_TOOLS_MAX)
  expect(view.more).toBe(2)
})

test('runningTools 与 toolProgress 同时存在 → 只显示 runningTools 那一组', () => {
  const view = tailView(
    runtime({
      toolProgress: { name: 'write_file', chars: 200 },
      runningTools: [{ toolCallId: 'c1', name: 'read_file', args: 'src/store/chat.ts' }],
    }),
  )
  expect(view.kind).toBe('running-tools')
  expect(view.rows[0].label).toBe('正在执行 read_file · src/store/chat.ts')
  expect(view.text).toBe('')
})

test('一行文案：有入参摘要就带上，没有只报工具名（不编「无参数」）', () => {
  expect(runningToolLabel({ name: 'read_file', args: '  a.ts  ' })).toBe('正在执行 read_file · a.ts')
  expect(runningToolLabel({ name: 'read_file' })).toBe('正在执行 read_file')
  expect(runningToolLabel({ name: 'read_file', args: '   ' })).toBe('正在执行 read_file')
})

test('工具名缺席：说一句不撒谎的中性话', () => {
  expect(runningToolLabel({ name: '  ' })).toBe('正在执行工具')
})

test('空 runningTools → 同一个空视图常量（不是每次新建）', () => {
  expect(runningToolsView([])).toBe(runningToolsView(undefined))
  expect(runningToolsView(undefined).rows).toHaveLength(0)
})

test('横条：error 用电脑侧原文；paused / compacting 各一条，可并存', () => {
  expect(runtimeBanners(runtime())).toHaveLength(0)

  const onlyError = runtimeBanners({ working: false, error: '余额不足' })
  expect(onlyError).toHaveLength(1)
  expect(onlyError[0].kind).toBe('error')
  expect(onlyError[0].text).toBe('余额不足')

  const all = runtimeBanners({ working: true, paused: true, compacting: true, error: '  ' })
  // 空白的 error 是一条**不成立的结论**，不能渲染成空红条
  expect(all.map((banner) => banner.kind)).toEqual(['paused', 'compacting'])
})

test('canStop：paused 时不显示「停止」（那是等继续，不是正在跑）', () => {
  expect(canStop({ working: true })).toBe(true)
  expect(canStop({ working: true, paused: true })).toBe(false)
  expect(canStop({ working: false })).toBe(false)
})

test('字符数格式：1000 → 1k、1200 → 1.2k、坏值不吐 NaN', () => {
  expect(formatChars(999)).toBe('999')
  expect(formatChars(1000)).toBe('1k')
  expect(formatChars(1200)).toBe('1.2k')
  expect(formatChars(-5)).toBe('0')
  expect(formatChars(Number.NaN)).toBe('0')
})
