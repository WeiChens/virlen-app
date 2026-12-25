// @vitest-environment node
/**
 * 新对话页（还没有会话行）攒下的自动继续配置 → 新建会话时落到 `Session.autoContinue`。
 *
 * 回归（用户报「新会话无法设置自动回应的配置」）：欢迎页的自动继续入口（也就是 AI 自动回应的
 * 开关入口）原本是禁用的 —— 得先发一条消息建会话才设得上。现在欢迎页也能设，配置暂存在
 * `chatState.selectAutoContinue`，建会话时带进去；**用后即复位成默认** —— 开着自动继续 =
 * AI 可自动回应并自动批准授权，不能让下一次「新对话」在用户没重新看的情况下沿用。
 */
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Session } from '@/types'
import { DEFAULT_SESSION_PARAMS } from '@/types'

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(() => Promise.resolve(() => {})),
}))

import { chatState, sessionStore } from '@/ui/store'
import { defaultAutoContinue } from '@/domain/chat/auto-continue'
import { applyNewSessionPendingConfig } from '@/services/chat-service'

const created: string[] = []

function seed(over: Partial<Session> = {}): Session {
  const id = `s-new-auto-${created.length}-${Math.random().toString(36).slice(2, 8)}`
  const session: Session = {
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
  }
  sessionStore.saveSession(session)
  created.push(id)
  return session
}

afterEach(() => {
  sessionStore.deleteSessions(created.splice(0))
  chatState.setValue('selectAutoContinue', defaultAutoContinue())
  chatState.setValue('selectReasoningEffort', '')
})

describe('新对话页攒下的配置落到新建会话', () => {
  it('暂存是默认时：新建会话仍是默认（关 / 30 / 空串）', () => {
    expect(defaultAutoContinue()).toEqual({
      enabled: false,
      maxRounds: 30,
      stopPrompt: '',
    })
    const session = seed()
    applyNewSessionPendingConfig(session)
    expect(sessionStore.getSession(session.id)?.autoContinue).toEqual({
      enabled: false,
      maxRounds: 30,
      stopPrompt: '',
    })
  })

  it('暂存的开关 / 次数 / 结束条件 + 推理强度：写进新建会话，随后暂存复位（下一次新对话不沿用）', () => {
    chatState.setValue('selectAutoContinue', {
      enabled: true,
      maxRounds: 12,
      stopPrompt: '先回答完我的问题',
    })
    chatState.setValue('selectReasoningEffort', 'high')
    const session = seed()
    applyNewSessionPendingConfig(session)

    const saved = sessionStore.getSession(session.id)
    expect(saved?.autoContinue).toEqual({
      enabled: true,
      maxRounds: 12,
      stopPrompt: '先回答完我的问题',
    })
    expect(saved?.params.reasoningEffort).toBe('high')
    // 用后即复位：下一个新会话仍是默认（关 / 30 / 空串）
    expect(chatState.value.selectAutoContinue).toEqual(defaultAutoContinue())
  })
})
