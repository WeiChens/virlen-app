// M3 验收之二：会话列表的同步语义（拉全量 + 推送全量替换），走**真实协议层**（帧编解码 + 请求超时），
// 只有字节通道是内存替身 —— 与 `state/connection.test.ts` 同一套做法。

import { expect, test } from 'nsh/test'
import type { SessionSummaryDTO } from '../shared/remote/index'
import { createMemoryPair } from '../shared/remote/index'
import { openEndpoint, type RemoteEndpoint } from '../shared/endpoint'
import { SessionsStore } from './sessions'

function session(
  id: string,
  updatedAt: number,
  extra: Partial<SessionSummaryDTO> = {},
): SessionSummaryDTO {
  return { id, title: id, updatedAt, ...extra }
}

interface Pair {
  host: RemoteEndpoint
  guest: RemoteEndpoint
  dispose(): void
}

function pair(): Pair {
  const [hostTransport, guestTransport] = createMemoryPair()
  const host = openEndpoint(hostTransport)
  const guest = openEndpoint(guestTransport)
  return {
    host,
    guest,
    dispose() {
      host.dispose()
      guest.dispose()
      hostTransport.close()
      guestTransport.close()
    },
  }
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms))
}

async function waitFor(what: string, predicate: () => boolean, timeoutMs = 3000): Promise<void> {
  const started = Date.now()
  while (!predicate()) {
    if (Date.now() - started > timeoutMs) throw new Error(`等「${what}」超时`)
    await sleep(10)
  }
}

test('拉一次全量：顺序照电脑侧给的，不重排', async () => {
  const p = pair()
  // 故意是「置顶的老会话排第一」—— 客户端若重排，这里就会变成 recent 在前
  const list = [
    session('pinned-old', 10, { pinned: true }),
    session('recent', 90),
    session('busy', 50, { working: true }),
  ]
  p.host.endpoint.handle('host.session.list', () => ({ sessions: list }))

  const store = new SessionsStore()
  store.attach(p.guest)
  await waitFor('列表拉回', () => store.loaded())

  expect(store.loading()).toBe(false)
  expect(store.error()).toBeNull()
  expect(store.sessions().map((item) => item.id)).toEqual(['pinned-old', 'recent', 'busy'])
  store.reset()
  p.dispose()
})

test('推送是全量替换：改名 / 新增 / 删除一次生效', async () => {
  const p = pair()
  p.host.endpoint.handle('host.session.list', () => ({
    sessions: [session('a', 20), session('b', 10)],
  }))

  const store = new SessionsStore()
  store.attach(p.guest)
  await waitFor('列表拉回', () => store.loaded())
  expect(store.sessions().length).toBe(2)

  p.host.endpoint.emit('host.event.session.list.changed', {
    sessions: [session('b', 30, { title: '改过名的' }), session('c', 5)],
  })
  await waitFor('推送生效', () => store.sessions().length === 2 && store.sessions()[0].id === 'b')

  const after = store.sessions()
  expect(after[0].title).toBe('改过名的')
  expect(after[1].id).toBe('c')
  // 'a' 已被电脑端删掉：增量合并的实现会把它留成幽灵
  expect(after.some((item) => item.id === 'a')).toBe(false)
  store.reset()
  p.dispose()
})

test('detach 之后的推送不再进列表（换链路后旧推送不得串台）', async () => {
  const p = pair()
  p.host.endpoint.handle('host.session.list', () => ({ sessions: [session('a', 1)] }))

  const store = new SessionsStore()
  store.attach(p.guest)
  await waitFor('列表拉回', () => store.loaded())

  store.detach()
  p.host.endpoint.emit('host.event.session.list.changed', { sessions: [session('ghost', 2)] })
  await sleep(30)
  expect(store.sessions().map((item) => item.id)).toEqual(['a'])
  store.reset()
  p.dispose()
})

test('推送先到、RPC 应答后到 → 用推送的那份（旧快照不许盖回去）', async () => {
  const p = pair()
  let release: (() => void) | undefined
  p.host.endpoint.handle(
    'host.session.list',
    () =>
      new Promise<unknown>((resolve) => {
        release = () => resolve({ sessions: [session('stale', 1)] })
      }),
  )

  const store = new SessionsStore()
  store.attach(p.guest)
  await waitFor('请求已发出', () => release !== undefined)

  p.host.endpoint.emit('host.event.session.list.changed', { sessions: [session('fresh', 2)] })
  await waitFor('推送生效', () => store.sessions().length === 1 && store.sessions()[0].id === 'fresh')

  release?.()
  await sleep(30)
  expect(store.sessions()[0].id).toBe('fresh')
  store.reset()
  p.dispose()
})

test('拉取失败：保留上一份列表，只多一条错误文案', async () => {
  const p = pair()
  let fail = false
  p.host.endpoint.handle('host.session.list', () => {
    if (fail) throw new Error('电脑端忙')
    return { sessions: [session('a', 1)] }
  })

  const store = new SessionsStore()
  store.attach(p.guest)
  await waitFor('列表拉回', () => store.loaded())
  expect(store.sessions().length).toBe(1)

  fail = true
  await store.refresh()
  expect(store.sessions().map((item) => item.id)).toEqual(['a'])
  expect(store.error() !== null).toBe(true)
  expect(store.error()!.indexOf('电脑端忙') >= 0).toBe(true)
  store.reset()
  p.dispose()
})

test('重连（换链路重挂）：currentId 不变，自动进入不换会话', async () => {
  const p1 = pair()
  p1.host.endpoint.handle('host.session.list', () => ({
    sessions: [session('busy', 99, { working: true }), session('mine', 1)],
  }))
  const store = new SessionsStore()
  store.attach(p1.guest)
  await waitFor('列表拉回', () => store.loaded())
  expect(store.open('mine')?.id).toBe('mine')

  // 掉线 → 新链路上重新挂（`onEndpointReady` 的行为）
  store.detach()
  const p2 = pair()
  p2.host.endpoint.handle('host.session.list', () => ({
    sessions: [session('busy', 99, { working: true }), session('mine', 2)],
  }))
  store.attach(p2.guest)
  await waitFor('新链路列表拉回', () => store.loaded())

  expect(store.currentId()).toBe('mine')
  // 有一个正在工作的会话，但用户正在看 mine → 不切
  expect(store.enterDefault()?.id).toBe('mine')

  // 返回列表后再自动进入，才按「工作的优先」选
  store.close()
  expect(store.enterDefault()?.id).toBe('busy')

  // 点一个不存在的会话不跳页
  expect(store.open('gone')).toBeUndefined()
  expect(store.currentId()).toBe('busy')

  store.reset()
  expect(store.currentId()).toBeNull()
  expect(store.sessions().length).toBe(0)
  p1.dispose()
  p2.dispose()
})
