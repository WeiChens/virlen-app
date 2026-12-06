// M4 验收之四：消息窗口的同步语义（两阶段 / 事件 / 重拉 / 回补 / 串会话）。
//
// 走**真实协议层**（帧编解码 + 请求应答），只有字节通道是内存替身 —— 与
// `state/connection.test.ts` / `state/sessions.test.ts` 同一套做法。

import { expect, test } from 'nsh/test'
import {
  MESSAGES_DETAIL_CAPABILITY,
  createMemoryPair,
  type MessageDTO,
  type MsgPageParams,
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

interface Call {
  method: string
  params: unknown
}

/** 一页消息（`MsgPageDTO` 不在 barrel 的导出名单里，这里只要它的形状）。 */
interface FakePage {
  messages: MessageDTO[]
  hasMore: boolean
  cursor?: number | null
}

interface FakeHostOptions {
  /** 尾部窗口（`detail:'summary'` 时给的那份）。 */
  summary: MessageDTO[]
  /** 完整窗口（不带 `detail` 时给的那份）；缺省 = 与 summary 相同。 */
  full?: MessageDTO[]
  hasMore?: boolean
  cursor?: number | null
  /** 更早一页（`fromRowid` 非空时给的那份）。 */
  older?: FakePage
  /** `message.get` 返回的定稿消息（流式缺口对齐用）。 */
  resolved?: MessageDTO
}

interface FakeHost {
  host: RemoteEndpoint
  guest: RemoteEndpoint
  calls: Call[]
  dispose(): void
}

function fakeHost(options: FakeHostOptions): FakeHost {
  const [hostTransport, guestTransport] = createMemoryPair()
  const host = openEndpoint(hostTransport)
  const guest = openEndpoint(guestTransport)
  const calls: Call[] = []
  const window = (): FakePage => ({
    messages: options.summary,
    hasMore: options.hasMore ?? false,
    cursor: options.cursor ?? null,
  })

  host.endpoint.handle('host.session.subscribe', (params) => {
    calls.push({ method: 'host.session.subscribe', params })
    return { ok: true }
  })
  host.endpoint.handle('host.session.messages', (params) => {
    const p = params as MsgPageParams
    calls.push({ method: 'host.session.messages', params: p })
    if (p.fromRowid != null) return options.older ?? { messages: [], hasMore: false, cursor: null }
    if (p.detail === 'summary') return window()
    return { ...window(), messages: options.full ?? options.summary }
  })
  host.endpoint.handle('host.session.message.get', (params) => {
    calls.push({ method: 'host.session.message.get', params })
    return { message: options.resolved ?? msg({ id: 'm9', text: '' }) }
  })

  return {
    host,
    guest,
    calls,
    dispose() {
      host.dispose()
      guest.dispose()
      hostTransport.close()
      guestTransport.close()
    },
  }
}

const TWO_PHASE = (capability: string): boolean => capability === MESSAGES_DETAIL_CAPABILITY

test('先订阅再拉窗口；两阶段：summary 先渲染，重字段后台补齐', async () => {
  const h = fakeHost({
    summary: [
      msg({ id: 'u', role: 'user', text: '看看 a.ts', createdAt: 1 }),
      msg({ id: 't', role: 'tool', toolName: 'read_file', toolArgs: 'src/a.ts', text: '', deferred: true, createdAt: 2 }),
    ],
    full: [
      msg({ id: 'u', role: 'user', text: '看看 a.ts', createdAt: 1 }),
      msg({ id: 't', role: 'tool', toolName: 'read_file', toolArgs: 'src/a.ts', text: '完整输出', createdAt: 2 }),
    ],
  })
  const store = new ChatStore({ can: TWO_PHASE })
  store.attach(h.guest)
  await store.open('s1')

  // 订阅必须在拉窗口之前发出去（反了会漏掉这段窗口内的事件且永不再补）
  expect(h.calls[0].method).toBe('host.session.subscribe')
  expect(h.calls[1].method).toBe('host.session.messages')
  expect((h.calls[1].params as MsgPageParams).detail).toBe('summary')
  expect(store.messages().length).toBe(2)

  // 第二阶段：工具输出补回来，deferred 自然消失
  await waitFor('细节补齐', () => store.messages()[1].text === '完整输出')
  expect(store.messages()[1].deferred).toBeUndefined()
  store.reset()
  h.dispose()
})

test('电脑端没声明两阶段能力：一次拉全量（不会多发一次 summary）', async () => {
  const h = fakeHost({ summary: [msg({ id: 'u', role: 'user', text: 'hi', createdAt: 1 })] })
  const store = new ChatStore()
  store.attach(h.guest)
  await store.open('s1')

  const loads = h.calls.filter((call) => call.method === 'host.session.messages')
  expect(loads.length).toBe(1)
  expect((loads[0].params as MsgPageParams).detail).toBeUndefined()
  store.reset()
  h.dispose()
})

test('未打开会话的事件被忽略（不串会话）', async () => {
  const h = fakeHost({ summary: [msg({ id: 'u', role: 'user', text: '本地', createdAt: 1 })] })
  const store = new ChatStore()
  store.attach(h.guest)
  await store.open('s1')

  h.host.endpoint.emit('host.event.message.added', {
    sessionId: 'other',
    message: msg({ id: 'x', role: 'user', text: '别的会话', createdAt: 9 }),
  })
  h.host.endpoint.emit('host.event.message.stream', {
    sessionId: 'other',
    messageId: 'x',
    seq: 1,
    mode: 'full',
    text: '别的会话正在回复',
    final: false,
  })
  await sleep(30)
  expect(store.messages().map((m) => m.id)).toEqual(['u'])
  expect(store.streaming()).toBeNull()
  store.reset()
  h.dispose()
})

test('定稿消息按 id 幂等；`message.added` 到达时流式态收口', async () => {
  const h = fakeHost({ summary: [msg({ id: 'u', role: 'user', text: 'hi', createdAt: 1 })] })
  const store = new ChatStore()
  store.attach(h.guest)
  await store.open('s1')

  h.host.endpoint.emit('host.event.message.stream', {
    sessionId: 's1',
    messageId: 'a1',
    seq: 1,
    mode: 'full',
    text: '一半',
    final: false,
  })
  await waitFor('流式出现', () => store.streaming()?.text === '一半')

  const final = msg({ id: 'a1', role: 'assistant', text: '定稿正文', createdAt: 2 })
  h.host.endpoint.emit('host.event.message.added', { sessionId: 's1', message: final })
  h.host.endpoint.emit('host.event.message.added', { sessionId: 's1', message: final })
  await waitFor('定稿落地', () => store.messages().length === 2)
  await sleep(20)

  expect(store.messages().filter((m) => m.id === 'a1').length).toBe(1)
  expect(store.messages()[1].text).toBe('定稿正文')
  expect(store.streaming()).toBeNull()
  store.reset()
  h.dispose()
})

test('流式三分支：追加 / 重复丢弃 / 缺口拉全文对齐', async () => {
  const h = fakeHost({
    summary: [msg({ id: 'u', role: 'user', text: 'hi', createdAt: 1 })],
    resolved: msg({ id: 'm9', role: 'assistant', text: 'abcde 与权威全文', createdAt: 2 }),
  })
  const store = new ChatStore()
  store.attach(h.guest)
  await store.open('s1')

  // 首帧整段
  h.host.endpoint.emit('host.event.message.stream', {
    sessionId: 's1',
    messageId: 'm9',
    seq: 1,
    mode: 'full',
    text: 'abc',
    final: false,
  })
  await waitFor('首帧', () => store.streaming()?.text === 'abc')

  // 部分重叠 → 只补尾巴
  h.host.endpoint.emit('host.event.message.stream', {
    sessionId: 's1',
    messageId: 'm9',
    seq: 2,
    mode: 'delta',
    text: 'cde',
    offset: 2,
    final: false,
  })
  await waitFor('拼接', () => store.streaming()?.text === 'abcde')

  // 完全重复 → 正文不动，seq 推进
  h.host.endpoint.emit('host.event.message.stream', {
    sessionId: 's1',
    messageId: 'm9',
    seq: 3,
    mode: 'delta',
    text: 'abcde',
    offset: 0,
    final: false,
  })
  await waitFor('seq 推进', () => store.streaming()?.seq === 3)
  expect(store.streaming()?.text).toBe('abcde')

  // 缺口 → 拉全文重基准（本帧丢弃）
  h.host.endpoint.emit('host.event.message.stream', {
    sessionId: 's1',
    messageId: 'm9',
    seq: 4,
    mode: 'delta',
    text: 'zzz',
    offset: 99,
    final: false,
  })
  await waitFor('重基准', () => store.streaming()?.text === 'abcde 与权威全文')
  expect(h.calls.some((call) => call.method === 'host.session.message.get')).toBe(true)

  // final → 流式态清空（正文以 message.added 为准）
  h.host.endpoint.emit('host.event.message.stream', {
    sessionId: 's1',
    messageId: 'm9',
    seq: 5,
    mode: 'full',
    text: '权威全文',
    final: true,
  })
  await waitFor('收口', () => store.streaming() === null)
  store.reset()
  h.dispose()
})

test('messages.reset：窗口整体替换，旧消息不残留', async () => {
  const h = fakeHost({
    summary: [
      msg({ id: 'old1', role: 'user', text: '很早的问题', createdAt: 1 }),
      msg({ id: 'old2', role: 'assistant', text: '很早的回答', createdAt: 2 }),
    ],
  })
  const store = new ChatStore()
  store.attach(h.guest)
  await store.open('s1')
  expect(store.messages().length).toBe(2)

  // 电脑侧压缩了上下文：之后只给一条摘要
  h.host.endpoint.handle('host.session.messages', () => ({
    messages: [msg({ id: 'summary', role: 'system', text: '[上下文摘要] 前面聊了旧话题', createdAt: 3 })],
    hasMore: false,
    cursor: null,
  }))
  h.host.endpoint.emit('host.event.session.messages.reset', { sessionId: 's1' })
  await waitFor('整体重拉', () => store.messages().length === 1 && store.messages()[0].id === 'summary')
  store.reset()
  h.dispose()
})

test('上滑回补：更早的一页前置，重复页不产生重复消息', async () => {
  const h = fakeHost({
    summary: [
      msg({ id: 'b', role: 'user', text: '第二问', createdAt: 20 }),
      msg({ id: 'c', role: 'assistant', text: '第二答', createdAt: 30 }),
    ],
    hasMore: true,
    cursor: 100,
    older: {
      // 电脑侧的游标重叠时会自带重复（c 与本地重复）
      messages: [
        msg({ id: 'a', role: 'user', text: '第一问', createdAt: 10 }),
        msg({ id: 'c', role: 'assistant', text: '第二答', createdAt: 30 }),
      ],
      hasMore: false,
      cursor: null,
    },
  })
  const store = new ChatStore()
  store.attach(h.guest)
  await store.open('s1')
  expect(store.hasMore()).toBe(true)

  await store.loadOlder()
  expect(store.messages().map((m) => m.id)).toEqual(['a', 'b', 'c'])
  expect(store.hasMore()).toBe(false)
  store.reset()
  h.dispose()
})

test('换会话：窗口整体替换；同会话重开不重拉', async () => {
  const first = fakeHost({ summary: [msg({ id: 'a1', role: 'user', text: '会话一', createdAt: 1 })] })
  const store = new ChatStore()
  store.attach(first.guest)
  await store.open('s1')
  const before = first.calls.filter((call) => call.method === 'host.session.messages').length

  await store.open('s1')
  expect(first.calls.filter((call) => call.method === 'host.session.messages').length).toBe(before)

  // 第二个会话在同一个 endpoint 上给另一份窗口
  first.host.endpoint.handle('host.session.messages', (params) => {
    const p = params as MsgPageParams
    if (p.sessionId === 's2') {
      return { messages: [msg({ id: 'b1', role: 'user', text: '会话二', createdAt: 2 })], hasMore: false, cursor: null }
    }
    return { messages: [msg({ id: 'a1', role: 'user', text: '会话一', createdAt: 1 })], hasMore: false, cursor: null }
  })
  await store.open('s2')
  expect(store.sessionId()).toBe('s2')
  expect(store.messages().map((m) => m.id)).toEqual(['b1'])

  // 旧会话的推送到达时忽略
  first.host.endpoint.emit('host.event.message.added', {
    sessionId: 's1',
    message: msg({ id: 'a2', role: 'assistant', text: '会话一的新回答', createdAt: 3 }),
  })
  await sleep(30)
  expect(store.messages().map((m) => m.id)).toEqual(['b1'])
  store.reset()
  first.dispose()
})
