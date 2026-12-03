// @vitest-environment node
/**
 * 上下文压缩的**取消**（`services/chat/flow.ts::cancelCompress` + `compressContext` 的 cancelled 分支）。
 *
 * 回归（2026-12 用户报）：压缩一旦开始就只能等 —— 命令层给 `compress::compress` 传的是
 * `&CancellationToken::new()`（**孤儿令牌**，没有任何人能置位），AI 摘要卡住时用户没有出口。
 * 现在：Rust 侧压缩有自己的令牌表（`AgentEngine::begin_compress` / `cancel_compress`），
 * 前端下发后 provider 的 `select!` 立即返回「压缩已取消」。
 *
 * 本文件守两条口径：
 * 1. **非失败结局不写错误条** —— 取消（`MSG_COMPRESS_CANCELLED`）与「收益不足、跳过」
 *    （`MSG_COMPRESS_SKIPPED`）都不写 `sessionRuntime.error` / `chatState.error`
 *    （错误条会跨会话长留存，切回会话还在说「压缩失败」），只留一条埋点；
 * 2. **取消下发到引擎**（sessionId 原样）且 `compacting` 一定复位 —— 环上的「正在压缩」不能停在半路。
 *
 * 为什么 mock `@/services/chat/common`：真实 `getEngine()` 直连 Rust（`cmd_cancel_compress`），
 * 本文件要验的是「取消怎么归类、状态怎么收」，不是 IPC 本身。
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Message, Session } from '@/types'
import { DEFAULT_SESSION_PARAMS } from '@/types'

const { engine, invokeMock } = vi.hoisted(() => ({
  engine: { compressContext: vi.fn(), cancelCompress: vi.fn() },
  invokeMock: vi.fn(),
}))

vi.mock('@/services/chat/common', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/services/chat/common')>()
  // 压缩与取消同走一个引擎适配器（真实实现里两者都是 rustEngine）
  return { ...actual, getEngine: () => engine, getCompressEngine: () => engine }
})

vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }))

vi.mock('@/infrastructure/sessionRepo', () => ({
  sessionRepo: {
    getMessagePage: vi.fn(async () => ({
      messages: [],
      hasMore: false,
      oldestRowid: null,
    })),
    saveDiff: vi.fn(),
    persistSession: vi.fn(async () => undefined),
    deleteSessions: vi.fn(async () => undefined),
  },
}))

import { cancelCompress, compressContext } from '@/services/chat/flow'
import { MSG_COMPRESS_CANCELLED } from '@/services/chat/compress-cancel'
import { MSG_COMPRESS_SKIPPED } from '@/services/chat/compress-skip'
import {
  chatState,
  dropSessionRuntime,
  getSessionRuntime,
  sessionStore,
} from '@/ui/store'

const SID = 's-cancel'

function makeSession(id: string, messages: Message[]): Session {
  return {
    id,
    title: '取消压缩测试',
    messages,
    providerConfigId: 'p1',
    modelId: 'm1',
    systemPrompt: 'SP',
    params: { ...DEFAULT_SESSION_PARAMS },
    createdAt: Date.now(),
    updatedAt: Date.now(),
    pinned: false,
    tags: [],
  }
}

function msg(id: string, role: Message['role'], content: string): Message {
  return { id, role, content, timestamp: Date.now() }
}

beforeEach(() => {
  vi.clearAllMocks()
  sessionStore.saveSession(
    makeSession(SID, [msg('u1', 'user', 'hi'), msg('a1', 'assistant', 'hello')]),
  )
  vi.spyOn(sessionStore, 'ensureAllMessagesLoaded').mockResolvedValue(undefined)
  chatState.setValue('currentSessionId', SID)
  chatState.setValue('error', null)
  invokeMock.mockResolvedValue(undefined)
})

afterEach(() => {
  chatState.setValue('currentSessionId', null)
  chatState.setValue('error', null)
  sessionStore.deleteSessions([SID])
  dropSessionRuntime([SID])
  vi.restoreAllMocks()
})

describe('cancelCompress —— 取消下发', () => {
  it('把 sessionId 原样交给引擎（没有在跑的压缩时是 no-op，不抛）', async () => {
    engine.cancelCompress.mockResolvedValue(undefined)

    await expect(cancelCompress(SID)).resolves.toBeUndefined()

    expect(engine.cancelCompress).toHaveBeenCalledWith(SID)
  })

  it('空 sessionId 不下发', async () => {
    await cancelCompress('')
    expect(engine.cancelCompress).not.toHaveBeenCalled()
  })
})

describe('compressContext —— 取消 / 收益不足都不落错误条', () => {
  it('引擎以统一文案返回 → 结果是 cancelled，错误条与 runtime.error 都保持干净', async () => {
    engine.compressContext.mockRejectedValue(new Error(MSG_COMPRESS_CANCELLED))

    await expect(compressContext(SID)).resolves.toBe('cancelled')

    expect(chatState.value.error).toBeNull()
    expect(getSessionRuntime(SID).error).toBeNull()
    expect(getSessionRuntime(SID).compacting).toBe(false)
    // 取消发生在拿到结果之前：历史原样
    expect(sessionStore.getSession(SID)?.messages).toHaveLength(2)
  })

  it('压缩中取消 → 期间 compacting 为 true，结束后复位（环上的「正在压缩」不能停在半路）', async () => {
    let rejectCompress: ((e: unknown) => void) | null = null
    engine.compressContext.mockImplementation(
      () =>
        new Promise((_resolve, reject) => {
          rejectCompress = reject
        }),
    )

    const running = compressContext(SID)
    // 让 compressContext 跑到引擎调用（`ensureAllMessagesLoaded` 是已 mock 的微任务）
    await Promise.resolve()
    await Promise.resolve()
    expect(getSessionRuntime(SID).compacting).toBe(true)

    // 用户点 token 环 → 下发取消；Rust 那边随后让请求以「压缩已取消」返回
    await cancelCompress(SID)
    expect(engine.cancelCompress).toHaveBeenCalledWith(SID)
    rejectCompress!(new Error(MSG_COMPRESS_CANCELLED))

    await expect(running).resolves.toBe('cancelled')
    expect(getSessionRuntime(SID).compacting).toBe(false)
    expect(chatState.value.error).toBeNull()
  })

  it('对照：真失败仍是 failed（进错误条），与取消分开', async () => {
    engine.compressContext.mockRejectedValue(new Error('API Error (500)'))

    await expect(compressContext(SID)).resolves.toBe('failed')

    expect(chatState.value.error).toContain('压缩失败：')
  })

  it('收益不足（skipped）同样不落错误条：这不是失败，只是自动压缩的前置判断', async () => {
    engine.compressContext.mockRejectedValue(new Error(MSG_COMPRESS_SKIPPED))

    await expect(compressContext(SID, undefined, undefined, 200_000)).resolves.toBe('skipped')

    expect(chatState.value.error).toBeNull()
    expect(getSessionRuntime(SID).error).toBeNull()
    expect(getSessionRuntime(SID).compacting).toBe(false)
    // 没有模型调用、也没有改历史
    expect(sessionStore.getSession(SID)?.messages).toHaveLength(2)
  })
})
