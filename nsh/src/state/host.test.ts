// 本机模式（S0 第 1 步）的闭环验收：**真的**起引擎、真的落库、事件真的回到 TSX。
//
// 没有模型 key 也能跑：没有可用 Provider 配置时走演示 Provider（一轮工具调用 + 一轮正文），
// 换掉的只有那一次 HTTP —— 引擎轮次、工具调度、SQLite、事件出口全走真路径（同 core-spike）。
//
// `dataDir: ''` → Rust 侧用系统临时目录：无头 runner 不授予任何可写目录（见 08-host-spike §4.6）。

import { expect, test } from 'nsh/test'
import type { HostEngine } from 'virlen-nsh-native'
import { HostStore, WELCOME_DRAFT_KEY } from './host'
import { textOf, imageRefsOf, reasoningOf, toMessageDTOs, type HostMessageDTO } from '../domain/host-messages'
import { copy } from '../domain/copy'
import { buildRows } from '../domain/message-rows'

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

test('本机模式：拖拽进来的本地图片按路径落成附件（字节走原生模块，不吃 JS 的 fs 能力）', async () => {
  const store = new HostStore({ dataDir: '' })
  await store.open()
  await store.openSession(null)

  // 真文件：`nsh test` 的 cwd 是 nsh 目录。读文件的是 Rust（`attach_image_path`），
  // 所以这条在测试宿主里也能真跑通 —— 换成 JS 的 `fs/promises.readFile` 就会被
  // `capabilities.fs.read` 拒（见 docs/nsh-client/ui-parity/10-message-list.md）。
  const ref = await store.attachImagePath('src/dev/fixtures/dot.png')
  expect(ref !== null && ref.startsWith('attachment://')).toBe(true)
  expect(store.pendingImages().length).toBe(1)
  expect(store.pendingImages()[0].name).toBe('dot.png')

  // 非图片：不进待发列表，错误文案由 Rust 给（前端不自己编一份）
  const before = store.pendingImages().length
  expect(await store.attachImagePath('nsh.json')).toBe(null)
  expect(store.pendingImages().length).toBe(before)
  expect(store.error() ?? '').toContain('只能添加图片')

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
  /** 设置快照 / 写入的回包（写 `settings` 覆盖整个快照，写 `saveSettings` 覆盖保存回包） */
  settings?: string
  saveSettings?: string
  /** 尾部窗口回包（不填：一个会话 + 空消息表）；要按会话 id 回不同内容就传函数 */
  openSession?: (sessionId: string | null) => string
  /** 历史回补：按游标给页（不填：空页 + 到底） */
  olderMessages?: (
    sessionId: string,
    beforeRowid: number | null | undefined,
    limit: number | null | undefined,
  ) => string | Promise<string>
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
  /** 用例注入引擎事件（`run-end` 这类）的出口：替身把监听器存这里 */
  let listener: ((line: string) => void) | null = null
  let demo = true
  /**
   * 设置快照（与 Rust `host_settings::snapshot` 同形）：`saveSettings` 把 patch 合并进来，
   * 下一次 `settings()` 就能看到 —— 「写完之后界面按引擎回来的值重置」靠它验。
   */
  let settings: Record<string, unknown> = {
    dataDir: 'C:\\Users\\x\\AppData\\Roaming\\JianWeichen.virlen',
    shared: true,
    desktopRunning: false,
    running: false,
    sandboxMode: 'on',
    allowEnvPrompt: true,
    permissions: [
      { name: 'terminal.normal.execute', decision: 'allow', default: 'allow' },
      { name: 'terminal.install.execute', decision: 'ask', default: 'ask' },
      { name: 'terminal.dangerous.execute', decision: 'ask', default: 'ask' },
      { name: 'script.execute', decision: 'ask', default: 'ask' },
      { name: 'terminal.background.execute', decision: 'ask', default: 'ask' },
      { name: 'sandbox.command.execute', decision: 'ask', default: 'ask' },
      { name: 'sandbox.script.execute', decision: 'ask', default: 'ask' },
    ],
    maxTokens: 8192,
    maxIterations: 5,
    maxToolRounds: 30,
    contextWindowTokens: 200_000,
    modelRequestRetryCount: 3,
    defaultWorkspace: '',
    imageMaxDimension: 1568,
    imageConvertFormat: 'jpeg',
    imageVisionAnalyzeOptimize: true,
    memoryEnabled: true,
    memoryNormalTopK: 20,
    memoryRedistillEnabled: true,
    sandboxRuleCount: 2,
    searchProviderCount: 1,
    searchProviderReady: true,
    searchProviderName: 'Tavily',
  }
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
    onEvent: (callback: (line: string) => void) => {
      listener = callback
      return 1
    },
    removeListener: () => {},
    /** 用例用：往 store 里投一行引擎事件（与真引擎同一条回调） */
    emit: (line: string) => {
      listener?.(line)
    },
    open: async () =>
      JSON.stringify({
        ok: true,
        dbPath: 'x.db',
        dataDir: 'C:\\Users\\x\\AppData\\Roaming\\JianWeichen.virlen',
        shared: true,
        demo: true,
        workspace: '/w',
        providerName: '',
        model: 'demo',
      }),
    sessions: async () => JSON.stringify({ ok: true, sessions: [] }),
    openSession: async (sessionId?: string | null) =>
      replies.openSession
        ? replies.openSession(sessionId ?? null)
        : JSON.stringify({
            ok: true,
            // 传了 id 就按它回（用例要模拟「切到另一个会话」）：替身默认的会话是 s1
            session: sessionId ? { ...session, id: sessionId } : session,
            messages: [],
          }),
    olderMessages: async (
      sessionId: string,
      beforeRowid?: number | null,
      limit?: number | null,
    ) =>
      replies.olderMessages
        ? await replies.olderMessages(sessionId, beforeRowid, limit)
        : JSON.stringify({ ok: true, messages: [], hasMore: false, oldestRowid: null }),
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
    // 设置：快照 / 写入（默认值、夹取、白名单都在 `host_settings.rs` 的单测里钉）
    settings: async () => replies.settings ?? JSON.stringify({ ok: true, settings }),
    saveSettings: async (patch: string) => {
      if (replies.saveSettings) return replies.saveSettings
      const object = JSON.parse(patch) as Record<string, unknown>
      // `permissions` 是增量表：与真引擎一样只改传入的那几条
      const nextPermissions = object.permissions as Record<string, string> | undefined
      delete object.permissions
      if (nextPermissions) {
        const list = settings.permissions as { name: string; decision: string }[]
        settings.permissions = list.map((item) =>
          nextPermissions[item.name] ? { ...item, decision: nextPermissions[item.name] } : item,
        )
      }
      settings = { ...settings, ...object }
      return JSON.stringify({ ...JSON.parse(summary()), settings })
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

// ==================== 忙时排队（引擎对同一会话的第二个 send 恒失败）====================

/** 往替身引擎里投一行事件（与真引擎同一条回调）。 */
function emitTo(engine: HostEngine, line: string): void {
  ;(engine as unknown as { emit: (line: string) => void }).emit(line)
}

/** 把替身的 send 换掉，并按顺序记下正文（用例看「谁在什么时候真的发了」）。 */
function recordSends(engine: HostEngine): string[] {
  const sent: string[] = []
  ;(engine as unknown as { send: (id: string, text: string) => Promise<string> }).send = async (
    _sessionId: string,
    text: string,
  ) => {
    sent.push(text)
    return JSON.stringify({ ok: true })
  }
  return sent
}

test('设置：快照原样搬进 store（权限已补默认、带数据根与共库标记）', async () => {
  const store = new HostStore({ engine: fakeEngine() })
  await store.open()
  await store.loadSettings()

  const settings = store.settings()
  expect(settings !== null).toBe(true)
  expect(settings!.shared).toBe(true)
  expect(settings!.dataDir.includes('JianWeichen.virlen')).toBe(true)
  expect(settings!.sandboxMode).toBe('on')
  expect(settings!.permissions.length).toBe(7)
  expect(
    settings!.permissions.find((item) => item.name === 'terminal.normal.execute')?.decision,
  ).toBe('allow')
  // 只读状态一起搬：搜索源能不能用、规则几条生效
  expect(settings!.searchProviderReady).toBe(true)
  expect(settings!.sandboxRuleCount).toBe(2)
})

test('设置：保存成功 → 提示条 + 快照按引擎回来的值重置；被拒 → 只弹错误，快照不动', async () => {
  const store = new HostStore({ engine: fakeEngine() })
  await store.open()
  await store.loadSettings()

  expect(
    await store.saveSettings({ sandboxMode: 'off', permissions: { 'script.execute': 'deny' } }),
  ).toBe(true)
  expect(store.error()).toBe(null)
  expect(store.notice()).toBe(copy.hostSettingsSaved)
  expect(store.settings()?.sandboxMode).toBe('off')
  expect(
    store.settings()?.permissions.find((item) => item.name === 'script.execute')?.decision,
  ).toBe('deny')
  // 权限表是**增量**：没动过的项不能被顺手改掉
  expect(
    store.settings()?.permissions.find((item) => item.name === 'terminal.install.execute')
      ?.decision,
  ).toBe('ask')

  // 被拒（这里有会话在回复）：错误条说清原因，界面上的值退回原样
  const rejected = fakeEngine({
    saveSettings: JSON.stringify({ ok: false, error: '有会话正在回复，先停止再改设置' }),
  })
  const other = new HostStore({ engine: rejected })
  await other.open()
  await other.loadSettings()
  const before = other.settings()?.sandboxMode
  expect(await other.saveSettings({ sandboxMode: 'off' })).toBe(false)
  expect((other.error() ?? '').includes('正在回复')).toBe(true)
  expect(other.settings()?.sandboxMode).toBe(before)
})

test('忙时发送 → 排队而不是报错；一轮结束后自动放行一条', async () => {
  const engine = fakeEngine()
  const sent = recordSends(engine)
  const store = new HostStore({ engine })
  await store.open()
  await store.openSession(null)

  expect(await store.send('第一条')).toBe(true)
  expect(store.working()).toBe(true)
  // 第二、第三条：引擎这会在忙（真引擎回「这个会话正在回复中」），排队
  expect(await store.send('第二条')).toBe(true)
  expect(await store.send('第三条')).toBe(true)
  expect(sent).toEqual(['第一条'])
  expect(store.queueFor('s1').map((item) => item.text)).toEqual(['第二条', '第三条'])
  // 排队不是错误：不弹错误条
  expect(store.error()).toBe(null)

  // 一轮真结束（引擎事件）→ 自动放行队首那一条；再结束 → 再放行一条
  emitTo(engine, JSON.stringify({ kind: 'run-end', sessionId: 's1' }))
  await waitUntil(() => sent.length === 2)
  expect(sent[1]).toBe('第二条')
  expect(store.queueFor('s1').map((item) => item.text)).toEqual(['第三条'])

  emitTo(engine, JSON.stringify({ kind: 'run-end', sessionId: 's1' }))
  await waitUntil(() => sent.length === 3)
  expect(sent[2]).toBe('第三条')
  expect(store.queueFor('s1').length).toBe(0)

  store.dispose()
}, 60_000)

test('排队的一条真的发失败 → 放回队首（用户的字不能因为一次失败就没了）', async () => {
  const engine = fakeEngine()
  const sent = recordSends(engine)
  const store = new HostStore({ engine })
  await store.open()
  await store.openSession(null)

  await store.send('第一条')
  await store.send('第二条')
  // 放行时引擎拒了（比如这一轮其实还没收敛）
  ;(engine as unknown as { send: () => Promise<string> }).send = async () =>
    JSON.stringify({ ok: false, error: '这个会话正在回复中' })

  emitTo(engine, JSON.stringify({ kind: 'run-end', sessionId: 's1' }))
  await waitUntil(() => (store.error() ?? '').length > 0)

  expect(store.queueFor('s1').map((item) => item.text)).toEqual(['第二条'])
  expect(sent).toEqual(['第一条'])

  store.dispose()
}, 60_000)

test('队列可逐条撤掉；删／归档会话时队列一并清空（不在后台开看不见的对话）', async () => {
  const engine = fakeEngine()
  recordSends(engine)
  const store = new HostStore({ engine })
  await store.open()
  await store.openSession(null)

  await store.send('第一条')
  await store.send('第二条')
  await store.send('第三条')
  store.removeQueued('s1', 0)
  expect(store.queueFor('s1').map((item) => item.text)).toEqual(['第三条'])

  expect(await store.deleteSession('s1')).toBe(true)
  expect(store.queueFor('s1').length).toBe(0)

  store.dispose()
}, 60_000)

// ==================== 历史分页（尾部窗口 + 往上回补） ====================

/** 一条引擎消息（只给用例需要的字段；其余与 core 同形） */
function engineMessage(id: string, role: string, text: string, timestamp: number) {
  return { id, role, content: text, timestamp }
}

/** 一页回包（字段名与 `host.rs::message_page_json` 逐字一致） */
function pageReply(messages: unknown[], hasMore: boolean, oldestRowid: number | null): string {
  return JSON.stringify({ ok: true, messages, hasMore, oldestRowid })
}

/** `open_session` 的回包（会话视图只给用例要的那几个字段） */
function openedReply(
  id: string,
  messages: unknown[],
  hasMore = false,
  oldestRowid: number | null = null,
): string {
  return JSON.stringify({
    ok: true,
    session: { id, title: '新会话', createdAt: 1, updatedAt: 2 },
    messages,
    hasMore,
    oldestRowid,
  })
}

/** 只有一条尾部消息、还有更早历史的会话（真实长会话打开时的形状） */
function tailOnlyReply(): string {
  return openedReply('s1', [engineMessage('m3', 'user', '最新一条', 3)], true, 3)
}

test('历史分页：开会话只回尾部窗口；回补一页就到底，重复的 id 不会出现两次', async () => {
  let calls = 0
  const engine = fakeEngine({
    openSession: () => tailOnlyReply(),
    olderMessages: () => {
      calls += 1
      // 第一页故意把尾部那条再带一遍（重叠页 / 重试的形状）
      return pageReply(
        [
          engineMessage('m1', 'user', '很早', 1),
          engineMessage('m2', 'assistant', '早的回复', 2),
          engineMessage('m3', 'user', '最新一条', 3),
        ],
        false,
        1,
      )
    },
  })
  const store = new HostStore({ engine })
  await store.open()
  await store.openSession('s1')

  expect(store.messages().map((message) => message.id)).toEqual(['m3'])
  expect(store.hasOlder()).toBe(true)

  await store.loadOlderMessages()
  expect(store.messages().map((message) => message.id)).toEqual(['m1', 'm2', 'm3'])
  expect(store.hasOlder()).toBe(false)

  // 到底之后不再打引擎（否则贴顶每帧一次 IPC）
  await store.loadOlderMessages()
  expect(calls).toBe(1)
  store.dispose()
})

test('历史分页：窗口首条不是 user 就继续往前取（前插不能把工具组合并掉）', async () => {
  const pages: Record<string, string> = {
    // 恰好一条 tool：不够一屏、且首条不是轮次起点 → 必须再往上一页
    '3': pageReply([engineMessage('t1', 'tool', '工具输出', 2)], true, 2),
    '2': pageReply([engineMessage('u1', 'user', '问题', 1)], false, 1),
  }
  const engine = fakeEngine({
    openSession: () => tailOnlyReply(),
    olderMessages: (_sessionId, beforeRowid) => pages[String(beforeRowid)] ?? pageReply([], false, null),
  })
  const store = new HostStore({ engine })
  await store.open()
  await store.openSession('s1')
  await store.loadOlderMessages()

  expect(store.messages().map((message) => message.id)).toEqual(['u1', 't1', 'm3'])
  expect(store.hasOlder()).toBe(false)
  store.dispose()
})

test('历史分页：回补期间切走会话 → 那一页丢掉，不许塞进新会话', async () => {
  let release: () => void = () => {}
  const gate = new Promise<void>((resolve) => {
    release = resolve
  })
  const engine = fakeEngine({
    openSession: (id) => (id === 's2' ? openedReply('s2', []) : tailOnlyReply()),
    olderMessages: async () => {
      await gate
      return pageReply([engineMessage('m2', 'assistant', 's1 的历史', 2)], false, 2)
    },
  })
  const store = new HostStore({ engine })
  await store.open()
  await store.openSession('s1')

  const pending = store.loadOlderMessages()
  // 切到另一个会话（替身按 id 回会话，消息表是空的）
  await store.openSession('s2')
  release()
  await pending

  expect(store.current()?.id).toBe('s2')
  expect(store.messages()).toEqual([])
  store.dispose()
})

test('历史分页：检索跳到很早的一条 → 一页页往上找，找到才滚', async () => {
  const pages: Record<string, string> = {
    // 每页都是升序（core 的 `get_message_page` 保证旧→新）
    '5': pageReply([engineMessage('m3', 'assistant', '中间回复', 3), engineMessage('m4', 'user', '中间', 4)], true, 3),
    '3': pageReply([engineMessage('m1', 'assistant', '目标回复', 1), engineMessage('m2', 'user', '目标问题', 2)], false, 1),
  }
  const engine = fakeEngine({
    openSession: () => openedReply('s1', [engineMessage('m5', 'user', '最新', 5)], true, 5),
    olderMessages: (_sessionId, beforeRowid) => pages[String(beforeRowid)] ?? pageReply([], false, null),
  })
  const store = new HostStore({ engine })
  await store.open()
  await store.openSession('s1')

  await store.ensureMessageLoaded('s1', 'm2')
  expect(store.messages().map((message) => message.id)).toEqual(['m1', 'm2', 'm3', 'm4', 'm5'])
  expect(store.hasOlder()).toBe(false)
  store.dispose()
})

test('历史分页：一轮结束重拉会话（只得尾部窗口）不会丢掉已加载的旧历史', async () => {
  let ended = false
  const engine = fakeEngine({
    // 重拉只回尾部：一开始一条，跑完一轮多一条回复
    openSession: () =>
      openedReply(
        's1',
        ended
          ? [engineMessage('m3', 'user', '最新', 3), engineMessage('m4', 'assistant', '新的回复', 4)]
          : [engineMessage('m3', 'user', '最新', 3)],
        true,
        3,
      ),
    olderMessages: () =>
      pageReply(
        [engineMessage('m1', 'user', '很早', 1), engineMessage('m2', 'assistant', '早的回复', 2)],
        false,
        1,
      ),
  })
  const store = new HostStore({ engine })
  await store.open()
  await store.openSession('s1')
  await store.loadOlderMessages()
  expect(store.hasOlder()).toBe(false)

  // `finishRun` 的重拉：以库为权威，但不能把已经拉上来的两页抹掉
  ended = true
  await store.openSession('s1')
  expect(store.messages().map((message) => message.id)).toEqual(['m1', 'm2', 'm3', 'm4'])
  // 已经到底过（旧历史里最早那一条以上没有东西了）：入口不该又冒出来
  expect(store.hasOlder()).toBe(false)
  store.dispose()
})

/**
 * 流式：引擎一轮里每 ~33ms 回一帧**增量**（`patch.contentDelta` / `reasoningDelta`）。
 *
 * 这条用例钉的是「宿主到底有没有把它们拼起来」—— 漏接的表现不是“慢一点”，而是气泡在整轮结束
 * 前一直是空的（只剩重拉库的那一刻才一次性出现）。帧形状见
 * `virlen-core/src/agent/llm_round.rs::flush_stream_state`。
 *
 * 不推 `run-end`：它会按库重拉，而替身的「库」里没有这条消息（收口路径由真引擎的用例盖）。
 */
test('流式：增量帧逐条拼进那条 AI 消息（正文 / 思考各一条线）', async () => {
  const engine = fakeEngine()
  const store = new HostStore({ engine })
  await store.open()
  await store.openSession('s1')

  const emit = (line: unknown): void => {
    ;(engine as unknown as { emit: (text: string) => void }).emit(JSON.stringify(line))
  }
  const frame = (patch: Record<string, unknown>): void =>
    emit({
      kind: 'event',
      sessionId: 's1',
      event: { type: 'assistant_message_updated', data: { messageId: 'a1', patch } },
    })
  const message = () => store.messages().find((item) => item.id === 'a1')!
  const dto = () => toMessageDTOs(store.messages())[0]

  // 创建：空正文 + streaming（引擎一定先发这一条，后面的 patch 才有着落处）
  emit({
    kind: 'event',
    sessionId: 's1',
    event: {
      type: 'assistant_message_created',
      data: { message: { id: 'a1', role: 'assistant', content: '', timestamp: 1, streaming: true } },
    },
  })
  expect(store.messages().length).toBe(1)

  frame({ reasoningDelta: '先看时间。', streaming: true })
  expect(reasoningOf(dto())).toBe('先看时间。')

  frame({ contentDelta: '现在是', streaming: true })
  frame({ contentDelta: '下午三点。', streaming: true })
  expect(textOf(message().content)).toBe('现在是下午三点。')
  // 还在流：思考块据此说「正在思考…」
  expect(message().streaming).toBe(true)

  // 定稿帧：全文覆盖 + streaming:false（工具调用后 / 一轮结束时引擎都这么发）
  frame({ content: '现在是下午三点。', reasoningContent: '先看时间。', reasoningElapsedMs: 1200, streaming: false })
  expect(textOf(message().content)).toBe('现在是下午三点。')
  expect(message().streaming).toBe(false)
  expect(reasoningOf(dto())).toBe('先看时间。')

  // 别的会话的帧不写进当前消息表（用户在跑的同时切走，旧会话仍在推事件）
  emit({
    kind: 'event',
    sessionId: 's2',
    event: { type: 'assistant_message_updated', data: { messageId: 'a1', patch: { contentDelta: '不该出现' } } },
  })
  expect(textOf(message().content)).toBe('现在是下午三点。')

  // 没先收到创建事件的 id：不凭空造一条缺 role 的消息（宁可等，也不错位）
  emit({
    kind: 'event',
    sessionId: 's1',
    event: { type: 'assistant_message_updated', data: { messageId: 'ghost', patch: { contentDelta: 'x' } } },
  })
  expect(store.messages().some((item) => item.id === 'ghost')).toBe(false)

  store.dispose()
})

