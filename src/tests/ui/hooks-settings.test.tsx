/**
 * hooks-settings · 列表页的结构与几条硬约定。
 *
 * 守五件事（都是「改布局时最容易悄悄丢掉」的）：
 *  ① **按启停分组**：「跑着」与「没跑」是结构差异，不是靠透明度暗示；
 *  ② 每张卡片**只讲「名称 + 介绍」**，启停开关在**右侧**：挂载点 / 出错策略 / 超时
 *     不再上卡片（本页只有 ~452px，塞回去会把名称挤成两行）；
 *  ③ 没填介绍时整行不渲染，名字为空时退回 id（旧版会渲染成「broken broken」）；
 *  ④ 警告（配置不合法 / 脚本缺失）仍然单独成行 —— 这两条是「点了没反应」的唯一线索；
 *  ⑤ 空列表给空状态，不渲染空分组。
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
      description: '给组织内网的请求带上 X-Org-Id 请求头',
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
      description: '把消息里的手机号替换成星号后再发给模型',
      enabled: true,
      hooks: ['message.before', 'response.after'],
      timeoutMs: 200,
      onError: 'block',
      scriptExists: true,
      scriptPath: 'C:/data/hooks/mask.js',
    },
    {
      id: 'audit',
      // name / description 都空：卡片只显示 id，且不渲染空的介绍行
      name: '',
      description: '',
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
      description: '',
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
vi.mock('@/ui/pages/Settings/hook-completions', () => ({ HOOK_SCRIPT_LANGUAGE: 'typescript' }))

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

it('卡片只讲名称 + 介绍：挂载点 / 出错策略 / 超时都不再上卡片', async () => {
  await render(LIST)
  const mask = cardOf('敏感信息脱敏')
  const text = mask.querySelector('.hooks-card-text')!
  expect(text.querySelector('.hooks-name')!.textContent).toBe('敏感信息脱敏')
  expect(text.querySelector('.hooks-desc')!.textContent).toBe(
    '把消息里的手机号替换成星号后再发给模型',
  )

  // 这些是编辑器里的实现细节，列表页不该再出现（用户明确要求去掉）
  expect(mask.querySelector('.hooks-card-meta')).toBeNull()
  expect(mask.querySelector('.hooks-chip')).toBeNull()
  expect(mask.querySelector('.hooks-pill')).toBeNull()
  expect(mask.querySelector('.hooks-meta')).toBeNull()
  expect(mask.textContent).not.toContain('message.before')
  expect(mask.textContent).not.toContain('200 ms')
  expect(mask.textContent).not.toContain('出错')
})

it('启停开关在右侧（与编辑 / 删除同区），点击就用新状态调 setEnabled', async () => {
  await render(LIST)
  const card = cardOf('组织请求头')
  const side = card.querySelector('.hooks-card-side')!
  expect(side.querySelector('.virlen-toggle')).not.toBeNull()
  expect(side.querySelectorAll('.hooks-card-actions button').length).toBe(2)
  // 文字列里不再有开关（旧版开关在左边第一格）
  expect(card.querySelector('.hooks-card-text .virlen-toggle')).toBeNull()

  const toggle = side.querySelector<HTMLInputElement>('.virlen-toggle input')!
  await act(async () => {
    toggle.click()
    await Promise.resolve()
  })
  expect(repo.setEnabled).toHaveBeenCalledWith('add-org', false)
})

it('没填介绍不渲染介绍行；名字为空时退回 id 且只出现一次', async () => {
  await render(LIST)
  const audit = cardOf('audit')
  expect(audit.querySelector('.hooks-name')!.textContent).toBe('audit')
  expect(audit.querySelector('.hooks-desc')).toBeNull()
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
