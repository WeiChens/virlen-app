// M5 验收之五/六/七：发送、停止、运行态事件（docs/nsh-client/05 §7）。
//
// 走**真实协议层**（帧编解码 + 请求应答），只有字节通道是内存替身 —— 与
// `state/chat.test.ts` 同一套做法。运行态矩阵本身在 `domain/runtime-view.test.ts` 里逐格验，
// 这里只验「事件到状态」这一段接线。

import { expect, test } from 'nsh/test'
import {
  BridgeError,
  createMemoryPair,
  type MessageDTO,
  type RuntimeDTO,
  type SendParams,
} from '../shared/remote/index'
import { openEndpoint, type RemoteEndpoint } from '../shared/endpoint'
import { ChatStore } from './chat'

function msg(partial: Partial<MessageDTO> & { id: string }): MessageDTO {
  return { role: 'assistant', text: '', createdAt: 0, ...partial }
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

interface FakeHost {
  host: RemoteEndpoint
  guest: RemoteEndpoint
  sends: SendParams[]
  cancels: number
  dispose(): void
}

interface FakeHostOptions {
  /** `host.session.send` 的应答；给个函数就能让某次失败。 */
  onSend?: (params: SendParams) => { messageId: string }
  /** 窗口里的消息（缺省空窗口）。 */
  summary?: MessageDTO[]
}

function fakeHost(options: FakeHostOptions = {}): FakeHost {
  const [hostTransport, guestTransport] = createMemoryPair()
  const host = openEndpoint(hostTransport)
  const guest = openEndpoint(guestTransport)
  const sends: SendParams[] = []
  const state = { cancels: 0 }

  host.endpoint.handle('host.session.subscribe', () => ({ ok: true }))
  host.endpoint.handle('host.session.messages', () => ({
    messages: options.summary ?? [],
    hasMore: false,
    cursor: null,
  }))
  host.endpoint.handle('host.session.send', (params) => {
    const p = params as SendParams
    sends.push(p)
    return options.onSend ? options.onSend(p) : { messageId: `srv-${sends.length}` }
  })
  host.endpoint.handle('host.session.cancel', () => {
    state.cancels += 1
    return { ok: true }
  })

  return {
    host,
    guest,
    sends,
    get cancels() {
      return state.cancels
    },
    dispose() {
      host.dispose()
      guest.dispose()
      hostTransport.close()
      guestTransport.close()
    },
  }
}

async function openStore(h: FakeHost, sessionId = 's1'): Promise<ChatStore> {
  const store = new ChatStore()
  store.attach(h.guest)
  await store.open(sessionId)
  return store
}

test('发送：先出现乐观行，message.added 到达后只剩一条（不重复）', async () => {
  const h = fakeHost()
  const store = await openStore(h)

  const outcome = await store.send('  你好  ')
  expect(outcome.kind).toBe('sent')
  // 发出去的是去掉首尾空白的那一份
  expect(h.sends[0].text).toBe('你好')
  expect(store.pending()).toHaveLength(1)
  expect(store.pending()[0].status).toBe('sent')
  expect(store.pending()[0].text).toBe('你好')

  h.host.endpoint.emit('host.event.message.added', {
    sessionId: 's1',
    message: msg({ id: 'u1', role: 'user', text: '你好', createdAt: 5 }),
  })
  await waitFor('乐观行收口', () => store.pending().length === 0)
  expect(store.messages()).toHaveLength(1)
  expect(store.messages()[0].id).toBe('u1')
  store.reset()
  h.dispose()
})

test('发送失败：行标记失败、提示保留，重试复用同一行（不造第二条）', async () => {
  let failures = 1
  const h = fakeHost({
    onSend: () => {
      if (failures > 0) {
        failures -= 1
        throw new BridgeError('E_BAD_REQUEST', '参数不合法')
      }
      return { messageId: 'srv-ok' }
    },
  })
  const store = await openStore(h)

  const first = await store.send('在吗')
  expect(first.kind).toBe('failed')
  expect(store.pending()).toHaveLength(1)
  expect(store.pending()[0].status).toBe('failed')
  expect(store.notice()).toContain('发送失败')
  expect(store.notice()).toContain('参数不合法')

  const second = await store.retry(store.pending()[0].localId)
  expect(second.kind).toBe('sent')
  // 同一行（localId 没变），不是新建一条
  expect(store.pending()).toHaveLength(1)
  expect(store.pending()[0].status).toBe('sent')
  store.reset()
  h.dispose()
})

test('E_BUSY：「上一条还在回复」而不是笼统的失败', async () => {
  const h = fakeHost({
    onSend: () => {
      throw new BridgeError('E_BUSY', 'session is running')
    },
  })
  const store = await openStore(h)

  await store.send('再来一句')
  expect(store.notice()).toBe('上一条还在回复，等它结束再发')
  expect(store.pending()[0].status).toBe('failed')
  store.reset()
  h.dispose()
})

test('链断了（E_TRANSPORT）：说「没发出去、草稿还在」，不当成电脑端拒绝', async () => {
  const h = fakeHost({
    onSend: () => {
      throw new BridgeError('E_TRANSPORT', 'transport is closed')
    },
  })
  const store = await openStore(h)

  const outcome = await store.send('这句要紧')
  expect(outcome.kind).toBe('failed')
  expect(store.notice()).toBe('未连接：这句没有发出去，草稿已保留')
  // 行仍然可以在恢复后重发（不是永久失败）
  expect(store.pending()[0].status).toBe('failed')
  store.reset()
  h.dispose()
})

test('未连接：不建乐观行、不发 RPC，且说明「草稿还在」', async () => {
  const store = new ChatStore()
  const outcome = await store.send('有人吗')
  expect(outcome.kind).toBe('offline')
  expect(store.pending()).toHaveLength(0)
  expect(store.notice()).toBe('未连接：这句没有发出去，草稿已保留')
  store.reset()
})

test('停止：只发一次 RPC，重复点不再发；runtime 说不再 working 时恢复按钮', async () => {
  const h = fakeHost()
  const store = await openStore(h)

  h.host.endpoint.emit('host.event.session.runtime.changed', {
    sessionId: 's1',
    runtime: { working: true },
  })
  await waitFor('运行态到达', () => store.runtime().working)
  expect(store.runtimeKnown()).toBe(true)

  void store.cancel()
  void store.cancel()
  await waitFor('cancel 发出', () => h.cancels === 1)
  expect(store.cancelling()).toBe(true)
  await sleep(20)
  expect(h.cancels).toBe(1)

  h.host.endpoint.emit('host.event.session.runtime.changed', {
    sessionId: 's1',
    runtime: { working: false },
  })
  await waitFor('按钮恢复', () => !store.cancelling())
  store.reset()
  h.dispose()
})

test('运行时事件：别的会话的一律忽略（不串会话）', async () => {
  const h = fakeHost()
  const store = await openStore(h)

  h.host.endpoint.emit('host.event.session.runtime.changed', {
    sessionId: 'other',
    runtime: { working: true, error: '别的会话的错' },
  })
  await sleep(20)
  expect(store.runtimeKnown()).toBe(false)
  expect(store.runtime().working).toBe(false)
  store.reset()
  h.dispose()
})

test('运行态：字段原样落到 state（含 runningTools / paused / compacting）', async () => {
  const h = fakeHost()
  const store = await openStore(h)
  const runtime: RuntimeDTO = {
    working: true,
    compacting: true,
    toolProgress: { name: 'write_file', chars: 1200 },
    runningTools: [{ toolCallId: 'c1', name: 'read_file', args: 'a.ts' }],
  }
  h.host.endpoint.emit('host.event.session.runtime.changed', { sessionId: 's1', runtime })
  await waitFor('运行态到达', () => store.runtime().runningTools?.length === 1)
  expect(store.runtime().compacting).toBe(true)
  expect(store.runtime().toolProgress?.name).toBe('write_file')
  store.reset()
  h.dispose()
})
