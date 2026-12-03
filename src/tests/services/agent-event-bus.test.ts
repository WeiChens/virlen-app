// @vitest-environment node
/**
 * `agent-event-bus` —— 批量事件的唯一监听点与按会话分发。
 *
 * 合批之后 Rust 不再逐条发 `agent:event`，而是一帧一次 `agent:events { events: [...] }`
 * （`src-tauri/src/commands/agent_events.rs`）。这里钉住分发侧的四个约束：
 *  1. 一个 `listen` 覆盖所有会话（并发 run 不再各注册一个监听器、各自过滤一遍）；
 *  2. 批内按数组顺序派发，跨会话互不串台；
 *  3. 退订后不再投递（run 结束的旧闭包不能继续消费新 run 的事件）；
 *  4. 一个处理器抛错不能拖垮同批的其它会话。
 */
import { beforeEach, describe, expect, it, vi } from 'vitest'

interface Envelope {
  sessionId: string
  event: { type: string; data?: any }
}

type Listener = (e: { payload: { events: Envelope[] } }) => void

/** 每个用例都是全新模块实例（监听器与处理器表都是模块级单例） */
async function loadBus(options: { failTimes?: number } = {}) {
  vi.resetModules()
  let remainingFailures = options.failTimes ?? 0
  const captured: { handler: Listener | null } = { handler: null }
  const listen = vi.fn(async (_name: string, handler: Listener) => {
    if (remainingFailures > 0) {
      remainingFailures -= 1
      throw new Error('not a tauri env')
    }
    captured.handler = handler
    return () => {}
  })
  vi.doMock('@tauri-apps/api/event', () => ({ listen }))
  const bus = await import('@/services/agent-event-bus')
  return { bus, listen, captured }
}

function push(captured: { handler: Listener | null }, events: Envelope[]): void {
  captured.handler?.({ payload: { events } })
}

function deltaEvent(text: string): { type: string; data?: any } {
  return { type: 'assistant_message_updated', data: { patch: { contentDelta: text } } }
}

beforeEach(() => {
  vi.resetModules()
})

describe('agent-event-bus — 批量分发', () => {
  it('一批里按会话分发、保序', async () => {
    const { bus, captured } = await loadBus()
    const a: string[] = []
    const b: string[] = []
    await bus.subscribeAgentEvents('s1', (e: any) => a.push(e.data.patch.contentDelta))
    await bus.subscribeAgentEvents('s2', (e: any) => b.push(e.data.patch.contentDelta))

    push(captured, [
      { sessionId: 's1', event: deltaEvent('一') },
      { sessionId: 's2', event: deltaEvent('x') },
      { sessionId: 's1', event: deltaEvent('二') },
    ])

    expect(a).toEqual(['一', '二'])
    expect(b).toEqual(['x'])
  })

  it('只有一个 listen（多次订阅不重复安装监听器）', async () => {
    const { bus, listen } = await loadBus()
    await bus.subscribeAgentEvents('s1', () => {})
    await bus.subscribeAgentEvents('s2', () => {})
    expect(listen).toHaveBeenCalledTimes(1)
    expect(listen.mock.calls[0][0]).toBe('agent:events')
  })

  it('退订后不再收到事件', async () => {
    const { bus, captured } = await loadBus()
    const seen: string[] = []
    const off = await bus.subscribeAgentEvents('s1', (e: any) =>
      seen.push(e.data.patch.contentDelta),
    )
    push(captured, [{ sessionId: 's1', event: deltaEvent('a') }])
    off()
    push(captured, [{ sessionId: 's1', event: deltaEvent('b') }])
    expect(seen).toEqual(['a'])
  })

  it('没人订阅的会话静默丢弃', async () => {
    const { bus, captured } = await loadBus()
    const seen: string[] = []
    await bus.subscribeAgentEvents('s1', (e: any) => seen.push(e.data.patch.contentDelta))
    expect(() => push(captured, [{ sessionId: 's404', event: deltaEvent('x') }])).not.toThrow()
    expect(seen).toEqual([])
  })

  it('一个处理器抛错不影响同批其它会话', async () => {
    const { bus, captured } = await loadBus()
    const ok: string[] = []
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {})
    await bus.subscribeAgentEvents('s1', () => {
      throw new Error('boom')
    })
    await bus.subscribeAgentEvents('s2', (e: any) => ok.push(e.data.patch.contentDelta))

    push(captured, [
      { sessionId: 's1', event: deltaEvent('x') },
      { sessionId: 's2', event: deltaEvent('y') },
    ])

    expect(ok).toEqual(['y'])
    expect(errors).toHaveBeenCalled()
    errors.mockRestore()
  })

  it('非 Tauri 环境安装失败不会把失败结果永久缓存', async () => {
    const { bus, listen } = await loadBus({ failTimes: 1 })
    await expect(bus.subscribeAgentEvents('s1', () => {})).rejects.toThrow()
    // 第二次能重新尝试安装（浏览器 dev / vitest 下这是常态）
    await expect(bus.subscribeAgentEvents('s1', () => {})).resolves.toBeTypeOf('function')
    expect(listen).toHaveBeenCalledTimes(2)
  })
})
