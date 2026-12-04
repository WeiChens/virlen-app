/**
 * hooks-settings · 列表页的结构与几条硬约定。
 *
 * 守四件事（都是「改布局时最容易悄悄丢掉」的）：
 *  ① **按启停分组**：「跑着」与「没跑」是结构差异，不是靠透明度暗示；
 *  ② 每张卡片三段式：标题行（开关 + 名字 + 动作）/ 挂载点与元信息一行 / 警告；
 *     挂载点 chips **不在标题行里** —— 否则挂载点一多就把标题挤成三行（旧版就是这样）；
 *  ③ 显示名等于 id 时不重复渲染（旧版会出「broken broken」）；
 *  ④ 空列表给空状态，不渲染空分组。
 *
 * Monaco / MessageBox 全部走桩：本用例只看列表页的接线与 DOM 结构。
 */
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import type { HooksListResult } from '@/domain/hooks'

const LIST: HooksListResult = {
  dir: 'C:/data/hooks',
  knownHooks: [
    { hook: 'request.before', entry: 'onRequest' },
    { hook: 'message.before', entry: 'onMessage' },
    { hook: 'tool.before', entry: 'onToolBefore' },
    { hook: 'tool.after', entry: 'onToolAfter' },
    { hook: 'response.after', entry: 'onResponse' },
    { hook: 'session.before', entry: 'onSession' },
  ],
  limits: { minTimeoutMs: 10, maxTimeoutMs: 2000, defaultTimeoutMs: 200 },
  hooks: [
    {
      id: 'add-org',
      name: '组织请求头',
      enabled: true,
      hooks: ['request.before'],
      timeoutMs: 200,
      onError: 'continue',
      scriptExists: true,
      scriptPath: 'C:/data/hooks/add-org.js',
    },
    {
      id: 'mask',
      name: '敏感信息脱敏',
      enabled: true,
      hooks: ['message.before', 'response.after'],
      timeoutMs: 200,
      onError: 'block',
      scriptExists: true,
      scriptPath: 'C:/data/hooks/mask.js',
    },
    {
      id: 'audit',
      name: '',
      enabled: false,
      hooks: ['tool.before', 'tool.after'],
      timeoutMs: 500,
      onError: 'continue',
      scriptExists: false,
      scriptPath: 'C:/data/hooks/audit.js',
    },
    {
      id: 'broken',
      name: '',
      enabled: false,
      hooks: ['session.before'],
      timeoutMs: 200,
      onError: 'block',
      scriptExists: true,
      scriptPath: 'C:/data/hooks/broken.js',
      invalidReason: '挂载点 "tool.during" 不存在',
    },
  ],
}

const { repo } = vi.hoisted(() => ({
  // vi.mock 的工厂会被提升到模块顶部：它引用的东西必须在 hoisted 里建好
  repo: {
    isAvailable: () => true,
    list: vi.fn(),
    upsert: vi.fn(),
    remove: vi.fn(),
    setEnabled: vi.fn(),
    readScript: vi.fn(),
    writeScript: vi.fn(),
  },
}))

vi.mock('@/infrastructure/hooks/repo', () => ({ hooksRepo: repo }))
vi.mock('@/ui/components/shared/Toast', () => ({ showToast: vi.fn() }))
vi.mock('@/ui/components/code-editor/CodeEditor', () => ({
  default: () => <div className="stub-code-editor" />,
}))
vi.mock('@/ui/pages/Settings/hook-completions', () => ({ HOOK_SCRIPT_LANGUAGE: 'javascript' }))

import HooksSettings from '@/ui/pages/Settings/hooks-settings'

;(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true

let host: HTMLDivElement
let root: ReturnType<typeof createRoot>

/** 渲染并等到 `list()` 的 promise 落地（组件里的 refresh 是异步的） */
async function render(list: HooksListResult) {
  repo.list.mockResolvedValue(list)
  host = document.createElement('div')
  document.body.appendChild(host)
  root = createRoot(host)
  await act(async () => {
    root.render(<HooksSettings />)
  })
  // 两拍：mount → useEffect → await list() → setState
  await act(async () => {
    await Promise.resolve()
  })
}

const cards = () => Array.from(document.querySelectorAll<HTMLElement>('.hooks-card'))
const cardOf = (name: string) =>
  cards().find((node) => node.querySelector('.hooks-name')?.textContent === name)!

beforeEach(() => {
  document.body.innerHTML = ''
  repo.list.mockClear()
  repo.list.mockResolvedValue(LIST)
  repo.upsert.mockResolvedValue({ ok: true, id: '' })
  repo.remove.mockResolvedValue({ ok: true, scriptRemoved: true })
  repo.setEnabled.mockResolvedValue({ ok: true })
})

afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

it('按启停分组：已启用在前，未启用在后，各自带计数', async () => {
  await render(LIST)
  const groups = Array.from(document.querySelectorAll<HTMLElement>('.hooks-group'))
  expect(groups.length).toBe(2)
  expect(groups[0].className).toContain('is-on')
  expect(groups[0].querySelector('.hooks-group-label')!.textContent).toBe('已启用')
  expect(groups[0].querySelector('.hooks-group-count')!.textContent).toBe('2')
  expect(groups[1].querySelector('.hooks-group-label')!.textContent).toBe('未启用')
  expect(groups[1].querySelector('.hooks-group-count')!.textContent).toBe('2')
  expect(groups[0].querySelectorAll('.hooks-card').length).toBe(2)
  expect(groups[1].className).not.toContain('is-on')
})

it('卡片三段式：挂载点 chips 与元信息在第二行，不挤标题行', async () => {
  await render(LIST)
  const mask = cardOf('敏感信息脱敏')
  const top = mask.querySelector('.hooks-card-top')!
  const meta = mask.querySelector('.hooks-card-meta')!

  // 标题行 = 开关 + 名字 / id + 动作
  expect(top.querySelector('.virlen-toggle')).not.toBeNull()
  expect(top.querySelector('.hooks-name')!.textContent).toBe('敏感信息脱敏')
  expect(top.querySelector('.hooks-id')!.textContent).toBe('mask')
  expect(top.querySelectorAll('.hooks-card-actions button').length).toBe(2)

  // 两个挂载点各一枚 chip，且都在第二行
  const chips = Array.from(meta.querySelectorAll('.hooks-chip')).map((n) => n.textContent)
  expect(chips).toEqual(['message.before', 'response.after'])
  expect(top.querySelectorAll('.hooks-chip').length).toBe(0)

  // 元信息同排：出错策略胶囊 + 超时
  expect(meta.querySelector('.hooks-pill')!.textContent).toContain('出错即拦截')
  expect(meta.querySelector('.hooks-pill')!.className).toContain('is-block')
  expect(meta.querySelector('.hooks-meta')!.textContent).toBe('200 ms')
})

it('「出错放行」用中性胶囊，「出错即拦截」用警示色', async () => {
  await render(LIST)
  expect(cardOf('组织请求头').querySelector('.hooks-pill')!.className).toContain('is-continue')
  expect(cardOf('组织请求头').querySelector('.hooks-pill')!.textContent).toContain('出错放行')
  expect(cardOf('敏感信息脱敏').querySelector('.hooks-pill')!.className).toContain('is-block')
})

it('显示名等于 id 时不重复渲染 id', async () => {
  await render(LIST)
  // audit 的 name 为空 → 名字退回 id，此时不该再出现一枚 <code>audit</code>
  const audit = cardOf('audit')
  expect(audit.querySelector('.hooks-name')!.textContent).toBe('audit')
  expect(audit.querySelector('.hooks-id')).toBeNull()
  expect(audit.textContent!.match(/audit/g)!.length).toBe(1)
})

it('停用的卡片带 is-off；警告（配置不合法 / 脚本缺失）单独成行', async () => {
  await render(LIST)
  expect(cardOf('audit').className).toContain('is-off')
  expect(cardOf('组织请求头').className).not.toContain('is-off')

  const warns = (name: string) =>
    Array.from(cardOf(name).querySelectorAll('.hooks-card-warn')).map((n) => n.textContent ?? '')
  expect(warns('audit').some((text) => text.includes('脚本文件还不存在'))).toBe(true)
  expect(warns('broken').some((text) => text.includes('配置不合法'))).toBe(true)
  expect(warns('组织请求头').length).toBe(0)
})

it('空列表给空状态，不渲染分组', async () => {
  await render({ ...LIST, hooks: [] })
  expect(document.querySelectorAll('.hooks-group').length).toBe(0)
  expect(document.querySelectorAll('.hooks-card').length).toBe(0)
  expect(document.querySelector('.hooks-empty-title')!.textContent).toBe('还没有 Hook 插件')
  // 空状态里也有新建入口（不是只有头部那个按钮）
  expect(document.querySelector('.hooks-empty-state .btn-secondary')).not.toBeNull()
})
