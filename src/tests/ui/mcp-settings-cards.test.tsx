/**
 * mcp-settings · 卡片网格（2026-12 改版）的交互接线。
 *
 * 参照「MCP 配置中心」参考稿：列表是卡片网格，**点卡片打开编辑弹窗**；
 * 诊断 / 重连 / 删除都收进弹窗。守四条：
 *  ① 一张卡片一台服务器：名称 / 状态胶囊 / 命令 / 工具数（`已启用/总数`）；
 *  ② 卡片底部开关走 `cmd_mcp_set_enabled`（只改 enabled，不整条覆盖配置）；
 *  ③ 点卡片打开弹窗，弹窗里能看到运行状态与「删除 MCP」；
 *  ④ 弹窗里的「重连」走 `cmd_mcp_reload`、「删除 MCP」先确认再走 `cmd_mcp_remove`。
 */
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot } from 'react-dom/client'

vi.mock('@/services/agent-service', () => ({
  migrateAgentToolNames: vi.fn(() => 0),
}))
vi.mock('@/ui/components/shared/Toast', () => ({ showToast: vi.fn() }))
vi.mock('@/ui/components/shared/MessageBox', () => ({
  MessageBox: { propt: vi.fn(async () => true) },
}))

import McpSettings from '@/ui/pages/Settings/mcp-settings'
import { MessageBox } from '@/ui/components/shared/MessageBox'
import type { McpConflict, McpServerConfig, McpServerStatus, McpToolInfo } from '@/domain/mcp'

;(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true

function tool(rawName: string): McpToolInfo {
  return { name: rawName, rawName, description: `${rawName} 的描述`, inputSchema: {} }
}

function config(id: string, name: string, enabled = true): McpServerConfig {
  return {
    id,
    name,
    enabled,
    transport: 'stdio',
    command: 'npx',
    args: ['-y', `${name}-mcp`],
    env: {},
    approval: 'allow',
    toolCallTimeoutMs: 60_000,
    startupTimeoutMs: 30_000,
    reconnect: { enabled: true, initialDelayMs: 500, maxDelayMs: 30_000, maxAttempts: 10 },
    enabledTools: [tool('a_tool').rawName],
    injectInstructions: true,
  }
}

function status(id: string, name: string, enabled: boolean): McpServerStatus {
  return {
    id,
    name,
    transport: 'stdio',
    state: enabled ? 'ready' : 'disabled',
    toolCount: enabled ? 1 : 0,
    tools: enabled ? [tool('a_tool')] : [],
    allTools: enabled ? [tool('a_tool'), tool('b_tool')] : [],
    reconnectCount: 0,
  }
}

let configs: McpServerConfig[]
let calls: Array<{ cmd: string; args: any }>

async function installInvoke() {
  const core = await import('@tauri-apps/api/core')
  vi.mocked(core.invoke).mockImplementation((async (cmd: string, args?: any) => {
    calls.push({ cmd, args })
    if (cmd === 'cmd_mcp_list') {
      return {
        configs,
        statuses: configs.map((c) => status(c.id, c.name, c.enabled)),
        conflicts: [] as McpConflict[],
        epoch: 1,
      }
    }
    if (cmd === 'cmd_mcp_set_enabled') {
      const target = configs.find((c) => c.id === args.id)
      if (target) target.enabled = args.enabled
      return { ok: true }
    }
    if (cmd === 'cmd_mcp_remove') {
      configs = configs.filter((c) => c.id !== args.id)
      return { ok: true }
    }
    if (cmd === 'cmd_mcp_reload') {
      return { ok: true }
    }
    if (cmd === 'cmd_mcp_upsert') {
      return { ok: true, id: args.config.id }
    }
    return undefined
  }) as never)
}

async function render() {
  const host = document.createElement('div')
  document.body.appendChild(host)
  const root = createRoot(host)
  await act(async () => root.render(<McpSettings />))
  await act(async () => {})
  return {
    host,
    async unmount() {
      await act(async () => root.unmount())
      host.remove()
    },
  }
}

beforeEach(async () => {
  ;(window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {}
  document.body.innerHTML = ''
  configs = [config('srv1', 'blender'), config('srv2', 'weather', false)]
  calls = []
  await installInvoke()
  vi.mocked(MessageBox.propt).mockClear()
  vi.mocked(MessageBox.propt).mockResolvedValue(true)
})

afterEach(() => {
  delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__
})

it('卡片网格：一台服务器一张卡，显示名称 / 命令 / 工具数，停用的是「未启用」', async () => {
  const { host, unmount } = await render()

  const cards = host.querySelectorAll<HTMLElement>('.mcp-grid .mcp-card')
  expect(cards).toHaveLength(2)

  const first = cards[0]
  expect(first.querySelector('.mcp-card-name')?.textContent).toBe('blender')
  expect(first.querySelector('.mcp-card-target')?.textContent).toBe('npx -y blender-mcp')
  // 已启用 1 / 服务器提供 2
  expect(first.querySelector('.mcp-card-tools')?.textContent).toBe('1/2 工具启用')
  expect(first.querySelector('.mcp-capsule')?.textContent).toContain('已连接')

  const second = cards[1]
  expect(second.querySelector('.mcp-capsule')?.textContent).toContain('未启用')
  await unmount()
})

it('卡片底部开关：走 cmd_mcp_set_enabled 并刷新列表', async () => {
  const { host, unmount } = await render()

  const toggle = host.querySelector<HTMLInputElement>(
    '.mcp-card .mcp-card-footer .virlen-toggle input',
  )!
  expect(toggle.checked).toBe(true)

  await act(async () => toggle.click())
  await act(async () => {})

  const setCall = calls.find((c) => c.cmd === 'cmd_mcp_set_enabled')
  expect(setCall?.args).toEqual({ id: 'srv1', enabled: false })
  // 写操作之后必须重新拉列表（界面不能凭自己猜）
  expect(calls.filter((c) => c.cmd === 'cmd_mcp_list').length).toBeGreaterThanOrEqual(2)
  await unmount()
})

it('点卡片打开编辑弹窗：能看到运行状态与「删除 MCP / 重连」', async () => {
  const { host, unmount } = await render()

  await act(async () => host.querySelector<HTMLButtonElement>('.mcp-card-open')!.click())

  expect(document.querySelector('.modal-content')).not.toBeNull()
  // 弹窗标题 = 服务器名
  expect(document.querySelector('.modal-header h3')?.textContent).toBe('blender')
  // 诊断（原先在列表行的展开面板里）
  expect(document.querySelector('.mcp-diagnostics')?.textContent).toContain('运行状态')
  expect(document.querySelector('.mcp-diag-list')?.textContent).toContain('启动命令')
  expect(document.querySelector('.mcp-footer-delete')).not.toBeNull()

  // 重连：cmd_mcp_reload(id)
  const reconnect = Array.from(
    document.querySelectorAll<HTMLButtonElement>('.mcp-diagnostics .link-btn'),
  )[0]
  await act(async () => reconnect.click())
  expect(calls.find((c) => c.cmd === 'cmd_mcp_reload')?.args).toEqual({ id: 'srv1' })
  await unmount()
})

it('弹窗里的删除：确认后走 cmd_mcp_remove 并关闭弹窗；取消则不发请求', async () => {
  const { host, unmount } = await render()

  await act(async () => host.querySelector<HTMLButtonElement>('.mcp-card-open')!.click())

  // 取消 → 不发 remove
  vi.mocked(MessageBox.propt).mockResolvedValueOnce(false)
  await act(async () => document.querySelector<HTMLButtonElement>('.mcp-footer-delete')!.click())
  expect(calls.some((c) => c.cmd === 'cmd_mcp_remove')).toBe(false)

  // 确认 → 发 remove + 弹窗关闭
  await act(async () => document.querySelector<HTMLButtonElement>('.mcp-footer-delete')!.click())
  await act(async () => {})
  expect(calls.find((c) => c.cmd === 'cmd_mcp_remove')?.args).toEqual({ id: 'srv1' })
  expect(document.querySelector('.modal-content')).toBeNull()
  await unmount()
})
