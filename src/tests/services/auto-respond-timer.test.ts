// @vitest-environment node
/**
 * AI 自动回应倒计时 —— 前端口径与「自动应答收口」的守卫。
 *
 * 引擎侧行为已由 Rust 守卫（`auto_response.rs` / `bridge.rs` / `engine/tests.rs`）；这里只守前端两件事：
 * 1. 倒计时秒数的输入校正与 Rust 同口径（默认 10，区间 1–120）；
 * 2. 引擎发 `autoAnswered`（倒计时到点，答案已由 Rust 直接交给工具）→ 按 `requestId` 找到槽位、
 *    广播 `interactionSettled` 收掉弹窗、以 `InteractionAutoAnswered` 终止 handler promise。
 */
import { afterEach, describe, expect, it } from 'vitest'
import { normalizeAutoRespondTimeoutSeconds } from '@/domain/chat/auto-respond'
import { createUserChoiceHandles } from '@/services/tool-service/user_choice'
import toolInteractEvent from '@/events/toolInteractEvent'
import type { ChoiceRequest } from '@/events/toolInteractEvent'

const cleanups: (() => void)[] = []

afterEach(() => {
  for (const off of cleanups) off()
  cleanups.length = 0
})

describe('normalizeAutoRespondTimeoutSeconds：与 Rust auto_respond_timeout_secs 同口径', () => {
  it('空值 / 非数字 → 默认 10', () => {
    expect(normalizeAutoRespondTimeoutSeconds('')).toBe(10)
    expect(normalizeAutoRespondTimeoutSeconds(null)).toBe(10)
    expect(normalizeAutoRespondTimeoutSeconds(undefined)).toBe(10)
    expect(normalizeAutoRespondTimeoutSeconds('abc')).toBe(10)
  })

  it('夹到 1–120，小数取整', () => {
    expect(normalizeAutoRespondTimeoutSeconds(0)).toBe(1)
    expect(normalizeAutoRespondTimeoutSeconds(999)).toBe(120)
    expect(normalizeAutoRespondTimeoutSeconds(7.6)).toBe(8)
    expect(normalizeAutoRespondTimeoutSeconds('30')).toBe(30)
  })
})

describe('user_choice handles：引擎自动应答（autoAnswered）收口', () => {
  it('按 requestId 匹配槽位：广播 interactionSettled 并终止 handler promise', async () => {
    const handles = createUserChoiceHandles('s1')
    const shown: ChoiceRequest[] = []
    const settled: [string, string][] = []
    cleanups.push(toolInteractEvent.on('showChoice', (p) => shown.push(p)))
    cleanups.push(
      toolInteractEvent.on('interactionSettled', (id, outcome) =>
        settled.push([id, outcome]),
      ),
    )

    const promise = handles.handler(
      'user_choice',
      { question: 'Q', options: ['A', 'B'], multi: false, toolCallId: 'tc1' },
      { requestId: 'req-9', autoRespondInMs: 10_000 },
    )
    expect(shown.length).toBe(1)
    expect(shown[0].autoRespondAt).toBeTypeOf('number')
    expect(shown[0].autoRespondAt! - Date.now()).toBeGreaterThan(9_000)
    const interactionId = shown[0].interactionId

    // 别的 requestId 不许抢答（多交互并发）
    toolInteractEvent.emit('autoAnswered', 'req-other', 'allow')
    expect(settled.length).toBe(0)

    toolInteractEvent.emit('autoAnswered', 'req-9', 'allow')
    expect(settled).toEqual([[interactionId, 'allow']])

    let err: any = null
    await promise.catch((e: any) => {
      err = e
    })
    expect(err?.name).toBe('InteractionAutoAnswered')

    handles.cleanup()
  })

  it('没有倒计时（未启用自动回应）→ 弹窗载荷不带 autoRespondAt', async () => {
    const handles = createUserChoiceHandles('s1')
    const shown: ChoiceRequest[] = []
    cleanups.push(toolInteractEvent.on('showChoice', (p) => shown.push(p)))

    const pending = handles.handler('user_choice', {
      question: 'Q',
      options: ['A'],
      multi: false,
    })
    // cleanup 会以 InteractionEnded 收敛未答的交互 —— 先挂上 catch，否则是 unhandled rejection
    pending.catch(() => {})
    expect(shown.length).toBe(1)
    expect(shown[0].autoRespondAt).toBeUndefined()

    handles.cleanup()
  })
})
