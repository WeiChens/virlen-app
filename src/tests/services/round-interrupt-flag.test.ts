// @vitest-environment node
/**
 * 「本轮被打断」的标记链路 —— 自动压缩只认**正常跑完**的一轮。
 *
 * 用户报回：上下文早已超阈值，但这一轮要么 provider 报错收场、要么用户直接点了停止，
 * 结果自动压缩照样起来了 —— 模型还没看到它自己要的后续结果，整段历史就被换成摘要。
 *
 * 为什么需要单独的标记，而不是看事件流：引擎那边「流式中取消」是**正常返回**
 *（保留已收的部分正文，`llm_round.rs` 的取消分支），循环照样 `completed = true` → emit
 * `stream_end`。所以「跑完了」与「被用户停了」在事件层面长得一样，只能显式记一笔。
 *
 * 本文件锁三步顺序：
 *  ① `cancelMessage` 在 `await` 取消**之前**落标记；
 *  ② 报错走 `markErrored`（已有）；
 *  ③ `finishWorking` 在删掉链路上下文**之前**把结论取出来 —— 之后那条 trace 就没了。
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Session } from '@/types'
import { DEFAULT_SESSION_PARAMS } from '@/types'
import {
  dropSessionRuntime,
  getSessionRuntime,
  sessionStore,
} from '@/ui/store'
import { createEventHandler, finishWorking, isNormalRoundEnd } from '@/services/chat/event-handler'
import { cancelMessage } from '@/services/chat/flow'
import { activeTraces } from '@/services/chat/trace'
import { rustEngine } from '@/services/rust-engine'

const created: string[] = []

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
  created.push(id)
  return id
}

/** 开一轮链路上下文（`flow.sendMessage` 的等价前置） */
function startTrace(id: string): void {
  activeTraces.set(id, {
    traceId: `tr-${id}`,
    startTime: Date.now(),
    firstTokenSeen: false,
    errored: false,
    cancelled: false,
    rounds: 1,
    toolCallIds: new Set(),
  })
}

beforeEach(() => {
  dropSessionRuntime(created.splice(0))
})

afterEach(() => {
  activeTraces.delete('s-cancel')
  activeTraces.delete('s-error')
  activeTraces.delete('s-normal')
  dropSessionRuntime(created.splice(0))
})

describe('isNormalRoundEnd —— 三种打断都不算「正常跑完」', () => {
  it('报错 / 停止 / 暂停 各自拦住，只有全 false 才放行', () => {
    const normal = { paused: false, errored: false, cancelled: false }
    expect(isNormalRoundEnd(normal)).toBe(true)
    expect(isNormalRoundEnd({ ...normal, errored: true })).toBe(false)
    expect(isNormalRoundEnd({ ...normal, cancelled: true })).toBe(false)
    expect(isNormalRoundEnd({ ...normal, paused: true })).toBe(false)
  })
})

describe('标记落在收尾之前', () => {
  it('用户点停止 → trace 被标 cancelled，收尾把这个结论带出来', async () => {
    const id = seed('s-cancel')
    startTrace(id)
    const cancelSpy = vi.spyOn(rustEngine, 'cancel').mockResolvedValue(undefined)

    try {
      await cancelMessage(id)
      // 标记必须在取消下发时就已落下（收尾是异步尾随的，不能等它）
      expect(activeTraces.get(id)?.cancelled).toBe(true)

      const outcome = await finishWorking(id, getSessionRuntime(id))
      expect(outcome).toEqual({ paused: false, errored: false, cancelled: true })
      // 收尾该做的事一件都不能少
      expect(getSessionRuntime(id).working).toBe(false)
      // trace 已被回收（结论是回收**之前**取的，否则这里就永远拿不到 cancelled）
      expect(activeTraces.get(id)).toBeUndefined()
    } finally {
      cancelSpy.mockRestore()
    }
  })

  it('provider 报错 → 收尾报 errored（与 cancelled 是两件事）', async () => {
    const id = seed('s-error')
    startTrace(id)
    const events = { onError: vi.fn(), onRejection: vi.fn() }
    const handle = createEventHandler(id, getSessionRuntime(id), events, `tr-${id}`)

    handle({ type: 'error', error: 'API Error (500) boom' })
    expect(events.onError).toHaveBeenCalledTimes(1)

    const outcome = await finishWorking(id, getSessionRuntime(id), events, undefined, `tr-${id}`)
    expect(outcome).toEqual({ paused: false, errored: true, cancelled: false })
  })

  it('正常跑完 → 两者都 false（闸不能过宽，否则永远不压）', async () => {
    const id = seed('s-normal')
    startTrace(id)
    const outcome = await finishWorking(id, getSessionRuntime(id))
    expect(isNormalRoundEnd(outcome)).toBe(true)
  })
})
