// @vitest-environment node
/**
 * 自动继续（auto-continue）的三个新事件在前端事件处理器的落点（与 Rust emit 点同名同载荷）：
 *  - `user_message_created`：引擎注入的「继续」用户消息（引擎已落库）→ 同步进会话内存；
 *  - `context_compressed`：自动继续压缩产出的 summary 消息 → 同步进会话内存；
 *  - `auto_continue`：裁决结果 / 停止原因 → 只做埋点，不动消息。
 *
 * 为什么必须进内存：下一次发送的 `options.messages` 就是界面这份列表 —— 少了 summary，
 * 模型下一轮看到的仍是压缩前的旧上下文；少了「继续」，界面也看不到自己「说过」这句话。
 */
import { describe, it, expect, vi, afterEach } from 'vitest'
import type { Message, Session } from '@/types'
import { DEFAULT_SESSION_PARAMS } from '@/types'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(() => Promise.resolve()) }))

import { sessionStore } from '@/ui/store/sessionStore'
import { dropSessionRuntime } from '@/ui/store/sessionRuntimeStore'
import { createEventHandler } from '@/services/chat/event-handler'

const created: string[] = []

function seed(): string {
  const id = `s-auto-continue-${created.length}-${Math.random().toString(36).slice(2, 8)}`
  const session: Session = {
    id,
    title: 't',
    messages: [],
    providerConfigId: '',
    modelId: '',
    systemPrompt: '',
    params: { ...DEFAULT_SESSION_PARAMS },
    createdAt: 0,
    updatedAt: 0,
    pinned: false,
    tags: [],
  }
  sessionStore.saveSession(session)
  created.push(id)
  return id
}

afterEach(() => {
  dropSessionRuntime(created)
  sessionStore.deleteSessions(created.splice(0))
})

function continueMessage(): Message {
  return {
    id: 'u-continue-1',
    role: 'user',
    content: '继续',
    timestamp: 2,
    uiData: { autoContinue: true, round: 1 },
  }
}

function summaryMessage(): Message {
  return {
    id: 'sum-1',
    role: 'summary',
    content: '## Earlier summary\n…',
    timestamp: 3,
    uiData: { compressMode: 'prune', contextTokens: 1234 },
  }
}

describe('自动继续事件', () => {
  it('user_message_created：把「继续」消息加进会话内存并触发重绘', () => {
    const id = seed()
    const updates: string[] = []
    const handler = createEventHandler(
      id,
      {} as never,
      { onMessagesUpdate: (sid) => updates.push(sid) },
    )

    handler({ type: 'user_message_created', data: { message: continueMessage() } })

    const messages = sessionStore.getSession(id)?.messages ?? []
    expect(messages).toHaveLength(1)
    expect(messages[0].id).toBe('u-continue-1')
    expect(messages[0].role).toBe('user')
    expect(messages[0].content).toBe('继续')
    expect(messages[0].uiData).toEqual({ autoContinue: true, round: 1 })
    expect(updates).toEqual([id])
  })

  it('context_compressed：把 summary 消息加进会话内存并触发重绘', () => {
    const id = seed()
    const updates: string[] = []
    const handler = createEventHandler(
      id,
      {} as never,
      { onMessagesUpdate: (sid) => updates.push(sid) },
    )

    handler({
      type: 'context_compressed',
      data: {
        message: summaryMessage(),
        mode: 'prune',
        contextTokens: 1234,
        beforeTokens: 150000,
        omittedChars: 9000,
      },
    })

    const messages = sessionStore.getSession(id)?.messages ?? []
    expect(messages).toHaveLength(1)
    expect(messages[0].role).toBe('summary')
    expect(messages[0].id).toBe('sum-1')
    expect(updates).toEqual([id])
  })

  it('载荷缺 message → 直接忽略（不进内存、不重绘）', () => {
    const id = seed()
    const updates: string[] = []
    const handler = createEventHandler(
      id,
      {} as never,
      { onMessagesUpdate: (sid) => updates.push(sid) },
    )

    handler({ type: 'user_message_created', data: {} })
    handler({ type: 'context_compressed', data: { mode: 'raw' } })

    expect(sessionStore.getSession(id)?.messages ?? []).toHaveLength(0)
    expect(updates).toEqual([])
  })

  it('auto_continue：只做埋点，不动消息', () => {
    const id = seed()
    const updates: string[] = []
    const handler = createEventHandler(
      id,
      {} as never,
      { onMessagesUpdate: (sid) => updates.push(sid) },
    )

    handler({
      type: 'auto_continue',
      data: {
        round: 1,
        status: 'continue',
        action: 'continue',
        progress: 'mid_task',
        compressMode: 'prune',
        reason: '还在中途',
      },
    })

    expect(sessionStore.getSession(id)?.messages ?? []).toHaveLength(0)
    expect(updates).toEqual([])
  })
})
