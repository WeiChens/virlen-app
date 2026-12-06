// M2 验收：连接状态机的七条分支（docs/nsh-client/02 §7）。
//
// 全部走**真实协议层**（`Endpoint` + 帧编解码）与真实状态机，只有字节通道是内存替身 ——
// 于是这些用例验的是「编排对不对」，而不是「替身像不像」。
//
// 退避间隔注入 `[0,0,0]`：真值 `[2000,5000,10000]` 会让「掉线三次」这个用例等 17 秒。

import { expect, test } from 'nsh/test'
import { BridgeError, MemoryTransport, PROTOCOL_VERSION } from '../shared/remote/index'
import { openEndpoint, type RemoteEndpoint } from '../shared/endpoint'
import { ConnectionStore, type ConnectOptions } from './connection'

/** 能主动报致命错误（被顶号）的内存链路 —— 基类没有 `onError`。 */
class FlakyTransport extends MemoryTransport {
  private readonly errorListeners = new Set<(error: Error) => void>()

  onError(listener: (error: Error) => void): () => void {
    this.errorListeners.add(listener)
    return () => {
      this.errorListeners.delete(listener)
    }
  }

  emitError(error: Error): void {
    for (const listener of [...this.errorListeners]) listener(error)
  }
}

function createPair(): [FlakyTransport, FlakyTransport] {
  const host = new FlakyTransport()
  const guest = new FlakyTransport()
  host.peer = guest
  guest.peer = host
  host.open()
  guest.open()
  return [host, guest]
}

interface HelloOverrides {
  protocolVersion?: number
  deviceId?: string
  deviceName?: string
  capabilities?: string[]
  grant?: { token: string; issuedAt: number; expiresAt: number }
  throwError?: Error
}

/** 一个应答 `host.hello` 的假电脑。返回的 endpoint 由调用方保留（不要让它被回收）。 */
function createHost(transport: FlakyTransport, overrides: HelloOverrides = {}): RemoteEndpoint {
  const host = openEndpoint(transport)
  host.endpoint.handle('host.hello', () => {
    if (overrides.throwError) throw overrides.throwError
    return {
      protocolVersion: overrides.protocolVersion ?? PROTOCOL_VERSION,
      host: { platform: 'windows', appVersion: '1.0.0' },
      capabilities: overrides.capabilities ?? ['session.list', 'session.send'],
      paired: true,
      deviceName: overrides.deviceName ?? '我的电脑',
      deviceId: overrides.deviceId ?? 'dk-desk',
      ...(overrides.grant ? { grant: overrides.grant } : {}),
    }
  })
  return host
}

const BASE_OPTIONS: ConnectOptions = {
  hostKey: 'dk-desk',
  deviceName: '我的电脑',
  token: 'pr-ticket',
  signalUrl: 'http://127.0.0.1:1/',
  pairing: true,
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

/** 一次成功连接用到的「假链路 + 假电脑」：工厂只在第一次调用时给这条 open 的链路。 */
interface Harness {
  store: ConnectionStore
  guest: FlakyTransport
  host: RemoteEndpoint
  created: number
}

function harness(overrides: HelloOverrides = {}, options: { failing?: boolean } = {}): Harness {
  const [hostTransport, guestTransport] = createPair()
  const host = createHost(hostTransport, overrides)
  const state = { created: 0 }
  const store = new ConnectionStore({
    dataDir: null,
    timing: { reconnectDelays: [0, 0, 0] },
    makeTransport: () => {
      state.created += 1
      // 第一次给可用的链路；重连时给一条永远起不来的（模拟电脑端仍离线）
      if (state.created === 1 && !options.failing) return guestTransport
      return new MemoryTransport()
    },
  })
  return { store, guest: guestTransport, host, created: state.created }
}

test('现场配对：grant 同时落到设备记录与重连参数', async () => {
  const h = harness({ grant: { token: 'gt-real', issuedAt: 1000, expiresAt: 2000 } })
  const ok = await h.store.connect(BASE_OPTIONS)
  expect(ok).toBe(true)

  const state = h.store.state()
  expect(state.status).toBe('online')
  expect(state.link).toBe('open')
  expect(state.device?.id).toBe('dk-desk')
  expect(state.capabilities.indexOf('session.list') >= 0).toBe(true)

  // 设备记录：存的是电脑自报的名字与电脑回传的凭证
  expect(h.store.devices().length).toBe(1)
  expect(h.store.devices()[0].grant).toBe('gt-real')
  expect(h.store.devices()[0].name).toBe('我的电脑')

  // ⚠️ 重连参数必须是 grant，不能留一次性票据（本项目踩过的真机缺陷）
  const last = h.store.getLastOptions()
  expect(last !== null).toBe(true)
  expect(last!.token).toBe('gt-real')
  expect(last!.pairing).toBe(false)
  h.store.disconnect()
  expect(h.store.state().status).toBe('idle')
})

test('配对串过期（硬拒绝）：给出 ticket-expired 且不进入重连', async () => {
  const h = harness({
    throwError: new BridgeError('E_DENIED', '配对票据已过期', { data: { reason: 'ticket-expired' } }),
  })
  const ok = await h.store.connect(BASE_OPTIONS)
  expect(ok).toBe(false)
  const state = h.store.state()
  expect(state.status).toBe('error')
  expect(state.error?.reason).toBe('ticket-expired')
  expect(state.reconnecting === undefined).toBe(true)
  // 文案必须告诉用户去重新出码（否则只会反复点「连接」）
  expect(state.error!.message.indexOf('配对串') >= 0).toBe(true)
})

test('设备被移除（revoked）：同样不进重连', async () => {
  const h = harness({
    throwError: new BridgeError('E_DENIED', '设备已被移除', { data: { reason: 'revoked' } }),
  })
  expect(await h.store.connect(BASE_OPTIONS)).toBe(false)
  expect(h.store.state().error?.reason).toBe('revoked')
  expect(h.store.state().reconnecting === undefined).toBe(true)
})

test('掉线三次：走完退避后 dropped 回登录态', async () => {
  const h = harness()
  expect(await h.store.connect(BASE_OPTIONS)).toBe(true)

  // 链路闭死 → 重连尝试（工厂给的新链路永远起不来 → 软失败 → 继续退避）
  h.guest.disconnect()
  await waitFor('第一次重连', () => h.store.state().reconnecting?.attempt === 1)
  await waitFor('重连用尽', () => h.store.state().error?.reason === 'dropped')

  const state = h.store.state()
  expect(state.status).toBe('error')
  expect(state.link).toBe('closed')
  expect(state.reconnecting === undefined).toBe(true)
  // 用尽后不再自动重连：重连参数已清
  expect(h.store.getLastOptions() === null).toBe(true)
})

test('被顶号：replaced 且绝不自动重连', async () => {
  const h = harness()
  expect(await h.store.connect(BASE_OPTIONS)).toBe(true)

  h.guest.emitError(new BridgeError('E_REPLACED', '该电脑已被另一台设备接管连接'))
  const state = h.store.state()
  expect(state.status).toBe('error')
  expect(state.error?.reason).toBe('replaced')
  expect(state.reconnecting === undefined).toBe(true)

  // 等一段超过退避的时间，确认一个重连都没排（重连会去抢别人的线）
  await sleep(80)
  expect(h.store.state().reconnecting === undefined).toBe(true)
  expect(h.store.state().error?.reason).toBe('replaced')
})

test('协议版本不匹配：version', async () => {
  const h = harness({ protocolVersion: PROTOCOL_VERSION + 1 })
  expect(await h.store.connect(BASE_OPTIONS)).toBe(false)
  expect(h.store.state().error?.reason).toBe('version')
})

test('链路建立失败：offline', async () => {
  // 基类没有 `start`，子类补一个抛错的（模拟信令不可达）
  class FailingTransport extends MemoryTransport {
    start(): void {
      throw new Error('信令不可达')
    }
  }
  const store = new ConnectionStore({
    dataDir: null,
    timing: { reconnectDelays: [0, 0, 0] },
    makeTransport: () => new FailingTransport(),
  })
  expect(await store.connect(BASE_OPTIONS)).toBe(false)
  expect(store.state().status).toBe('error')
  expect(store.state().error?.reason).toBe('offline')
})
