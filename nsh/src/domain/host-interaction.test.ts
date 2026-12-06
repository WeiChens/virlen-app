// 引擎交互 ↔ 卡片的两条纯函数：DTO 映射与回执载荷。
//
// 这张表里每一条都对应一个「静默失效」后果（允许了但没跑 / 跑的是旧命令 / 模型收到不存在的选项），
// 所以逐条钉住 —— 少一条用例也不会让它们变成显式错误。

import { expect, test } from 'nsh/test'
import { classifyHostApproval, hostAnswerPlan, hostInteractionDTO } from './host-interaction'
import type { HostInteraction } from '../state/host'

function item(type: string, data: unknown): HostInteraction {
  return { requestId: 'r1', sessionId: 's1', type, data }
}

test('user_choice → choice 卡片（问题 / 选项 / 多选）', () => {
  const dto = hostInteractionDTO(
    item('user_choice', { question: '选哪个？', options: ['A', 'B'], multi: true }),
  )
  expect(dto.kind).toBe('choice')
  expect(dto.tier).toBe('low')
  expect(dto.question).toBe('选哪个？')
  expect(dto.options).toEqual(['A', 'B'])
  expect(dto.multi).toBe(true)
  expect(dto.presentation).toBe('modal')
})

test('user_choice：非字符串 / 空选项被丢掉，非布尔的 multi 按真值判', () => {
  const dto = hostInteractionDTO(
    item('user_choice', { question: 'q', options: ['A', 1, '', 'B'], multi: 'yes' }),
  )
  expect(dto.options).toEqual(['A', 'B'])
  expect(dto.multi).toBe(true)
})

test('choice 回执：选中的选项 + 自定义回复走共享包的 normalizeChoiceAnswer', () => {
  const dto = hostInteractionDTO(item('user_choice', { question: 'q', options: ['A'] }))
  const plan = hostAnswerPlan(dto, 'choose', { value: { selected: ['A'], customReply: ' 补充 ' } })
  expect(plan).toEqual({
    payload: { __kind: 'value', value: 'A；补充', uiData: { selected: ['A'], customReply: '补充' } },
  })
})

test('choice 回执：空内容不发请求（invalid-value），allow 不是合法动作', () => {
  const dto = hostInteractionDTO(item('user_choice', { question: 'q', options: ['A'] }))
  expect(hostAnswerPlan(dto, 'choose', { value: { selected: [], customReply: '  ' } })).toEqual({
    blocked: 'invalid-value',
  })
  expect(hostAnswerPlan(dto, 'allow')).toEqual({ blocked: 'unsupported-by-host' })
})

test('命令审批（modal / 安全命令）→ 低摩擦；允许回 approved', () => {
  const dto = hostInteractionDTO(
    item('confirm_command_native', {
      permName: 'terminal.normal.execute',
      title: '执行命令',
      desc: 'ls',
      hint: '相对安全',
      risk: 'safe',
      toolCallId: 'tc1',
    }),
  )
  expect(dto.kind).toBe('authorization')
  expect(dto.tier).toBe('low')
  expect(dto.desc).toBe('ls')
  expect(dto.toolCallId).toBe('tc1')
  expect(hostAnswerPlan(dto, 'allow')).toEqual({ payload: { __kind: 'value', value: 'approved' } })
})

test('高风险（dangerous / 脱壳 / 未知权限）→ 未勾选确认时不发请求', () => {
  for (const data of [
    { permName: 'terminal.dangerous.execute', desc: 'rm -rf x', risk: 'dangerous' },
    { permName: 'terminal.normal.execute', desc: 'x', risk: 'safe', sandboxBypass: true },
    { permName: 'mcp.foo.call', desc: '{}', risk: 'dangerous' },
    // 没登记的权限从严：新权限不该静默降级成「一次点击即放行」
    { permName: 'brand.new.perm', desc: 'x', risk: 'safe' },
    { desc: 'x', risk: 'safe' },
  ]) {
    const dto = hostInteractionDTO(item('confirm_command_native', data))
    expect(dto.tier).toBe('high')
    expect(hostAnswerPlan(dto, 'allow')).toEqual({ blocked: 'confirm-required' })
    expect(hostAnswerPlan(dto, 'allow', { confirmed: true })).toEqual({
      payload: { __kind: 'value', value: 'approved' },
    })
  }
})

test('终端内确认：高风险 + 允许必须回命令正文（否则引擎跑的是旧命令）', () => {
  const dto = hostInteractionDTO(
    item('confirm_command_native', {
      permName: 'terminal.normal.execute',
      desc: 'npm run build',
      risk: 'safe',
      presentation: 'terminal',
    }),
  )
  expect(dto.presentation).toBe('terminal')
  expect(dto.tier).toBe('high')
  const plan = hostAnswerPlan(dto, 'allow', { confirmed: true })
  expect(plan).toEqual({
    payload: {
      __kind: 'value',
      value: JSON.stringify({ approved: true, command: 'npm run build' }),
    },
  })
  // 终端内确认没有暂存语义（共享包判的，这里只把结论翻成人话）
  expect(hostAnswerPlan(dto, 'shelve')).toEqual({ blocked: 'unsupported-by-host' })
})

test('拒绝 = cancelled（与桌面端 UI 同一条桥路径），暂存 = shelved', () => {
  const modal = hostInteractionDTO(
    item('confirm_command_native', { permName: 'terminal.normal.execute', desc: 'ls', risk: 'safe' }),
  )
  expect(hostAnswerPlan(modal, 'deny')).toEqual({ payload: { __kind: 'cancelled' } })
  expect(hostAnswerPlan(modal, 'shelve')).toEqual({ payload: { __kind: 'shelved' } })

  const choice = hostInteractionDTO(item('user_choice', { question: 'q', options: ['A'] }))
  expect(hostAnswerPlan(choice, 'deny')).toEqual({ payload: { __kind: 'cancelled' } })
})

test('MCP 审批：恒高风险，字段带齐（title / hint 原样透传）', () => {
  const dto = hostInteractionDTO(
    item('confirm_mcp_call', {
      permName: 'mcp.files.call',
      title: 'MCP 工具调用',
      subTitle: 'files · read',
      desc: '{\n  "path": "a.txt"\n}',
      hint: '该调用会交给外部 MCP 服务器执行',
      risk: 'dangerous',
      serverName: 'files',
      toolName: 'read',
    }),
  )
  expect(dto.tier).toBe('high')
  expect(dto.title).toBe('MCP 工具调用')
  expect(dto.subTitle).toBe('files · read')
  expect(dto.hint).toBe('该调用会交给外部 MCP 服务器执行')
  expect(dto.risk).toBe('dangerous')
  // 引擎载荷里的 serverName / toolName 不进卡片 DTO（已经在 subTitle 里给人看了）
  expect((dto as unknown as Record<string, unknown>).serverName === undefined).toBe(true)
})

test('分级：终端内确认 / 脱壳 / dangerous 恒 high；已知权限按 risk 走', () => {
  expect(classifyHostApproval({ kind: 'authorization', permName: 'script.execute', risk: 'safe' })).toBe(
    'high',
  )
  expect(
    classifyHostApproval({ kind: 'authorization', permName: 'terminal.install.execute', risk: 'install' }),
  ).toBe('low')
  expect(classifyHostApproval({ kind: 'authorization', permName: 'sandbox.command.execute' })).toBe('high')
})

test('坏载荷不抛错：缺字段 → 空 DTO，卡片显示中性文案', () => {
  const dto = hostInteractionDTO(item('confirm_command_native', null))
  expect(dto.kind).toBe('authorization')
  expect(dto.desc === undefined).toBe(true)
  expect(dto.tier).toBe('high')
})
