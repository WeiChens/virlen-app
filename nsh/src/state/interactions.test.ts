// M6 验收之一/二/三/四/六/七/八/九：交互注册表的同步与应答语义（docs/nsh-client/06 §7）。
//
// 走**真实协议层**（帧编解码 + 请求应答），只有字节通道是内存替身 —— 与
// `state/chat-send.test.ts` 同一套做法。

import { expect, test } from 'nsh/test'
import {
  createMemoryPair,
  type AnswerParams,
  type AnswerResult,
  type InteractionDTO,
} from '../shared/remote/index'
import { openEndpoint, type RemoteEndpoint } from '../shared/endpoint'
import { InteractionsStore } from './interactions'

function dto(patch: Partial<InteractionDTO> & { interactionId: string }): InteractionDTO {
  return {
    sessionId: 's1',
    kind: 'authorization',
    createdAt: 1,
    tier: 'low',
    ...patch,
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

interface FakeHostOptions {
  /** `host.interaction.list` 的应答（给函数就能让它在往返之间变化）。 */
  list?: () => InteractionDTO[]
  /** `host.interaction.answer` 的应答。 */
  answer?: (params: AnswerParams) => AnswerResult
}

interface FakeHost {
  host: RemoteEndpoint
  guest: RemoteEndpoint
  answers: AnswerParams[]
  readonly lists: number
  dispose(): void
  /** 新链路（模拟重连：旧订阅全丢）。 */
  reconnect(): RemoteEndpoint
}

function fakeHost(options: FakeHostOptions = {}): FakeHost {
  const [hostTransport, guestTransport] = createMemoryPair()
  const host = openEndpoint(hostTransport)
  const guest = openEndpoint(guestTransport)
  const answers: AnswerParams[] = []
  const state = { lists: 0 }

  host.endpoint.handle('host.interaction.list', () => {
    state.lists += 1
    return { interactions: options.list ? options.list() : [] }
  })
  host.endpoint.handle('host.interaction.answer', (params) => {
    const p = params as AnswerParams
    answers.push(p)
    return options.answer ? options.answer(p) : { accepted: true }
  })

  return {
    host,
    guest,
    answers,
    get lists() {
      return state.lists
    },
    dispose() {
      host.dispose()
      guest.dispose()
      hostTransport.close()
      guestTransport.close()
    },
    reconnect() {
      const [nextHostTransport, nextGuestTransport] = createMemoryPair()
      const nextHost = openEndpoint(nextHostTransport)
      nextHost.endpoint.handle('host.interaction.list', () => {
        state.lists += 1
        return { interactions: options.list ? options.list() : [] }
      })
      nextHost.endpoint.handle('host.interaction.answer', (params) => {
        const p = params as AnswerParams
        answers.push(p)
        return options.answer ? options.answer(p) : { accepted: true }
      })
      return openEndpoint(nextGuestTransport)
    },
  }
}

async function attached(h: FakeHost): Promise<InteractionsStore> {
  const store = new InteractionsStore()
  store.attach(h.guest)
  await waitFor('快照到达', () => !store.loading())
  return store
}

test('链路就绪后自动拉快照：排队中的两条都出现（不用等事件）', async () => {
  const h = fakeHost({
    list: () => [dto({ interactionId: 'i1' }), dto({ interactionId: 'i2', kind: 'choice' })],
  })
  const store = await attached(h)
  expect(store.items()).toHaveLength(2)
  expect(h.lists).toBe(1)
  store.reset()
  h.dispose()
})

test('requested 事件：新增；同 id 再来一次只更新内容，不重复', async () => {
  const h = fakeHost()
  const store = await attached(h)

  h.host.endpoint.emit('host.event.interaction.requested', {
    interaction: dto({ interactionId: 'i1', title: '第一次' }),
  })
  await waitFor('卡片到达', () => store.items().length === 1)

  h.host.endpoint.emit('host.event.interaction.requested', {
    interaction: dto({ interactionId: 'i1', title: '改过' }),
  })
  await waitFor('内容更新', () => store.items()[0].dto.title === '改过')
  expect(store.items()).toHaveLength(1)
  store.reset()
  h.dispose()
})

test('resolved(by:host)：卡片消失，且说一句「电脑已处理」', async () => {
  const h = fakeHost({ list: () => [dto({ interactionId: 'i1' })] })
  const store = await attached(h)

  h.host.endpoint.emit('host.event.interaction.resolved', {
    interactionId: 'i1',
    by: 'host',
    outcome: 'allow',
  })
  await waitFor('卡片收口', () => store.items().length === 0)
  expect(store.notice()).toBe('电脑已处理')
  store.reset()
  h.dispose()
})

test('resolved(outcome:expired) 说「已过期」；by:mobile 静默', async () => {
  const h = fakeHost({ list: () => [dto({ interactionId: 'i1' }), dto({ interactionId: 'i2' })] })
  const store = await attached(h)

  h.host.endpoint.emit('host.event.interaction.resolved', {
    interactionId: 'i1',
    by: 'mobile',
    outcome: 'deny',
  })
  await waitFor('自己答的收口', () => store.items().length === 1)
  expect(store.notice()).toBeNull()

  h.host.endpoint.emit('host.event.interaction.resolved', {
    interactionId: 'i2',
    by: 'host',
    outcome: 'expired',
  })
  await waitFor('过期收口', () => store.items().length === 0)
  expect(store.notice()).toBe('已过期（电脑侧不再等待）')
  store.reset()
  h.dispose()
})

test('高风险：不带 confirmed 的允许连 RPC 都不发；带了才发且原样带上', async () => {
  const h = fakeHost({ list: () => [dto({ interactionId: 'i1', tier: 'high', desc: 'rm -rf /' })] })
  const store = await attached(h)

  const rejected = await store.answer('i1', 'allow')
  expect(rejected).toBe(false)
  expect(h.answers).toHaveLength(0)
  expect(store.notice()).toBe('这是高风险操作，需要二次确认后才能批准')
  // 卡片仍然在（交互还有效）
  expect(store.items()).toHaveLength(1)

  const accepted = await store.answer('i1', 'allow', { confirmed: true })
  expect(accepted).toBe(true)
  expect(h.answers).toHaveLength(1)
  expect(h.answers[0].confirmed).toBe(true)
  expect(store.items()).toHaveLength(0)
  store.reset()
  h.dispose()
})

test('终端内确认：暂存在协议上不合法 → 不发 RPC、给一句人话', async () => {
  const h = fakeHost({ list: () => [dto({ interactionId: 'i1', presentation: 'terminal' })] })
  const store = await attached(h)

  const ok = await store.answer('i1', 'shelve')
  expect(ok).toBe(false)
  expect(h.answers).toHaveLength(0)
  expect(store.notice()).toBe('电脑端不支持该操作')
  expect(store.items()).toHaveLength(1)
  store.reset()
  h.dispose()
})

test('choose：多选与自定义回复都规范化后送出去；空回执不发 RPC', async () => {
  const h = fakeHost({ list: () => [dto({ interactionId: 'i1', kind: 'choice', multi: true })] })
  const store = await attached(h)

  const empty = await store.answer('i1', 'choose', { value: { selected: [], customReply: '  ' } })
  expect(empty).toBe(false)
  expect(h.answers).toHaveLength(0)
  expect(store.notice()).toBe('选择内容不能为空')

  const ok = await store.answer('i1', 'choose', {
    value: { selected: [' A ', 'B'], customReply: ' 再补一句 ' },
  })
  expect(ok).toBe(true)
  expect(h.answers[0].value).toEqual({ selected: ['A', 'B'], customReply: '再补一句' })
  store.reset()
  h.dispose()
})

test('accepted:false：五个原因五种提示，不抛异常；已失效的两种收卡片', async () => {
  const cases = [
    { reason: 'not-found' as const, keep: false, notice: '该请求已在电脑上处理（或已失效）' },
    { reason: 'already-settled' as const, keep: false, notice: '该请求已在电脑上处理' },
    { reason: 'confirm-required' as const, keep: true, notice: '这是高风险操作，需要二次确认后才能批准' },
    { reason: 'invalid-value' as const, keep: true, notice: '选择内容不能为空' },
    { reason: 'unsupported-by-host' as const, keep: true, notice: '电脑端不支持该操作' },
  ]
  for (const item of cases) {
    const h = fakeHost({
      list: () => [dto({ interactionId: 'i1' })],
      answer: () => ({ accepted: false, reason: item.reason }),
    })
    const store = await attached(h)
    const ok = await store.answer('i1', 'deny')
    expect(ok).toBe(false)
    expect(store.notice()).toBe(item.notice)
    expect(store.items()).toHaveLength(item.keep ? 1 : 0)
    store.reset()
    h.dispose()
  }
})

test('连点两次允许：只发一次 RPC', async () => {
  const h = fakeHost({
    list: () => [dto({ interactionId: 'i1' })],
    // 让应答慢一点，好在途时点第二下
    answer: () => ({ accepted: true }),
  })
  const store = await attached(h)

  const first = store.answer('i1', 'allow')
  const second = store.answer('i1', 'allow')
  const [a, b] = await Promise.all([first, second])
  expect(a).toBe(true)
  expect(b).toBe(false)
  expect(h.answers).toHaveLength(1)
  store.reset()
  h.dispose()
})

test('重连：拉新快照，卡片仍在位、不重复', async () => {
  const h = fakeHost({ list: () => [dto({ interactionId: 'i1' })] })
  const store = await attached(h)
  const before = h.lists

  const nextGuest = h.reconnect()
  store.attach(nextGuest)
  await waitFor('重连后重新拉', () => h.lists === before + 1)
  await waitFor('快照合并完', () => !store.loading())
  expect(store.items()).toHaveLength(1)
  store.reset()
  h.dispose()
})

test('resolved 到一张本端没有的卡片：静默（不冒出一句无关的「电脑已处理」）', async () => {
  const h = fakeHost()
  const store = await attached(h)
  h.host.endpoint.emit('host.event.interaction.resolved', {
    interactionId: 'nope',
    by: 'host',
    outcome: 'allow',
  })
  await sleep(20)
  expect(store.items()).toHaveLength(0)
  expect(store.notice()).toBeNull()
  store.reset()
  h.dispose()
})

test('快照竞态：拉取开始之后才到的卡片不能被快照当成僵尸删掉', async () => {
  let release: (() => void) | undefined
  const h = fakeHost()
  // 手工接管 list：让它挂起到我们推完事件
  h.host.endpoint.handle('host.interaction.list', () => {
    return new Promise<{ interactions: InteractionDTO[] }>((resolve) => {
      release = () => resolve({ interactions: [] })
    })
  })
  const store = new InteractionsStore()
  store.attach(h.guest)

  // 在快照回来之前，事件先到
  h.host.endpoint.emit('host.event.interaction.requested', {
    interaction: dto({ interactionId: 'late' }),
  })
  await waitFor('卡片到达', () => store.items().length === 1)

  release?.()
  await waitFor('快照合并完', () => !store.loading())
  // 快照里没有它，但它是「拉取开始之后」到的 → 必须留下
  expect(store.items()).toHaveLength(1)
  expect(store.items()[0].dto.interactionId).toBe('late')
  store.reset()
  h.dispose()
})

test('断开链路后应答：不发 RPC、不删卡片，提示「未连接」', async () => {
  const h = fakeHost({ list: () => [dto({ interactionId: 'i1' })] })
  const store = await attached(h)
  store.detach()

  const ok = await store.answer('i1', 'deny')
  expect(ok).toBe(false)
  expect(h.answers).toHaveLength(0)
  expect(store.notice()).toBe('未连接：应答没有发出去，卡片已保留')
  // 卡片还在：重连后还能答
  expect(store.items()).toHaveLength(1)
  store.reset()
  h.dispose()
})
