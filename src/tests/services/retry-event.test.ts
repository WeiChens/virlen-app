// @vitest-environment node
/**
 * 「请求失败，正在重试」提示（`retrying` 事件）与重试次数的设置口径。
 *
 * 背景（2026-12 用户需求）：模型请求失败后**先不抛异常**，按设置重试（默认 3 次、每次间隔
 * 4 秒），期间界面必须有「在重试」的提示 —— 否则这 12 秒里用户只看到 AI 不吭声，分不清
 * 是在生成还是上游报错。四条口径：
 *
 *  ① `retrying` 只点亮 `sessionRuntime.retrying`，**不写 error**：它不是失败（重试成功就
 *    什么都不该留下），写进错误条会变成跨会话长留存的过期气泡。
 *  ② 任何后续事件都说明这次重试已经过去（拿到响应 / 又失败 / 整轮结束）→ 立刻清空。
 *  ③ 次数校正在 0–10，空值 / 非法回默认 3（Rust 侧按同一个键再校正一次）。
 *  ④ 余额不足的文案是「人话首行 + 原文第二行」：错误条只显首行，详情弹窗里原文一字不少。
 */
import { beforeEach, describe, expect, it } from 'vitest'
import type { Session } from '@/types'
import { DEFAULT_SESSION_PARAMS } from '@/types'
import { chatState, getSessionRuntime, sessionStore } from '@/ui/store'
import { createEventHandler } from '@/services/chat/event-handler'
import { reportChatError } from '@/services/chat/report-error'
import {
  DEFAULT_MODEL_RETRY_COUNT,
  normalizeModelRetryCount,
} from '@/domain/provider/retry'

const SID = 's-retry'

function seed(id: string): void {
  const now = Date.now()
  sessionStore.saveSession({
    id,
    title: `t-${id}`,
    messages: [],
    providerConfigId: 'p1',
    modelId: 'm1',
    systemPrompt: '',
    params: { ...DEFAULT_SESSION_PARAMS },
    createdAt: now,
    updatedAt: now,
    pinned: false,
    archived: false,
    tags: [],
  } as unknown as Session)
}

/** 造一个绑定了该会话 runtime 的事件处理器（`flow` 里的用法同形） */
function handler() {
  return createEventHandler(SID, getSessionRuntime(SID))
}

describe('retrying 事件', () => {
  beforeEach(() => {
    seed(SID)
    chatState.setValue('currentSessionId', SID)
    chatState.setValue('error', null)
    getSessionRuntime(SID).retrying = null
  })

  it('点亮重试提示，但不写错误条', () => {
    handler()({
      type: 'retrying',
      data: { attempt: 1, max: 3, delayMs: 4000, error: 'API Error (500): boom' },
    })

    expect(getSessionRuntime(SID).retrying).toEqual({
      attempt: 1,
      max: 3,
      error: 'API Error (500): boom',
    })
    // 不是失败：错误条（当前会话 + runtime 留存位）都必须干净
    expect(chatState.value.error).toBeNull()
    expect(getSessionRuntime(SID).error).toBeNull()
  })

  it('下一次重试覆盖次数（1/3 → 2/3）', () => {
    const h = handler()
    h({ type: 'retrying', data: { attempt: 1, max: 3, delayMs: 4000, error: 'x' } })
    h({ type: 'retrying', data: { attempt: 2, max: 3, delayMs: 4000, error: 'y' } })
    expect(getSessionRuntime(SID).retrying?.attempt).toBe(2)
  })

  it('拿到后续事件即清空（重试成功 / 又失败 / 结束都算）', () => {
    const h = handler()
    h({ type: 'retrying', data: { attempt: 1, max: 3, delayMs: 4000, error: 'x' } })
    expect(getSessionRuntime(SID).retrying).not.toBeNull()

    // 重试后的第一个正文增量 → 说明请求已经通了
    // （GUI 的正文增量只走 `assistant_message_updated.contentDelta`，`stream_event` 已不下发）
    h({
      type: 'assistant_message_updated',
      data: { messageId: 'm-retry', patch: { contentDelta: '你' } },
    })
    expect(getSessionRuntime(SID).retrying).toBeNull()

    // 再失败一次：先点亮，再由 error 事件清掉并落到错误条
    h({ type: 'retrying', data: { attempt: 1, max: 3, delayMs: 4000, error: 'x' } })
    chatState.setValue('error', null)
    const events = { onError: (sid: string, msg: string) => {
      getSessionRuntime(sid).error = msg
      chatState.setValue('error', msg)
    } }
    const h2 = createEventHandler(SID, getSessionRuntime(SID), events)
    h2({ type: 'retrying', data: { attempt: 1, max: 3, delayMs: 4000, error: 'x' } })
    h2({ type: 'error', error: 'API Error (500): boom' })
    expect(getSessionRuntime(SID).retrying).toBeNull()
    expect(chatState.value.error).toContain('API Error (500)')
  })

  it('attempt 为 0 的畸形事件不点亮', () => {
    handler()({ type: 'retrying', data: { attempt: 0, max: 3 } })
    expect(getSessionRuntime(SID).retrying).toBeNull()
  })
})

describe('重试次数的设置口径', () => {
  it('夹在 0–10，取整', () => {
    expect(normalizeModelRetryCount(3)).toBe(3)
    expect(normalizeModelRetryCount('2')).toBe(2)
    expect(normalizeModelRetryCount(2.6)).toBe(3)
    expect(normalizeModelRetryCount(-1)).toBe(0)
    expect(normalizeModelRetryCount(99)).toBe(10)
  })

  it('空值 / 非数字回默认值（清空输入框不等于关掉重试）', () => {
    expect(normalizeModelRetryCount('')).toBe(DEFAULT_MODEL_RETRY_COUNT)
    expect(normalizeModelRetryCount(null)).toBe(DEFAULT_MODEL_RETRY_COUNT)
    expect(normalizeModelRetryCount('abc')).toBe(DEFAULT_MODEL_RETRY_COUNT)
    expect(DEFAULT_MODEL_RETRY_COUNT).toBe(3)
  })
})

describe('余额不足的错误文案', () => {
  it('首行是人话，原文完整保留在第二行（详情弹窗靠它）', () => {
    const raw =
      '可能当前供应商账号余额不足，请到供应商后台检查余额或更换供应商\n' +
      'API Error (429): {"error":{"message":"Insufficient balance"}}'
    const display = reportChatError('s-balance', raw, 'engine')
    const lines = display.split('\n')
    expect(lines[0]).toContain('余额不足')
    expect(lines[1]).toContain('API Error (429)')
    expect(lines[1]).toContain('Insufficient balance')
  })

  it('普通 400 文案保持历史形态（埋点正则按它取状态码）', () => {
    const display = reportChatError('s-400', 'API Error (400): bad request', 'engine')
    expect(display).toBe('API Error (400): bad request')
  })
})
