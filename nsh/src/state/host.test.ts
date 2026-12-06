// 本机模式（S0 第 1 步）的闭环验收：**真的**起引擎、真的落库、事件真的回到 TSX。
//
// 没有模型 key 也能跑：没有可用 Provider 配置时走演示 Provider（一轮工具调用 + 一轮正文），
// 换掉的只有那一次 HTTP —— 引擎轮次、工具调度、SQLite、事件出口全走真路径（同 core-spike）。
//
// `dataDir: ''` → Rust 侧用系统临时目录：无头 runner 不授予任何可写目录（见 08-host-spike §4.6）。

import { expect, test } from 'nsh/test'
import type { HostEngine } from 'virlen-nsh-native'
import { HostStore, WELCOME_DRAFT_KEY } from './host'
import { textOf, imageRefsOf } from '../domain/host-messages'

async function waitUntil(check: () => boolean, timeoutMs = 60_000): Promise<void> {
  const deadline = Date.now() + timeoutMs
  while (!check() && Date.now() < deadline) {
    await new Promise((resolve) => setTimeout(resolve, 50))
  }
}

test('本机模式：发一条 → 引擎跑完（工具 + 正文）→ 落库并上屏', async () => {
  const store = new HostStore({ dataDir: '' })
  await store.open()
  expect(store.status()).toBe('ready')
  expect(store.info()?.demo).toBe(true)

  await store.openSession(null)
  const session = store.current()
  expect(session !== null).toBe(true)

  await store.send('现在几点？')
  await waitUntil(() => !store.working())

  const roles = store.messages().map((message) => message.role)
  expect(roles).toContain('user')
  expect(roles).toContain('assistant')
  expect(roles).toContain('tool')

  const tools = store.messages().filter((message) => message.role === 'tool')
  expect(tools.length).toBe(1)
  expect(textOf(tools[0].content).trim().length > 0).toBe(true)

  // 以库为权威重拉：重开同一个会话，消息还在（落库不是内存幻觉）
  const id = session!.id
  await store.openSession(id)
  const assistants = store.messages().filter((message) => message.role === 'assistant')
  expect(assistants.length > 0).toBe(true)
  expect(
    assistants.some((message) => textOf(message.content).trim().length > 0),
  ).toBe(true)

  // 一轮结束的事实交给页面发系统通知：标题 / 预览 / 成功失败
  const notice = store.takeRunEnded()
  expect(notice?.sessionId).toBe(id)
  expect(notice?.failed).toBe(false)
  expect(notice?.title).toBe(store.sessions().find((item) => item.id === id)?.title)
  expect((notice?.preview ?? '').length > 0).toBe(true)
  // 取走即清：页面重挂时不该把旧的一轮再弹一遍
  expect(store.takeRunEnded()).toBe(null)

  store.dispose()
}, 90_000)

test('本机模式：两个新会话各自独立，列表按更新时间给出', async () => {
  const store = new HostStore({ dataDir: '' })
  await store.open()

  await store.openSession(null)
  const first = store.current()
  await store.openSession(null)
  const second = store.current()
  expect(first !== null && second !== null).toBe(true)
  expect(first!.id === second!.id).toBe(false)
  expect(store.sessions().some((session) => session.id === first!.id)).toBe(true)

  store.dispose()
}, 60_000)

// 真引擎验收：路径校验 / 「只在开始前可改」/ 落库三件都在 Rust，替身盖不到
test('本机模式：新会话可在开始前换目录；发过消息之后被引擎拒', async () => {
  const store = new HostStore({ dataDir: '' })
  await store.open()
  await store.openSession(null)
  // 端级工作目录一定是个存在的目录（设置里的 defaultWorkspace → 用户主目录 → 数据根）
  const dir = store.info()?.workspace ?? ''
  expect(dir.length > 0).toBe(true)

  expect(await store.setWorkspace(dir)).toBe(true)
  expect((store.current()?.workspace ?? '').length > 0).toBe(true)
  // 目录在不在是 Rust 现查的（canonical 形式可能与输入不同，所以只钉子「存在」）
  expect(store.current()?.workspaceExists).toBe(true)
  expect(store.error()).toBe(null)

  // 不存在的目录：引擎报错，会话视图不变
  const kept = store.current()?.workspace
  expect(await store.setWorkspace('relative/not-a-dir')).toBe(false)
  expect(store.current()?.workspace).toBe(kept)
  expect((store.error() ?? '').includes('绝对路径')).toBe(true)

  // 跑一轮（演示 Provider 真跑引擎）→ 会话已开始，之后改目录被拒（即使目录没变）
  await store.send('工作目录锁定的验收')
  await waitUntil(() => !store.working())
  expect(await store.setWorkspace(dir)).toBe(false)
  expect((store.error() ?? '').includes('已经开始了')).toBe(true)

  store.dispose()
}, 90_000)

/**
 * 配置导入 / 模型切换的**回包驱动的状态翻转**（真导入会用桌面端的真实配置，不适合进用例）。
 *
 * 引擎换替身：这里要钉的是「回包 → info / catalog / notice / error」这一段接线，
 * 不是 Rust 侧怎么读库（那个由 host.rs 的单测钉）。
 */
interface FakeReplies {
  importSettings?: string
  models?: string
  useModel?: string
  send?: string
  saveProvider?: string
  deleteProvider?: string
  fetchModels?: string
  verifyProvider?: string
  setSessionModel?: string
  setSessionEffort?: string
  renameSession?: string
  setWorkspace?: string
  deleteSession?: string
  updateSessionFlags?: string
  context?: string
  compress?: string
  cancelCompress?: string
  /** 取消被调用的会话 id（用例用来看「到底打没打到引擎」） */
  cancelled?: string[]
}

/** 替身里的一份 Provider 清单（形状与本机接口一致：有 `keyHint`、没有密钥原文）。 */
interface FakeProvider {
  id: string
  name: string
  templateName: string
  type: string
  baseUrl: string
  enabled: boolean
  hasKey: boolean
  keyHint: string
  models: string[]
}

function fakeEngine(replies: FakeReplies = {}): HostEngine {
  // 引擎是**有状态的**：`useModel` 之后 `models()` 回的 `current` 会跟着变。
  // 替身若无状态，就会把「切完之后重新拉清单」误报成「没切成功」（第一次就这么红的）。
  let current: { providerId: string; modelId: string } | null = { providerId: 'p1', modelId: 'm1' }
  let demo = true
  let providers: FakeProvider[] = [
    {
      id: 'p1',
      name: 'DeepSeek',
      templateName: 'deepseek',
      type: 'openai',
      baseUrl: 'https://api.deepseek.com',
      enabled: true,
      hasKey: true,
      keyHint: '…abcd',
      models: ['m1', 'm2'],
    },
    {
      id: 'p2',
      name: 'openCode',
      templateName: 'custom',
      type: 'openai',
      baseUrl: 'https://localhost:1/v1',
      enabled: false,
      hasKey: false,
      keyHint: '',
      models: [],
    },
  ]
  /** 写操作的回包：summary + `providers` / `current` */
  const summary = (extra: Record<string, unknown> = {}): string => {
    const picked = providers.find((provider) => provider.id === current?.providerId)
    return JSON.stringify({
      ok: true,
      dbPath: 'x.db',
      demo,
      workspace: '/w',
      providerName: picked?.name ?? '',
      model: current?.modelId ?? 'demo',
      current,
      providers,
      ...extra,
    })
  }
  /** 会话视图（与 Rust 侧 `session_view` 同形）：模型与强度都是**会话级**的 */
  let session: Record<string, unknown> = {
    id: 's1',
    title: '新会话',
    createdAt: 1,
    updatedAt: 2,
    workspace: '/w',
    model: 'm1',
    providerId: 'p1',
    providerName: 'DeepSeek',
    effort: '',
    effortEffective: 'low',
    effortOptions: ['low', 'high'],
    working: false,
  }
  const sessionReply = (patch: Record<string, unknown>): string => {
    session = { ...session, ...patch }
    const base = JSON.parse(summary()) as Record<string, unknown>
    return JSON.stringify({ ...base, session })
  }
  const engine = {
    ready: true,
    onEvent: () => 1,
    removeListener: () => {},
    open: async () =>
      JSON.stringify({
        ok: true,
        dbPath: 'x.db',
        demo: true,
        workspace: '/w',
        providerName: '',
        model: 'demo',
      }),
    sessions: async () => JSON.stringify({ ok: true, sessions: [] }),
    openSession: async () => JSON.stringify({ ok: true, session, messages: [] }),
    send: async () => replies.send ?? JSON.stringify({ ok: true }),
    cancel: () => JSON.stringify({ ok: true }),
    answer: async () => JSON.stringify({ ok: true }),
    importSettings: async () => replies.importSettings ?? JSON.stringify({ ok: true, demo: true }),
    models: async () =>
      replies.models ??
      JSON.stringify({
        ok: true,
        demo,
        current,
        providers: providers.map((provider) => ({
          id: provider.id,
          name: provider.name,
          type: provider.type,
          enabled: provider.enabled,
          hasKey: provider.hasKey,
          models: provider.models,
        })),
      }),
    useModel: async (providerId: string, modelId: string) => {
      if (replies.useModel) return replies.useModel
      current = { providerId, modelId }
      return JSON.stringify({
        ok: true,
        dbPath: 'x.db',
        demo: false,
        workspace: '/w',
        providerName: 'DeepSeek',
        model: modelId,
      })
    },
    providerCatalog: () =>
      JSON.stringify({
        ok: true,
        types: [
          { type: 'openai', label: 'OpenAI 兼容' },
          { type: 'anthropic', label: 'Anthropic' },
          { type: 'responses', label: 'OpenAI Responses' },
        ],
        templates: [
          { templateName: 'custom', label: '自定义', type: 'openai', baseUrl: '' },
        ],
      }),
    providers: async () => summary(),
    saveProvider: async (raw: string) => {
      if (replies.saveProvider) return replies.saveProvider
      const draft = JSON.parse(raw) as {
        id: string
        name: string
        templateName: string
        type: string
        baseUrl: string
        apiKey: string | null
        models: string[]
        enabled: boolean
      }
      const id = draft.id || 'prov-new'
      const old = providers.find((provider) => provider.id === id)
      const entry: FakeProvider = {
        id,
        name: draft.name || draft.type,
        templateName: draft.templateName,
        type: draft.type,
        baseUrl: draft.baseUrl,
        enabled: draft.enabled,
        // `null` = 不修改：替身也按这个语义走（否则「改名字丢密钥」这条错就不会被发现）
        hasKey: draft.apiKey !== null || (old?.hasKey ?? false),
        keyHint: draft.apiKey !== null ? '…1234' : (old?.keyHint ?? ''),
        models: draft.models,
      }
      providers = [...providers.filter((provider) => provider.id !== id), entry]
      demo = false
      current = { providerId: id, modelId: draft.models[0] ?? '' }
      return summary()
    },
    deleteProvider: async (id: string) => {
      if (replies.deleteProvider) return replies.deleteProvider
      providers = providers.filter((provider) => provider.id !== id)
      if (current?.providerId === id) {
        current = null
        demo = providers.length === 0
      }
      return summary()
    },
    fetchModels: async () =>
      replies.fetchModels ?? JSON.stringify({ ok: true, models: ['m9', 'm10'] }),
    verifyProvider: async () =>
      replies.verifyProvider ?? JSON.stringify({ ok: true, text: 'pong' }),
    setSessionModel: async (_sessionId: string, providerId: string, modelId: string) =>
      replies.setSessionModel ??
      sessionReply({
        providerId,
        model: modelId,
        providerName: providers.find((provider) => provider.id === providerId)?.name ?? '',
      }),
    setSessionEffort: async (_sessionId: string, effort: string) =>
      replies.setSessionEffort ?? sessionReply({ effort }),
    renameSession: async (_sessionId: string, title: string) =>
      // 替身按真引擎的口径 trim（Rust 侧 `normalize_title` 才是权威）
      replies.renameSession ?? sessionReply({ title: title.trim() }),
    // 工作目录：替身不校验（绝对路径 / 目录存在 / 0 条消息都由 host.rs 的单测钉）
    setWorkspace: async (_sessionId: string, workspace: string) =>
      replies.setWorkspace ?? sessionReply({ workspace, workspaceExists: true }),
    deleteSession: async (_sessionId: string) =>
      replies.deleteSession ?? JSON.stringify({ ok: true }),
    updateSessionFlags: async (
      _sessionId: string,
      pinned?: boolean | null,
      archived?: boolean | null,
    ) =>
      replies.updateSessionFlags ??
      sessionReply({
        ...(pinned === null || pinned === undefined ? {} : { pinned }),
        ...(archived === null || archived === undefined ? {} : { archived }),
      }),
    // 压缩：占用固定给 45%（值得压）；done 回包里带一条真形状的 summary 消息
    context: async (sessionId: string) =>
      replies.context ??
      JSON.stringify({
        ok: true,
        sessionId,
        tokens: 90_000,
        tokensText: '90k',
        windowTokens: 200_000,
        windowText: '200k',
        percent: 45,
        canCompress: true,
        reason: null,
        mode: 'ai',
      }),
    compress: async (_sessionId: string, mode: string) =>
      replies.compress ??
      JSON.stringify({
        ok: true,
        outcome: 'done',
        mode,
        beforeText: '90k',
        beforePercent: 45,
        afterText: '12.5k',
        afterPercent: 6,
        omittedChars: 0,
        messageCount: 7,
        elapsedMs: 1200,
        usageText: '3k',
        estimated: false,
        message: {
          id: 'sum-1',
          role: 'summary',
          content: '压缩后的摘要正文',
          timestamp: 3,
          uiData: { compressMode: mode, contextTokens: 12500 },
        },
      }),
    cancelCompress: (sessionId: string) => {
      replies.cancelled?.push(sessionId)
      return replies.cancelCompress ?? JSON.stringify({ ok: true, cancelled: true })
    },
  }
  return engine as unknown as HostEngine
}

test('本机模式：没有选中会话时直接发送 → 先建会话再发', async () => {
  const store = new HostStore({ engine: fakeEngine() })
  await store.open()
  // 欢迎态：还没选会话
  expect(store.current()).toBe(null)

  const accepted = await store.send('你好')

  expect(accepted).toBe(true)
  expect(store.current()?.id).toBe('s1')
  expect(store.messages().some((message) => message.role === 'user')).toBe(true)

  store.dispose()
})

test('本机模式：发送被拒 → 回 false 并撤掉乐观气泡（草稿由输入区还原）', async () => {
  const store = new HostStore({
    engine: fakeEngine({ send: JSON.stringify({ ok: false, error: '引擎没接' }) }),
  })
  await store.open()
  await store.openSession(null)
  const before = store.messages().length

  const accepted = await store.send('你好')

  expect(accepted).toBe(false)
  expect(store.messages().length).toBe(before)
  expect((store.error() ?? '').includes('引擎没接')).toBe(true)

  store.dispose()
})

test('本机模式：导入桌面端配置 → 演示模式解除，模型行换成真配置', async () => {
  const store = new HostStore({
    engine: fakeEngine({
      importSettings: JSON.stringify({
        ok: true,
        dbPath: 'x.db',
        demo: false,
        workspace: '/w',
        providerName: 'DeepSeek',
        model: 'deepseek-v4-flash',
        imported: ['providers', 'defaultSelectModel'],
        source: 'C:/Users/x/AppData/Roaming/JianWeichen.virlen/virlen.db',
      }),
    }),
  })
  await store.open()
  expect(store.info()?.demo).toBe(true)

  await store.importSettings()

  expect(store.info()?.demo).toBe(false)
  expect(store.info()?.providerName).toBe('DeepSeek')
  expect(store.info()?.model).toBe('deepseek-v4-flash')
  expect((store.notice() ?? '').includes('DeepSeek')).toBe(true)
  expect((store.notice() ?? '').includes('2 项')).toBe(true)
  expect(store.error()).toBe(null)

  store.dispose()
})

test('本机模式：导入失败如实报错，不悄悄抹掉演示模式', async () => {
  const store = new HostStore({
    engine: fakeEngine({
      importSettings: JSON.stringify({
        ok: false,
        error: '本机库已有配置，未覆盖（要重导请先清空本机 app_settings）',
      }),
    }),
  })
  await store.open()

  await store.importSettings()

  expect(store.info()?.demo).toBe(true)
  expect((store.error() ?? '').includes('已有配置')).toBe(true)
  expect(store.notice()).toBe(null)

  store.dispose()
})

test('本机模式：模型清单只报「有没有密钥」，当前值取引擎的那一对', async () => {
  const store = new HostStore({ engine: fakeEngine() })
  await store.open()
  await store.loadCatalog()

  expect(store.catalog().length).toBe(2)
  expect(store.catalog()[1].enabled).toBe(false)
  expect(store.catalog()[1].hasKey).toBe(false)
  // 当前值以引擎回的 `current` 为准（不是设置里的 defaultSelectModel）
  expect(store.selected()?.providerId).toBe('p1')
  expect(store.selected()?.modelId).toBe('m1')

  store.dispose()
})

test('本机模式：换模型 → 标题行 / 高亮 / 提示都跟着变', async () => {
  const store = new HostStore({ engine: fakeEngine() })
  await store.open()
  await store.loadCatalog()

  await store.useModel('p1', 'm2')

  expect(store.info()?.model).toBe('m2')
  expect(store.selected()?.modelId).toBe('m2')
  expect((store.notice() ?? '').includes('DeepSeek')).toBe(true)
  expect((store.notice() ?? '').includes('m2')).toBe(true)
  expect(store.error()).toBe(null)

  store.dispose()
})

test('本机模式：换模型失败报错，不动标题行', async () => {
  const store = new HostStore({
    engine: fakeEngine({
      useModel: JSON.stringify({ ok: false, error: '这个 Provider 不存在或已停用' }),
    }),
  })
  await store.open()
  await store.loadCatalog()
  const before = store.info()?.model

  await store.useModel('p2', 'm9')

  expect(store.info()?.model).toBe(before)
  expect((store.error() ?? '').includes('已停用')).toBe(true)

  store.dispose()
})

// ==================== 改 key / 加 Provider ====================

const NEW_PROVIDER = {
  id: '',
  name: 'MyLocal',
  templateName: 'custom',
  type: 'anthropic',
  baseUrl: 'http://127.0.0.1:8080/v1',
  apiKey: 'sk-test-1234',
  models: ['m9'],
  enabled: true,
}

test('本机模式：保存一家 Provider → 演示模式解除、清单与当前模型都跟着换', async () => {
  const store = new HostStore({ engine: fakeEngine() })
  await store.open()
  await store.loadProviderCatalog()
  await store.loadProviders()
  expect(store.providers().length).toBe(2)
  expect(store.providerCatalog()?.types.length).toBe(3)
  expect(store.info()?.demo).toBe(true)

  const saved = await store.saveProvider(NEW_PROVIDER)

  expect(saved).toBe(true)
  expect(store.info()?.demo).toBe(false)
  expect(store.info()?.providerName).toBe('MyLocal')
  expect(store.providers().some((provider) => provider.name === 'MyLocal')).toBe(true)
  // 新增后默认模型指向它的第一个模型（否则还会停在演示期那个 "demo"）
  expect(store.selected()?.modelId).toBe('m9')
  expect((store.notice() ?? '').includes('MyLocal')).toBe(true)
  expect(store.error()).toBe(null)

  store.dispose()
})

test('本机模式：保存被拒 → 回 false，演示模式与清单都不变', async () => {
  const store = new HostStore({
    engine: fakeEngine({
      saveProvider: JSON.stringify({
        ok: false,
        error: '启用中的 Provider 至少要有一个模型（可先点「获取模型列表」）',
      }),
    }),
  })
  await store.open()
  await store.loadProviders()
  const before = store.providers().length

  const saved = await store.saveProvider({ ...NEW_PROVIDER, models: [] })

  expect(saved).toBe(false)
  expect(store.info()?.demo).toBe(true)
  expect(store.providers().length).toBe(before)
  expect((store.error() ?? '').includes('至少')).toBe(true)
  expect(store.notice()).toBe(null)

  store.dispose()
})

test('本机模式：删除一家 Provider → 清单少一条、提示条报名字', async () => {
  const store = new HostStore({ engine: fakeEngine() })
  await store.open()
  await store.loadProviders()

  const removed = await store.deleteProvider('p1')

  expect(removed).toBe(true)
  expect(store.providers().length).toBe(1)
  expect(store.providers().some((provider) => provider.id === 'p1')).toBe(false)
  expect((store.notice() ?? '').includes('DeepSeek')).toBe(true)

  store.dispose()
})

test('本机模式：拉模型列表 / 验证连接 → 提示条说事实，失败如实报错', async () => {
  const store = new HostStore({ engine: fakeEngine() })
  await store.open()

  const models = await store.fetchModels({ providerId: 'p1', type: 'openai', baseUrl: 'https://x.y' })
  expect(models).toEqual(['m9', 'm10'])
  expect((store.notice() ?? '').includes('2 个模型')).toBe(true)

  const text = await store.verifyProvider({ providerId: 'p1', model: 'm1' })
  expect(text).toBe('pong')
  expect((store.notice() ?? '').includes('pong')).toBe(true)

  store.dispose()

  // 401 一类必须原样带回（界面要能告诉用户「是 key 不对」而不是「操作失败」）
  const failing = new HostStore({
    engine: fakeEngine({
      fetchModels: JSON.stringify({ ok: false, error: 'API Error (401): invalid api key' }),
      verifyProvider: JSON.stringify({ ok: false, error: 'API Error (401): invalid api key' }),
    }),
  })
  await failing.open()

  expect(await failing.fetchModels({ providerId: 'p1' })).toBe(null)
  expect((failing.error() ?? '').includes('401')).toBe(true)
  expect(await failing.verifyProvider({ providerId: 'p1', model: 'm1' })).toBe(null)
  expect((failing.error() ?? '').includes('invalid api key')).toBe(true)

  failing.dispose()
})

test('本机模式：换模型与推理强度是会话级的（不写端级默认）', async () => {
  const store = new HostStore({ engine: fakeEngine() })
  await store.open()
  await store.loadCatalog()
  await store.openSession(null)
  expect(store.current()?.model).toBe('m1')

  await store.setSessionModel('p1', 'm2')
  expect(store.current()?.model).toBe('m2')
  expect((store.notice() ?? '').includes('m2')).toBe(true)
  // 端级默认没被改：别的会话与新会话还是 m1
  expect(store.info()?.model).toBe('m1')

  await store.setSessionEffort('high')
  expect(store.current()?.effort).toBe('high')
  expect((store.notice() ?? '').includes('high')).toBe(true)

  await store.setSessionEffort('')
  expect(store.current()?.effort).toBe('')

  store.dispose()
})

test('本机模式：没有会话时选模型 = 换端级默认（新会话用它）', async () => {
  const store = new HostStore({ engine: fakeEngine() })
  await store.open()
  await store.loadCatalog()

  // 欢迎态：`setSessionModel` 退化成 `useModel`，否则这个选择会默默丢掉
  await store.setSessionModel('p1', 'm9')

  expect(store.current()).toBe(null)
  expect(store.info()?.model).toBe('m9')
  expect(store.selected()?.modelId).toBe('m9')

  store.dispose()
})

test('本机模式：会话模型 / 强度被拒 → 报错且不动当前值', async () => {
  const store = new HostStore({
    engine: fakeEngine({
      setSessionModel: JSON.stringify({ ok: false, error: '这个会话正在回复，先停止再换模型' }),
      setSessionEffort: JSON.stringify({ ok: false, error: '这个模型服务不支持这个推理强度：xhigh' }),
    }),
  })
  await store.open()
  await store.openSession(null)
  const before = store.current()?.model

  await store.setSessionModel('p1', 'm2')
  expect(store.current()?.model).toBe(before)
  expect((store.error() ?? '').includes('正在回复')).toBe(true)

  store.clearError()
  await store.setSessionEffort('xhigh')
  expect(store.current()?.effort).toBe('')
  expect((store.error() ?? '').includes('xhigh')).toBe(true)

  store.dispose()
})

test('本机模式：置顶 / 归档只改标记位（不动 updatedAt）；归档当前会话回欢迎态', async () => {
  const store = new HostStore({ engine: fakeEngine() })
  await store.open()
  await store.openSession(null)
  const before = store.current()!

  expect(await store.setSessionFlags(before.id, { pinned: true })).toBe(true)
  expect(store.current()?.pinned).toBe(true)
  // 置顶不是对话活动：跟着改 updatedAt 会让它在时间分组里跳位
  expect(store.current()?.updatedAt).toBe(before.updatedAt)

  expect(await store.setSessionFlags(before.id, { archived: true })).toBe(true)
  expect(store.current()).toBe(null)
  expect(store.messages().length).toBe(0)

  store.dispose()
})

test('本机模式：置顶 / 归档被拒 → 报错且标记不变', async () => {
  const store = new HostStore({
    engine: fakeEngine({
      updateSessionFlags: JSON.stringify({ ok: false, error: '会话不存在（可能已被删除）' }),
    }),
  })
  await store.open()
  await store.openSession(null)

  expect(await store.setSessionFlags('s1', { pinned: true })).toBe(false)
  expect((store.error() ?? '').includes('不存在')).toBe(true)
  expect(store.current()?.pinned).toBeFalsy()

  store.dispose()
})

test('本机模式：改名只换标题（不动 updatedAt，也不换模型）', async () => {
  const store = new HostStore({ engine: fakeEngine() })
  await store.open()
  await store.openSession(null)
  const before = store.current()!

  expect(await store.renameSession(before.id, '  新标题  ')).toBe(true)

  expect(store.current()?.title).toBe('新标题')
  // 重命名不是对话活动：跟着改 updatedAt 会让侧栏跳位、时间分组也跟着错
  expect(store.current()?.updatedAt).toBe(before.updatedAt)
  expect(store.current()?.model).toBe(before.model)

  store.dispose()
})

test('本机模式：消息检索（跨会话命中 / 会话内范围 / 空关键词不查库）', async () => {
  const store = new HostStore({ dataDir: '' })
  await store.open()
  await store.openSession(null)
  const first = store.current()!.id
  await store.send('检索用的关键词甲乙丙')
  await waitUntil(() => !store.working())

  // 跨会话：关键词是自己发过的正文，命中会话就是那一条
  await store.searchMessages('关键词甲乙丙', null)
  expect(store.searchHits().length > 0).toBe(true)
  const hit = store.searchHits()[0]
  expect(hit.sessionId).toBe(first)
  expect(hit.role).toBe('user')
  expect(hit.text.includes('关键词甲乙丙')).toBe(true)

  // 会话内范围：换个会话搜同一个词 → 没命中（不是「检索坏了」）
  await store.openSession(null)
  const second = store.current()!.id
  expect(second === first).toBe(false)
  await store.searchMessages('关键词甲乙丙', second)
  expect(store.searchHits().length).toBe(0)

  // 空关键词：清空结果且不报错（它不是一次「失败」）
  await store.searchMessages('   ', null)
  expect(store.searchHits().length).toBe(0)
  expect(store.searchQuery()).toBe('')
  expect(store.error()).toBe(null)

  store.dispose()
}, 90_000)

test('本机模式：检索翻页 —— 沿同一条件续页、追加不重复；换词即作废游标', async () => {
  type Call = { query: string; sessionId?: string; role?: string; cursor?: string }
  const calls: Call[] = []
  const hit = (id: string): Record<string, unknown> => ({
    id,
    sessionId: 's1',
    role: 'user',
    text: `命中 ${id}`,
    timestamp: 10,
    sessionTitle: '新会话',
  })
  // 两页：首页两条 + 游标，续页一条 + 没有更多（与 core 的回包同形）
  const pages = [
    { ok: true, items: [hit('a'), hit('b')], hasMore: true, nextCursor: { timestamp: 20, rowid: 2 } },
    { ok: true, items: [hit('c')], hasMore: false, nextCursor: null },
  ]
  const engine = {
    ready: true,
    onEvent: () => 1,
    removeListener: () => {},
    open: async () => JSON.stringify({ ok: true, dbPath: 'x.db', workspace: '/w' }),
    sessions: async () => JSON.stringify({ ok: true, sessions: [] }),
    searchMessages: async (query: string, sessionId?: string, role?: string, cursor?: string) => {
      calls.push({ query, sessionId, role, cursor })
      return JSON.stringify(cursor ? pages[1] : pages[0])
    },
  } as unknown as HostEngine

  const store = new HostStore({ engine })
  await store.open()

  await store.searchMessages('甲词', null, 'user')
  expect(store.searchHits().map((item) => item.id)).toEqual(['a', 'b'])
  expect(store.searchMore()).toBe(true)
  // 高亮用的是「这批结果的关键词」，不是输入框里正在打的字
  expect(store.searchQuery()).toBe('甲词')
  expect(calls[0]).toEqual({ query: '甲词', sessionId: undefined, role: 'user', cursor: undefined })

  // 续页：带上游标，条件仍是首页那份（不是面板此刻的输入）
  await store.loadMoreSearch()
  expect(store.searchHits().map((item) => item.id)).toEqual(['a', 'b', 'c'])
  expect(store.searchMore()).toBe(false)
  expect(calls[1].query).toBe('甲词')
  expect(calls[1].role).toBe('user')
  expect(calls[1].cursor).toBe(JSON.stringify({ timestamp: 20, rowid: 2 }))

  // 没有下一页之后再点：空操作（不会再发一次请求）
  await store.loadMoreSearch()
  expect(calls.length).toBe(2)

  // 换词 = 从头查：不带游标、结果整批替换；`all` 交给引擎是「不指定角色」
  await store.searchMessages('乙词', null)
  expect(calls[2].query).toBe('乙词')
  expect(calls[2].cursor).toBe(undefined)
  expect(calls[2].role).toBe(undefined)
  expect(store.searchHits().map((item) => item.id)).toEqual(['a', 'b'])

  store.dispose()
})

test('本机模式：角色过滤贯通到 core（我 / AI / 工具各查各的）', async () => {
  const store = new HostStore({ dataDir: '' })
  await store.open()
  await store.openSession(null)
  await store.send('角色筛选用到的关键词丙丁戊')
  await waitUntil(() => !store.working())

  await store.searchMessages('关键词丙丁戊', null, 'user')
  expect(store.searchHits().length > 0).toBe(true)
  expect(store.searchHits().every((item) => item.role === 'user')).toBe(true)

  // 演示 Provider 的助手正文不含这个词 → 0 条不是「过滤坏了」
  await store.searchMessages('关键词丙丁戊', null, 'assistant')
  expect(store.searchHits().length).toBe(0)

  // 工具行要显式选 `tool` 才查（core 的 None 只含 user / assistant）
  await store.searchMessages('关键词丙丁戊', null, 'tool')
  expect(store.searchHits().length).toBe(0)

  store.dispose()
}, 90_000)

test('本机模式：从检索命中跳过去 → 打开那个会话并设好跳转目标', async () => {
  const store = new HostStore({ engine: fakeEngine() })
  await store.open()
  await store.openSession(null)

  await store.jumpToHit({
    id: 'm9',
    sessionId: 's1',
    role: 'user',
    text: '命中片段',
    timestamp: 3,
    sessionTitle: '新会话',
  })

  expect(store.current()?.id).toBe('s1')
  expect(store.jump()?.messageId).toBe('m9')
  // 换个会话本身就要把跳转目标清掉（否则消息流会去高亮一条不属于它的消息）
  await store.openSession(null)
  expect(store.jump()).toBe(null)

  store.dispose()
})

test('本机模式：选图落成附件 → 发送带引用 → 历史消息里的图能读回 data URL', async () => {
  const store = new HostStore({ dataDir: '' })
  await store.open()
  await store.openSession(null)

  // 真字节（core 会算 sha256 并按内容寻址落盘）；无头环境不必是真 PNG
  const bytes = Uint8Array.from([137, 80, 78, 71, 13, 10, 26, 10, 1, 2, 3, 4])
  await store.attachImage({ name: 'dot.png', type: 'image/png', bytes })
  expect(store.pendingImages().length).toBe(1)
  const ref = store.pendingImages()[0].url
  expect(ref.startsWith('attachment://')).toBe(true)

  await store.send('这张图是什么', [ref])
  await waitUntil(() => !store.working())
  // 发送成功即清空待发（否则下一轮会重复带图）
  expect(store.pendingImages().length).toBe(0)

  // 落库的消息带着引用（重开同一个会话也还在）
  const id = store.current()!.id
  await store.openSession(id)
  const withImage = store
    .messages()
    .find((message) => message.role === 'user' && imageRefsOf(message.content).length > 0)
  expect(withImage !== undefined).toBe(true)
  expect(imageRefsOf(withImage!.content)).toEqual([ref])

  // 气泡那条路：引用 → data URL
  await store.ensureAttachmentUrl(ref)
  const dataUrl = store.attachmentUrl(ref)
  expect(dataUrl !== null && dataUrl.startsWith('data:image/png;base64,')).toBe(true)

  store.dispose()
}, 90_000)

test('本机模式：草稿按会话分开（各是各的，删会话时清掉）', async () => {
  const store = new HostStore({ engine: fakeEngine() })
  await store.open()
  await store.openSession(null)
  const id = store.current()!.id

  store.setDraft(WELCOME_DRAFT_KEY, '欢迎页那格')
  store.setDraft(id, '写一半的字')

  // 三个键是两个世界：会话自己的、欢迎页的、别的会话的
  expect(store.draftFor(id)).toBe('写一半的字')
  expect(store.draftFor(WELCOME_DRAFT_KEY)).toBe('欢迎页那格')
  expect(store.draftFor('s2')).toBe('')

  // 空串 = 删掉这一格（不留一堆空键）
  store.setDraft(id, '')
  expect(store.draftFor(id)).toBe('')
  expect(Object.keys(store.drafts()).includes(id)).toBe(false)

  // 删会话时一并丢掉它的草稿（列表里已经看不到它，再也不会被填回去）
  store.setDraft(id, '还在写')
  store.setDraftCursor(id, 2)
  expect(await store.deleteSession(id)).toBe(true)
  expect(store.draftFor(id)).toBe('')
  expect(store.draftCursorFor(id)).toBe(0)

  store.dispose()
})

test('本机模式：草稿光标跟着文字存（越界夹取、清字即清光标、两格互不影响）', async () => {
  const store = new HostStore({ engine: fakeEngine() })
  await store.open()
  await store.openSession(null)
  const id = store.current()!.id

  // 新建这一格时就是「刚打完」的样子：光标在末尾
  store.setDraft(id, '写一半的字')
  expect(store.draftCursorFor(id)).toBe(5)

  store.setDraftCursor(id, 3)
  expect(store.draftCursorFor(id)).toBe(3)

  // 越界（历史脏数据 / 外部改了文字）→ 夹到正文内
  store.setDraftCursor(id, 99)
  expect(store.draftCursorFor(id)).toBe(5)
  store.setDraftCursor(id, -5)
  expect(store.draftCursorFor(id)).toBe(0)
  store.setDraftCursor(id, 3)

  // 文字变短 → 光标跟着夹（发送失败还原时也会走到这里）
  store.setDraft(id, '短')
  expect(store.draftCursorFor(id)).toBe(1)

  // 两格各是各的：改一格的文字不动另一格的光标
  store.setDraft('s2', 'abc')
  store.setDraftCursor('s2', 2)
  store.setDraft(id, '又写长了一点')
  expect(store.draftCursorFor(id)).toBe(1)
  expect(store.draftCursorFor('s2')).toBe(2)

  // 没有这格草稿就没有光标可记：空串只有 0 一个位置
  store.setDraftCursor('s3', 5)
  expect(store.draftCursorFor('s3')).toBe(0)

  // 清字即清光标：下次这格有新字时不会突然把光标放到上一次的位置
  store.setDraft(id, '')
  expect(store.draftCursorFor(id)).toBe(0)
  store.setDraft(id, '新写的')
  expect(store.draftCursorFor(id)).toBe(3)

  store.dispose()
})

test('本机模式：删掉当前会话 → 回欢迎态，且不新建一条', async () => {
  const store = new HostStore({ engine: fakeEngine() })
  await store.open()
  await store.openSession(null)
  expect(store.current()?.id).toBe('s1')

  expect(await store.deleteSession('s1')).toBe(true)

  expect(store.current()).toBe(null)
  expect(store.messages().length).toBe(0)
  expect(store.working()).toBe(false)

  store.dispose()

  // 引擎拒绝时如实说原因（正在回复时删除会把库写成孤儿消息）
  const failing = new HostStore({
    engine: fakeEngine({
      deleteSession: JSON.stringify({ ok: false, error: '这个会话正在回复，先停止再删除' }),
    }),
  })
  await failing.open()
  await failing.openSession(null)

  expect(await failing.deleteSession('s1')).toBe(false)
  expect((failing.error() ?? '').includes('正在回复')).toBe(true)
  expect(failing.current()?.id).toBe('s1')

  failing.dispose()
})

/**
 * 压缩：占用 / 能不能压都是引擎算好的，本端只搬运。
 *
 * 为什么不在这里验 40%：那是 core `should_compress` 的口径（host.rs 单测钉），
 * 本端自己算一份只会让面板与闸各说一套。
 */
test('压缩：占用快照原样搬运（百分比 / 能不能压 / 默认方式）', async () => {
  const store = new HostStore({ engine: fakeEngine() })
  await store.open()
  await store.openSession(null)

  await store.loadContext()
  const context = store.context()
  expect(context?.percent).toBe(45)
  expect(context?.tokensText).toBe('90k')
  expect(context?.windowText).toBe('200k')
  expect(context?.canCompress).toBe(true)
  expect(context?.reason).toBe(null)
  expect(context?.mode).toBe('ai')

  // 引擎说不能压：原句带回来（面板直接用，不另写一句）
  const blocked = new HostStore({
    engine: fakeEngine({
      context: JSON.stringify({
        ok: true,
        sessionId: 's1',
        tokens: 24_000,
        tokensText: '24k',
        windowTokens: 200_000,
        windowText: '200k',
        percent: 12,
        canCompress: false,
        reason: '当前上下文很充裕（12%，24k / 200k），无需压缩',
        mode: 'raw',
      }),
    }),
  })
  await blocked.open()
  await blocked.openSession(null)
  await blocked.loadContext()
  expect(blocked.context()?.canCompress).toBe(false)
  expect(blocked.context()?.reason ?? '').toContain('很充裕')
  expect(blocked.context()?.mode).toBe('raw')

  blocked.dispose()
  store.dispose()
})

test('压缩：done → 摘要消息追加且出结果行；skipped → 只给 notice，不弹错误', async () => {
  const store = new HostStore({ engine: fakeEngine() })
  await store.open()
  await store.openSession(null)

  await store.compress('ai')
  const messages = store.messages()
  expect(messages[messages.length - 1].role).toBe('summary')
  expect(store.compressReport() ?? '').toContain('已压缩（AI 摘要）')
  expect(store.compressReport() ?? '').toContain('12.5k')
  expect(store.error()).toBe(null)
  expect(store.compressing()).toBe(false)

  // skipped（上下文充裕）不是失败：notice 一条、不追加消息、错误条不弹
  const skipped = new HostStore({
    engine: fakeEngine({
      compress: JSON.stringify({
        ok: true,
        outcome: 'skipped',
        reason: '当前上下文很充裕（12%，24k / 200k），无需压缩',
      }),
    }),
  })
  await skipped.open()
  await skipped.openSession(null)
  await skipped.compress('raw')
  expect(skipped.notice() ?? '').toContain('很充裕')
  expect(skipped.error()).toBe(null)
  expect(skipped.messages().some((message) => message.role === 'summary')).toBe(false)

  // 真失败才进错误条
  const failing = new HostStore({
    engine: fakeEngine({ compress: JSON.stringify({ ok: false, error: 'AI 摘要需要可用的 Provider' }) }),
  })
  await failing.open()
  await failing.openSession(null)
  await failing.compress('ai')
  expect(failing.error() ?? '').toContain('Provider')
  expect(failing.compressing()).toBe(false)

  failing.dispose()
  skipped.dispose()
  store.dispose()
})

test('压缩：停止只打到引擎，收尾交给回包（不自己报「已取消」）', async () => {
  const cancelled: string[] = []
  const store = new HostStore({ engine: fakeEngine({ cancelled }) })
  await store.open()
  await store.openSession(null)

  store.cancelCompress()
  expect(cancelled).toEqual(['s1'])
  // 提示由 `compress()` 的回包给（outcome=cancelled）—— 两处都报会自相矛盾
  expect(store.notice()).toBe(null)
  expect(store.error()).toBe(null)

  store.dispose()
})

test('工作目录：改成功 → 会话视图与通知跟着换；引擎拒绝时只弹错误条，不动会话', async () => {
  const store = new HostStore({ engine: fakeEngine() })
  await store.open()
  await store.openSession(null)
  expect(store.current()?.workspace).toBe('/w')

  expect(await store.setWorkspace('E:/notes')).toBe(true)
  expect(store.current()?.workspace).toBe('E:/notes')
  // 目录在不在是 Rust 现查的（面板据此说一句实话）
  expect(store.current()?.workspaceExists).toBe(true)
  expect(store.notice() ?? '').toContain('E:/notes')
  expect(store.error()).toBe(null)

  // 引擎拒绝（会话已经开始 / 目录不存在）：原句回给界面，会话视图不能被改
  const refused = new HostStore({
    engine: fakeEngine({
      setWorkspace: JSON.stringify({
        ok: false,
        error: '这个会话已经开始了（3 条消息）：工作目录在会话开始时定下，之后不能再改',
      }),
    }),
  })
  await refused.open()
  await refused.openSession(null)
  expect(await refused.setWorkspace('E:/other')).toBe(false)
  expect(refused.current()?.workspace).toBe('/w')
  expect((refused.error() ?? '').includes('已经开始了')).toBe(true)

  // 没有当前会话（面板本来也不会出现）：不去打引擎
  const idle = new HostStore({ engine: fakeEngine() })
  await idle.open()
  expect(await idle.setWorkspace('E:/x')).toBe(false)
  expect(idle.error()).toBe(null)

  idle.dispose()
  refused.dispose()
  store.dispose()
})
