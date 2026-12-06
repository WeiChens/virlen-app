// 协议层在 NSH 里跑通的最小闭环：MemoryTransport（假链路）当两端，
// guest 侧真的发一次 `host.session.list`，host 侧真的回答。
//
// 它证明的不是「Rust 能跑」，而是**vendored 协议层在 NSH 的 QuickJS 环境下语义不变**：
// 成帧 / 分片 / requestId / Promise 解析都走真实实现，没有替身。
import { expect, test } from 'nsh/test'
import { createMemoryPair } from '../src/shared/remote/index'
import { openEndpoint } from '../src/shared/endpoint'

test('host.session.list：请求/响应走通', async () => {
  const [hostTransport, guestTransport] = createMemoryPair()
  const host = openEndpoint(hostTransport)
  const guest = openEndpoint(guestTransport)

  host.endpoint.handle('host.session.list', () => ({
    sessions: [{ id: 's1', title: '第一个会话', updatedAt: 1_700_000_000_000 }],
  }))

  const result = await guest.caller.call('host.session.list', {})
  expect(result.sessions.length).toBe(1)
  expect(result.sessions[0].id).toBe('s1')
  expect(result.sessions[0].title).toBe('第一个会话')

  host.dispose()
  guest.dispose()
})

test('endpoint 已 dispose 后调用立即失败', async () => {
  const [hostTransport, guestTransport] = createMemoryPair()
  const host = openEndpoint(hostTransport)
  const guest = openEndpoint(guestTransport)
  guest.dispose()

  // 不是等 10 秒超时，而是当场 reject（§3.2 的口径）
  let failed = false
  try {
    await guest.caller.call('host.session.list', {})
  } catch {
    failed = true
  }
  expect(failed).toBe(true)
  host.dispose()
})

test('事件下发：host 推、guest 收', async () => {
  const [hostTransport, guestTransport] = createMemoryPair()
  const host = openEndpoint(hostTransport)
  const guest = openEndpoint(guestTransport)

  const titles: string[] = []
  guest.events.subscribe('host.event.session.list.changed', (payload) => {
    for (const session of payload.sessions) titles.push(session.title)
  })

  host.endpoint.emit('host.event.session.list.changed', {
    sessions: [{ id: 's1', title: '新会话', updatedAt: 1 }],
  })
  // MemoryTransport 用 queueMicrotask 投递：让出一轮事件循环就够
  await new Promise<void>((resolve) => setTimeout(resolve, 0))

  expect(titles).toContain('新会话')
  host.dispose()
  guest.dispose()
})
