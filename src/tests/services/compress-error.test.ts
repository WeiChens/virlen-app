// @vitest-environment node
/**
 * 上下文压缩失败的**出口**（`services/chat/flow.ts::compressContext`）。
 *
 * 回归（2026-12 用户报）：AI 摘要中途失败（上游 400 / 网络断 / 没有可用连接）时压缩「直接停了」——
 * 失败只弹一条 2 秒 toast，既不写会话级错误条也不留任何界面痕迹，用户既不知道原因也不知道
 * 压缩已经结束。现在：`reportChatError` 出文案 + 埋点（`source = compress`），
 * `publishChatError` 写 `sessionRuntime.error`（当前会话同时点亮 `chatState.error` → ErrorBanner）。
 *
 * 为什么 mock `@/services/chat/common`：真实 `getCompressEngine()` 会拉起 Rust 引擎
 * （`cmd_compress_context`），本文件要验的是「引擎报错之后怎么告知用户」这条分支本身。
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Message, Session } from '@/types'
import { DEFAULT_SESSION_PARAMS } from '@/types'

const { engine, invokeMock } = vi.hoisted(() => ({
  engine: { compressContext: vi.fn() },
  invokeMock: vi.fn(),
}))

vi.mock('@/services/chat/common', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/services/chat/common')>()
  return { ...actual, getCompressEngine: () => engine }
})

// 其余命令（埋点 / 会话元数据）一律成功；只有整批回写那一支由用例决定成败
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

import { compressContext } from '@/services/chat/flow'
import {
  chatState,
  dropSessionRuntime,
  getSessionRuntime,
  sessionStore,
} from '@/ui/store'

const SID = 's-compress'

function makeSession(id: string, messages: Message[]): Session {
  return {
    id,
    title: '压缩测试',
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

/** 触发一次压缩（`events` 缺省 = token 环那种「没有 run 级事件」的调用方）；返回结局 */
async function compress() {
  return await compressContext(SID)
}

beforeEach(() => {
  vi.clearAllMocks()
  sessionStore.saveSession(
    makeSession(SID, [msg('u1', 'user', 'hi'), msg('a1', 'assistant', 'hello')]),
  )
  // 压缩前置：全量历史（真实实现会走 IPC 分页，单测里与失败出口无关）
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

describe('compressContext —— 失败必须落到错误条', () => {
  it('引擎报错 → 错误条拿到「压缩失败：<原因>」，compacting 复位，且不向上抛', async () => {
    engine.compressContext.mockRejectedValue(
      new Error('API Error (400): context_length_exceeded'),
    )

    // 返回 'failed'（与「取消」分开：取消是 'cancelled'，见 compress-cancel.test.ts）
    await expect(compress()).resolves.toBe('failed')

    const shown = chatState.value.error
    expect(shown).toContain('压缩失败：')
    expect(shown).toContain('API Error (400)')
    // 跨会话留存的那一份（切回会话时由 handleSelectSession 复原 / 手机端 runtime DTO 也读它）
    expect(getSessionRuntime(SID).error).toBe(shown)
    // 失败也是「压缩已结束」：环上的「正在压缩」必须收
    expect(getSessionRuntime(SID).compacting).toBe(false)
    // 消息列表没有被半途改坏
    expect(sessionStore.getSession(SID)?.messages).toHaveLength(2)
  })

  it('失败发生在非当前会话 → 只写 runtime，不点亮当前会话的错误条', async () => {
    chatState.setValue('currentSessionId', 'another-session')
    engine.compressContext.mockRejectedValue(new Error('连接失败'))

    await compress()

    expect(getSessionRuntime(SID).error).toContain('压缩失败：')
    expect(chatState.value.error).toBeNull()
  })

  it('压缩成功但落库失败 → 错误条换成「压缩结果保存失败」，内存已是压缩后', async () => {
    const summary = msg('sum-1', 'summary', '摘要正文')
    engine.compressContext.mockResolvedValue({ messages: [summary] })
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === 'cmd_replace_session_messages') throw new Error('磁盘已满')
      return undefined
    })

    await compress()

    expect(chatState.value.error).toContain('压缩结果保存失败：')
    expect(chatState.value.error).toContain('磁盘已满')
    expect(sessionStore.getSession(SID)?.messages).toEqual([summary])
  })
})
