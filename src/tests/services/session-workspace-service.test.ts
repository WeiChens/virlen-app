// @vitest-environment node
/**
 * 会话工作目录切换（`services/session-workspace-service`）—— 桌面端右键菜单的唯一落点。
 *
 * 这个函数只在「目录真的换了」时才做两件额外的事（都是**用户可见**的后果，必须钉住）：
 * 1. 重读项目规则里的提示词（`assembleAgentPrompt`）—— 不重读，模型会按**上一个项目**的
 *    `AGENTS.md` 干活；用户手工改过提示词时**不重写**（那是他的文本，不是我们的快照）；
 * 2. 把 workspace / systemPrompt 写回会话内存（侧边栏树、`@` 补全、下一轮引擎请求都读它）。
 *
 * 落库不在这里：core 的命令已经写过一次（`cmd_switch_session_workspace`），前端再写一遍
 * 就会让两份快照有机会不一致。
 */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { Session } from '@/types'

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }))

vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }))

const store = vi.hoisted(() => ({
  session: undefined as Session | undefined,
  update: vi.fn(),
  agents: new Map<string, { id: string; name: string }>(),
}))

vi.mock('@/ui/store', () => ({
  sessionStore: {
    getSession: () => store.session,
    updateSession: store.update,
  },
  agentStore: {
    getAgent: (id: string) => store.agents.get(id),
  },
}))

const assemble = vi.hoisted(() => vi.fn())
vi.mock('@/services/agent-service', () => ({
  assembleAgentPrompt: assemble,
}))

import { switchSessionWorkspace } from '@/services/session-workspace-service'

function sessionOf(patch: Partial<Session> = {}): Session {
  return {
    id: 's1',
    title: 't',
    messages: [],
    providerConfigId: 'p',
    modelId: 'm',
    systemPrompt: '- Current working directory: E:/old',
    params: {},
    createdAt: 1,
    updatedAt: 1,
    pinned: false,
    archived: false,
    tags: [],
    workspace: 'E:/old',
    agentId: 'a1',
    ...patch,
  } as Session
}

beforeEach(() => {
  invokeMock.mockReset()
  store.update.mockReset()
  assemble.mockReset()
  store.session = sessionOf()
  store.agents.clear()
  store.agents.set('a1', { id: 'a1', name: '开发' })
})

describe('switchSessionWorkspace', () => {
  it('真的换了目录 → 按新目录重读项目规则，并把 workspace / 提示词写回会话', async () => {
    invokeMock.mockResolvedValue({
      from: 'E:/old',
      to: 'E:/new',
      changed: true,
      systemPrompt: '- Current working directory: E:/new',
    })
    assemble.mockResolvedValue('# 新项目的规则')

    const res = await switchSessionWorkspace('s1', 'E:/new')

    expect(invokeMock).toHaveBeenCalledWith('cmd_switch_session_workspace', {
      sessionId: 's1',
      path: 'E:/new',
    })
    expect(assemble).toHaveBeenCalledWith(
      expect.objectContaining({ id: 'a1' }),
      'E:/new',
    )
    expect(store.update).toHaveBeenCalledWith('s1', {
      workspace: 'E:/new',
      systemPrompt: '# 新项目的规则',
    })
    expect(res).toEqual({ from: 'E:/old', to: 'E:/new', changed: true })
  })

  it('用户手工改过提示词 → 不重写（只搬目录，提示词仍是 core 改好的那一行）', async () => {
    store.session = sessionOf({ systemPromptManuallyEdited: true })
    invokeMock.mockResolvedValue({
      from: 'E:/old',
      to: 'E:/new',
      changed: true,
      systemPrompt: '手动写的提示词',
    })

    await switchSessionWorkspace('s1', 'E:/new')

    expect(assemble).not.toHaveBeenCalled()
    expect(store.update).toHaveBeenCalledWith('s1', {
      workspace: 'E:/new',
      systemPrompt: '手动写的提示词',
    })
  })

  it('同一目录（changed=false）→ 不重读提示词，只确认一次', async () => {
    invokeMock.mockResolvedValue({
      from: 'E:/old',
      to: 'E:/old',
      changed: false,
      systemPrompt: '- Current working directory: E:/old',
    })

    const res = await switchSessionWorkspace('s1', 'E:/old')

    expect(assemble).not.toHaveBeenCalled()
    expect(res.changed).toBe(false)
    expect(store.update).toHaveBeenCalledWith('s1', {
      workspace: 'E:/old',
      systemPrompt: '- Current working directory: E:/old',
    })
  })

  it('组装失败不回滚「目录已经换好」：提示词退回 core 改好那一行', async () => {
    invokeMock.mockResolvedValue({
      from: 'E:/old',
      to: 'E:/new',
      changed: true,
      systemPrompt: '- Current working directory: E:/new',
    })
    assemble.mockRejectedValue(new Error('读不到环境信息'))

    await switchSessionWorkspace('s1', 'E:/new')

    expect(store.update).toHaveBeenCalledWith('s1', {
      workspace: 'E:/new',
      systemPrompt: '- Current working directory: E:/new',
    })
  })

  it('会话在切换途中被删掉 → 不碰 store（库那边已经落好了）', async () => {
    store.session = undefined
    invokeMock.mockResolvedValue({
      from: null,
      to: 'E:/new',
      changed: true,
      systemPrompt: 'p',
    })

    const res = await switchSessionWorkspace('s1', 'E:/new')

    expect(store.update).not.toHaveBeenCalled()
    expect(res).toEqual({ from: null, to: 'E:/new', changed: true })
  })
})
