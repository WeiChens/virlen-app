/**
 * 引擎事件的唯一监听点（批量信封 `agent:events`）。
 *
 * 为什么收口到一处：
 * 1. **合批** —— Rust 侧一帧一发（`src-tauri/src/commands/agent_events.rs`），前端一次 `listen`
 *    收一整数组，再按 `sessionId` 分发；
 * 2. **不再按 run 注册** —— 以前每个并发 run 各注册一个 `listen('agent:event')`，每个事件被
 *    过滤 N 次；现在只过滤一次。
 *
 * 顺序：Rust 批内保序，本文件按数组顺序派发，同一会话的事件顺序与合批前一致。
 * ⚠️ 退订语义与 `registerSessionToolHandler` 不同：这里是 Set，允许同会话多个订阅者（互不影响）；
 * run 结束必须退订，否则旧闭包会继续消费新 run 的事件。
 */
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import type { AgentEvent, AgentEventCallback } from '@/types'

/** Rust 批量信封里的一条：与合批前单条事件的载荷同形 */
export interface AgentEventEnvelope {
  sessionId: string
  event: AgentEvent
}

const handlers = new Map<string, Set<AgentEventCallback>>()
let unlisten: UnlistenFn | null = null
let starting: Promise<void> | null = null

function dispatch(envelopes: AgentEventEnvelope[]): void {
  for (const item of envelopes) {
    if (!item?.event) continue
    const set = handlers.get(item.sessionId)
    if (!set || set.size === 0) continue
    // 复制一份再派发：处理器可能在回调里同步退订
    for (const handler of [...set]) {
      try {
        handler(item.event)
      } catch (err) {
        // 一个会话的处理炸了不能拖垮同批的其它会话
        console.error('[agent-event-bus] 事件处理器抛错（已忽略）', err)
      }
    }
  }
}

/** 安装监听（进程内只装一次）；失败时不缓存，下次订阅可重试（非 Tauri 环境即走这里）。 */
async function ensureListening(): Promise<void> {
  if (unlisten) return
  if (!starting) {
    starting = (async () => {
      try {
        unlisten = await listen<{ events?: AgentEventEnvelope[] }>(
          'agent:events',
          (e) => {
            const list = e.payload?.events
            if (Array.isArray(list)) dispatch(list)
          },
        )
      } catch (err) {
        starting = null
        throw err
      }
    })()
  }
  return starting
}

/** 订阅某会话的引擎事件；返回退订函数（幂等）。 */
export async function subscribeAgentEvents(
  sessionId: string,
  handler: AgentEventCallback,
): Promise<() => void> {
  await ensureListening()
  let set = handlers.get(sessionId)
  if (!set) {
    set = new Set()
    handlers.set(sessionId, set)
  }
  set.add(handler)
  return () => {
    const current = handlers.get(sessionId)
    if (!current) return
    current.delete(handler)
    if (current.size === 0) handlers.delete(sessionId)
  }
}
