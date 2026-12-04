// @vitest-environment node
/**
 * 「该会话正在回复中」不该变成常驻错误条（2026-11 用户报：偶尔冒出这个异常气泡）。
 *
 * 三条各自锁一条口径：
 *  ① **引擎闸的忙**（Rust `Err`，文案与前端 `MSG_SESSION_BUSY` 逐字相同）→ 走 `onRejection`
 *     瞬时通道，且**不 `markErrored`**：本轮根本没失败，标成出错会让收尾误判、托盘报 error。
 *  ② **一轮完整跑完 → 清掉上一次残留的错误**：错误条（`sessionRuntime.error`）跨会话长期留存，
 *     切回会话时 `chat-view::handleSelectSession` 会把它复原 —— 「过期气泡」就是这么来的。
 *  ③ **暂停态取消 → 解锁发生在收尾之后**：`agent_cancel` 不删引擎闸的 token，早解锁会让紧接着的
 *     发送通过前端锁、然后在引擎闸那里被拒（就是本 bug 的第二条来源）。
 */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { Session } from '@/types'
import { DEFAULT_SESSION_PARAMS } from '@/types'
import {
  chatState,
  dropSessionRuntime,
  getSessionRuntime,
  sessionStore,
  updateSessionRuntime,
} from '@/ui/store'
import { createEventHandler, finishWorking } from '@/services/chat/event-handler'
import { cancelPausedRun } from '@/services/chat/flow'
import { activeTraces } from '@/services/chat/trace'
import { rustEngine } from '@/services/rust-engine'

const BUSY_MSG = '该会话正在回复中，请等待完成或先取消'

function seed(id: string): string {
  const now = Date.now()
  const session = {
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
  } as unknown as Session
  sessionStore.saveSession(session)
  return id
}

/** 开一轮链路上下文（`flow.sendMessage` 的等价前置：`engine.finish` 的 errored / rounds 都读它） */
function startTrace(id: string, traceId: string): void {
  activeTraces.set(id, {
    traceId,
    startTime: Date.now(),
    firstTokenSeen: false,
    errored: false,
    cancelled: false,
    rounds: 1,
    toolCallIds: new Set(),
  })
}

function eventsSpy() {
  return {
    onError: vi.fn(),
    onRejection: vi.fn(),
    onWorkingChange: vi.fn(),
    onMessagesUpdate: vi.fn(),
  }
}

const created: string[] = []

beforeEach(() => {
  dropSessionRuntime(created.splice(0))
})

function seedTracked(id: string): string {
  created.push(id)
  return seed(id)
}

describe('引擎闸的「忙」是瞬时拒绝，不是本轮失败', () => {
  it('不进错误条、不写运行时、不把本轮标成出错', () => {
    const id = seedTracked('s-busy-engine')
    startTrace(id, 'tr-busy')
    const events = eventsSpy()
    const handle = createEventHandler(id, getSessionRuntime(id), events, 'tr-busy')

    handle({ type: 'error', error: BUSY_MSG })

    expect(events.onRejection).toHaveBeenCalledTimes(1)
    expect(events.onRejection.mock.calls[0][1]).toBe(BUSY_MSG)
    // 错误条这条路一条都不能走
    expect(events.onError).not.toHaveBeenCalled()
    expect(getSessionRuntime(id).error).toBeNull()
    // 也不能算「本轮出错」：否则收尾的托盘提醒会报 error、残留错误也不会被清
    expect(activeTraces.get(id)?.errored).toBe(false)
  })

  it('真失败照样进错误条，并且收尾不会把它清掉', async () => {
    const id = seedTracked('s-real-fail')
    chatState.setValue('currentSessionId', id)
    startTrace(id, 'tr-fail')
    const rt = getSessionRuntime(id)
    const events = eventsSpy()
    const handle = createEventHandler(id, rt, events, 'tr-fail')

    handle({ type: 'error', error: 'API Error (500) boom' })
    expect(events.onError).toHaveBeenCalledTimes(1)
    expect(events.onRejection).not.toHaveBeenCalled()
    // 与 chat-view 的 onError 同构：写运行时 + 当前会话同步到全局态
    const shown = events.onError.mock.calls[0][1]
    updateSessionRuntime(id, { error: shown })
    chatState.setValue('error', shown)

    await finishWorking(id, rt, events, undefined, 'tr-fail')

    expect(getSessionRuntime(id).error).toBe(shown)
    chatState.setValue('error', null)
  })
})

describe('收尾清掉上一次残留的错误', () => {
  it('一轮完整跑完（本轮没出错）→ 运行时与全局错误条都清空', async () => {
    const id = seedTracked('s-stale')
    chatState.setValue('currentSessionId', id)
    // 上一次留下的「忙」（旧实现就是这么把它留成常驻气泡的）
    updateSessionRuntime(id, { error: BUSY_MSG })
    chatState.setValue('error', BUSY_MSG)
    startTrace(id, 'tr-ok')

    const events = eventsSpy()
    await finishWorking(id, getSessionRuntime(id), events, undefined, 'tr-ok')

    expect(getSessionRuntime(id).error).toBeNull()
    expect(chatState.value.error).toBeNull()
    expect(events.onWorkingChange).toHaveBeenCalledWith(id, false)
  })
})

describe('暂停态取消：解锁在收尾之后', () => {
  it('引擎还没回来时仍算在忙，回来之后才置回空闲', async () => {
    const id = seedTracked('s-paused-cancel')
    updateSessionRuntime(id, { working: true, paused: true })

    let release: (v: null) => void = () => {}
    const snapSpy = vi
      .spyOn(rustEngine, 'getRunSnapshot')
      .mockImplementation(
        () =>
          new Promise<null>((resolve) => {
            release = resolve
          }),
      )
    const cancelSpy = vi
      .spyOn(rustEngine, 'cancel')
      .mockResolvedValue(undefined)

    try {
      const done = cancelPausedRun(id)
      // 让出一次微任务：此时引擎尚未返回
      await Promise.resolve()
      expect(getSessionRuntime(id).working).toBe(true)

      release(null)
      await done
      // 收尾后：既不是 paused 也不是 working，下一次发送不会被自己拦
      expect(getSessionRuntime(id).paused).toBe(false)
      expect(getSessionRuntime(id).working).toBe(false)
    } finally {
      snapSpy.mockRestore()
      cancelSpy.mockRestore()
    }
  })
})
