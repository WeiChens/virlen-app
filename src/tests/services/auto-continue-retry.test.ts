// @vitest-environment node
/**
 * 自动继续「会话配置改动后的自动续跑」（`retryAutoContinueAfterSettingsChange`）。
 *
 * 回归背景（2026-12-23 用户报）：引擎只在**停止点**现读会话级配置（`auto_continue.rs`）。会话停下来之后
 * 用户在浮层里把结束条件提示词改成「回答了五个问题为止」—— 没有下一个停止点 → 「设了却没继续」
 * （会话行里的 `autoContinue.stopPrompt` 比那次停止点裁决晚 89 秒）。
 *
 * 现在：会话级配置改动 → 前端先 flush 会话元数据（引擎现读会话行）→ 调 `agent_retry_from_stop_point`
 * → 引擎按新配置重判一次。这里只用假 `invoke` 验前端这一侧：预检闸、会话隔离（每个会话各看自己的
 * 开关）、参数形状（`messages: []`，历史由引擎读库）、以及「引擎没真的重判时不许走正常轮次收尾」
 * （否则会冒出一条「AI 回复完成」托盘通知）。
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import type { Session } from '@/types'
import { DEFAULT_SESSION_PARAMS } from '@/types'

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(() => Promise.resolve(() => {})),
}))

import { sessionStore, sessionRuntimeState } from '@/ui/store'
import {
  dropSessionRuntime,
  getSessionRuntime,
  updateSessionRuntime,
} from '@/ui/store/sessionRuntimeStore'
import { retryAutoContinueAfterSettingsChange } from '@/services/chat-service'

const created: string[] = []

function seed(over: Partial<Session> = {}): string {
  const id = `s-auto-retry-${created.length}-${Math.random().toString(36).slice(2, 8)}`
  sessionStore.saveSession({
    id,
    title: 't',
    messages: [],
    providerConfigId: 'p1',
    modelId: 'm1',
    systemPrompt: '',
    params: { ...DEFAULT_SESSION_PARAMS },
    createdAt: 0,
    updatedAt: 0,
    pinned: false,
    tags: [],
    ...over,
  })
  created.push(id)
  return id
}

/** 会话级自动继续配置（默认：关 / 30 / 空串） */
function prefs(over: Partial<NonNullable<Session['autoContinue']>> = {}) {
  return { enabled: true, maxRounds: 30, stopPrompt: '', ...over }
}

/** 本次测试里 `agent_retry_from_stop_point` 的调用（取 options） */
function retryOptions(): any[] {
  return vi
    .mocked(invoke)
    .mock.calls.filter((c) => c[0] === 'agent_retry_from_stop_point')
    .map((c) => (c[1] as any)?.options)
}

beforeEach(() => {
  vi.mocked(invoke).mockReset()
})

afterEach(() => {
  dropSessionRuntime(created)
  sessionStore.deleteSessions(created.splice(0))
})

describe('会话配置改动后的自动续跑', () => {
  it('该会话开关关着：不发重判 IPC（但仍把会话行写出去 —— 正在跑的 run 下一个停止点才现读得到「关了」）', async () => {
    const id = seed()
    await retryAutoContinueAfterSettingsChange(id)
    expect(retryOptions()).toHaveLength(0)
    expect(
      vi.mocked(invoke).mock.calls.some((c) => c[0] === 'cmd_upsert_session'),
    ).toBe(true)
    expect(getSessionRuntime(id).working).toBe(false)
  })

  it('会话隔离：开关只对所在会话生效（别的会话开着不影响本会话）', async () => {
    const off = seed() // 本会话默认关
    seed({ autoContinue: prefs() }) // 另一个会话开着
    await retryAutoContinueAfterSettingsChange(off)
    expect(retryOptions()).toHaveLength(0)
    expect(getSessionRuntime(off).working).toBe(false)
  })

  it('会话在忙 / 暂停 / 压缩中 / 无模型：不发重判请求', async () => {
    const id = seed({ autoContinue: prefs() })
    updateSessionRuntime(id, { working: true })
    await retryAutoContinueAfterSettingsChange(id)
    expect(retryOptions()).toHaveLength(0)

    updateSessionRuntime(id, { working: false, paused: true })
    await retryAutoContinueAfterSettingsChange(id)
    expect(retryOptions()).toHaveLength(0)

    updateSessionRuntime(id, { paused: false })
    sessionRuntimeState.setCompacting(id, true)
    await retryAutoContinueAfterSettingsChange(id)
    expect(retryOptions()).toHaveLength(0)

    const noModel = seed({
      modelId: '',
      providerConfigId: '',
      autoContinue: prefs(),
    })
    await retryAutoContinueAfterSettingsChange(noModel)
    expect(retryOptions()).toHaveLength(0)
  })

  it('该会话开关开着 + 空闲：先把会话元数据 flush 落库，再调 agent_retry_from_stop_point（历史传空）', async () => {
    const id = seed({ autoContinue: prefs() })
    // 旧错误条：正常收尾（`finishWorking`）会把它清掉；走「安静摆下」分支则不会动
    updateSessionRuntime(id, { error: '旧错误' })
    vi.mocked(invoke).mockImplementation(async (cmd: string) =>
      cmd === 'agent_retry_from_stop_point' ? true : undefined,
    )
    await retryAutoContinueAfterSettingsChange(id)

    const options = retryOptions()
    expect(options).toHaveLength(1)
    expect(options[0].sessionId).toBe(id)
    expect(options[0].session.id).toBe(id)
    expect(options[0].session.autoContinue).toMatchObject({ enabled: true, maxRounds: 30 })
    expect(options[0].messages).toEqual([])
    expect(options[0].enableTools).toBe(true)
    // 引擎重判前必须先把会话行写完（现在引擎现读会话行）
    const cmds = vi.mocked(invoke).mock.calls.map((c) => c[0])
    const flushIdx = cmds.lastIndexOf('cmd_upsert_session')
    const retryIdx = cmds.indexOf('agent_retry_from_stop_point')
    expect(flushIdx).toBeGreaterThanOrEqual(0)
    expect(flushIdx).toBeLessThan(retryIdx)
    // 真的重判了 → 走正常轮次收尾（working 落回、旧错误条清掉）
    expect(getSessionRuntime(id).working).toBe(false)
    expect(getSessionRuntime(id).error).toBeNull()
  })

  it('引擎回 false（没停在停止点）：安静收起，不走正常收尾', async () => {
    const id = seed({ autoContinue: prefs() })
    updateSessionRuntime(id, { error: '旧错误' })
    vi.mocked(invoke).mockResolvedValue(undefined)
    await retryAutoContinueAfterSettingsChange(id)

    expect(retryOptions()).toHaveLength(1)
    expect(getSessionRuntime(id).working).toBe(false)
    expect(getSessionRuntime(id).error).toBe('旧错误')
  })

  it('有 run 快照（暂停态挂在工具步骤上）：不是停止点 → 不重判', async () => {
    const id = seed({ autoContinue: prefs() })
    vi.mocked(invoke).mockImplementation(async (cmd: string) =>
      cmd === 'agent_get_run_snapshot'
        ? { assistantMessageId: 'a1', steps: [], round: 1, createdAt: 0, paused: true }
        : undefined,
    )
    await retryAutoContinueAfterSettingsChange(id)
    expect(retryOptions()).toHaveLength(0)
  })
})
