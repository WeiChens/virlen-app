// 本机模式的状态（S0 第 1 步）：一个 `HostEngine`（Rust 侧常驻引擎）+ 它的会话 / 消息 / 事件。
//
// 与客端的 `ChatStore` 的分工：那份管的是**远端窗口**（两阶段加载 / 回补 / 重连 resync），
// 这里管的是**本机引擎**—— 消息由引擎直落 SQLite，事件经 `onEvent` 回来。
// 因此这里不做增量拼装以外的事：`assistant_message_updated` 带的是**全文**（`patch.content`），
// 收到就整条替换，不需要 delta 对齐那套（那是给窄带链路用的）。
//
// ⚠️ 事件里的 `sessionId` 必须与当前会话一致才应用：用户在跑的同时切到别的会话时，
// 旧会话的事件不能写进新会话的消息表。

import { signal } from 'nsh'
import { HostEngine } from 'virlen-nsh-native'
import { copy } from '../domain/copy'
import { previewText, type RunNotice } from '../domain/host-notify'
import type { EngineMessage } from '../domain/host-messages'
import { imageRefsOf, textOf } from '../domain/host-messages'

export interface HostInfo {
  dbPath: string
  /** 没有可用的 Provider 配置 → 演示模式（界面必须显示） */
  demo: boolean
  workspace: string
  providerName: string
  model: string
}

export interface HostSession {
  id: string
  title: string
  createdAt: number
  updatedAt: number
  workspace?: string | null
  /** 目录现在还在不在（`null` = 会话没记目录，跟随端级默认）：面板据此说一句实话 */
  workspaceExists?: boolean | null
  model?: string
  working?: boolean
  /** 这个会话自己的 Provider（桌面端模型是**会话级**的；端级默认只决定新会话） */
  providerId?: string
  providerName?: string
  /** 会话级推理强度（空串 = 跟随 Provider 默认） */
  effort?: string
  /** 这一轮真的会下发的强度（上者回退到 Provider 默认之后的值） */
  effortEffective?: string
  /** 这家能选的档位（空 = 没有这个控件，anthropic 一类） */
  effortOptions?: string[]
  /** 置顶：不进时间分组，侧栏最上面一组 */
  pinned?: boolean
  /** 归档：侧栏默认不显示（置顶同理，两者独立） */
  archived?: boolean
}

/**
 * 一条检索命中。
 *
 * `text` 是引擎截好的**命中片段**（围绕首个命中处，过长已省略）：界面不自己截，
 * 否则两边截法一差，用户看到的上下文就跟库里对不上。
 */
export interface HostSearchHit {
  id: string
  sessionId: string
  /** `user` / `assistant` / `tool` / `system` */
  role: string
  text: string
  timestamp: number
  sessionTitle: string
  workspace?: string | null
  toolName?: string | null
}

/**
 * 检索的角色过滤。
 *
 * `all` 交给引擎时是「不指定」（`None`）—— core 的口径只含 `user` / `assistant`，
 * 工具行要显式选 `tool`（与桌面端检索弹窗的四段同口径）。
 */
export type HostSearchRole = 'all' | 'user' | 'assistant' | 'tool'

/** 一条待发图片：落盘后的引用 + 文件名（预览 URL 由输入区自己管，store 不碰 DOM 能力）。 */
export interface HostPendingImage {
  /** `attachment://<sha256>.<ext>`（已经落在附件目录里） */
  url: string
  name: string
}

/** 压缩方式（与 core `CompressMode` / 桌面端、手机端同一取值域）。 */
export type HostCompressMode = 'ai' | 'raw'

/**
 * 会话的上下文占用（`context` 回包）。
 *
 * 数字与百分比都由 Rust 算好：本端**不拿 0.4 去比** —— 两处口径分叉时，面板会说
 * 「可以压」而引擎回「无需压缩」，用户只会觉得按钮坏了。
 */
export interface HostContext {
  sessionId: string
  /** 还没有任何用量数据时为 `null` */
  tokens: number | null
  tokensText: string | null
  windowTokens: number
  windowText: string
  percent: number | null
  canCompress: boolean
  /** 不能压的原因（`canCompress` 时为 `null`）。直接展示，不在本端另写一句 */
  reason: string | null
  /** 设置里的默认方式（面板用来标「默认」） */
  mode: HostCompressMode
}

/** 一次待应答的用户交互（审批卡）。`data` 的形状由 `type` 决定（引擎侧权威）。 */
export interface HostInteraction {
  requestId: string
  sessionId: string
  type: string
  data: unknown
}

/** 一家 Provider 的可选项（`hasKey` 只报有没有，**不回传密钥**）。 */
export interface HostProviderInfo {
  id: string
  name: string
  type: string
  enabled: boolean
  hasKey: boolean
  models: string[]
}

/** 当前生效的 Provider / 模型（引擎侧解析出来的，不是设置里的原值）。 */
export interface HostModelSelection {
  providerId: string
  modelId: string
}

/**
 * 编辑用的一家 Provider：字段与桌面端 `ProviderConfig` 同名同层。
 *
 * ⚠️ **没有** `apiKey` 原文 —— 只有 `hasKey` 与掩码 `keyHint`（`sk-…ab12`）。回写时 `apiKey` 传
 * `null` 就是「不修改」：密钥从头到尾没上过界面。
 */
export interface HostProviderDetail {
  id: string
  name: string
  templateName: string
  /** `openai` / `anthropic` / `responses`（gemini 要 JS 桥，本端不给） */
  type: string
  baseUrl: string
  enabled: boolean
  hasKey: boolean
  /** 密钥尾号掩码；没有密钥时是空串 */
  keyHint: string
  models: string[]
}

/** 新建 Provider 时的供应商模板（与桌面端同一份 `provider_catalog.json`）。 */
export interface HostProviderTemplate {
  templateName: string
  label: string
  type: string
  baseUrl: string
  officialLink?: string | null
}

/** 本端的目录：协议白名单 + 模板（已剔除要 JS 桥的 gemini）。 */
export interface HostProviderCatalog {
  types: { type: string; label: string }[]
  templates: HostProviderTemplate[]
}

/** 提交给引擎的一份 Provider 草稿。`apiKey: null` = 保持原密钥。 */
export interface HostProviderDraft {
  /** 空串 = 新增 */
  id: string
  name: string
  templateName: string
  type: string
  baseUrl: string
  apiKey: string | null
  models: string[]
  enabled: boolean
}

/** 探测（拉模型列表 / 验连接）的入参：留空的字段按 `providerId` 从库里取。 */
export interface HostProviderProbe {
  providerId?: string
  type?: string
  baseUrl?: string
  apiKey?: string
  model?: string
}

export type HostStatus = 'idle' | 'opening' | 'ready' | 'error'

/**
 * 欢迎页（还没建会话）那格草稿的键。
 *
 * 用空串而不是 `'new'`：会话 id 不会为空串，两者永不撞。
 */
export const WELCOME_DRAFT_KEY = ''

/**
 * 一格输入草稿：文字 + 光标（UTF-16 位置）。
 *
 * 两者**存同一格**：分开存（各一个映射）迟早出现「A 的字 + B 的光标」，
 * 而那种错只表现为「切回来光标在别处」，很难查。
 */
export interface HostDraft {
  text: string
  /** 光标位置；有选区时取起点（切回来给一个光标，不还原选区，见 08 §8.18）。 */
  cursor: number
}

export interface HostStoreOptions {
  /** 数据根；不传用 `process.dataDir`（无头用例里是 null → Rust 侧用临时目录） */
  dataDir?: string | null
  /** 注入引擎（用例可换成替身） */
  engine?: HostEngine
}

interface Envelope {
  kind?: string
  sessionId?: string
  event?: { type?: string; data?: unknown; error?: string }
  name?: string
  payload?: unknown
  error?: string
}

/** `HostEngine` 各方法的 JSON 回包（`ok` + 各自字段）。 */
interface HostReply {
  ok?: boolean
  error?: string
  [key: string]: unknown
}

export class HostStore {
  readonly status = signal<HostStatus>('idle')
  readonly info = signal<HostInfo | null>(null)
  readonly sessions = signal<HostSession[]>([])
  readonly current = signal<HostSession | null>(null)
  readonly messages = signal<EngineMessage[]>([])
  readonly working = signal(false)
  readonly interactions = signal<HostInteraction[]>([])
  /**
   * 刚结束的一轮（`run-end` 写下，页面取走就清）：系统通知的输入。
   *
   * 放在 store 而不是页面里：结束时用户可能已经切到别的会话，那一刻只有 store 还知道
   * 「哪一条结束了、标题是什么」。读走即清（`takeRunEnded`）—— 页面重挂时不该把旧的一轮再弹一遍。
   */
  readonly runEnded = signal<RunNotice | null>(null)
  readonly error = signal<string | null>(null)
  /** 「成事了」的一句话（导入配置之类）；错误走 `error`，两者不同时存在 */
  readonly notice = signal<string | null>(null)
  /** 可选的 Provider / 模型（面板打开时拉） */
  readonly catalog = signal<HostProviderInfo[]>([])
  readonly selected = signal<HostModelSelection | null>(null)
  /** 编辑用的 Provider 清单（密钥只有掩码） */
  readonly providers = signal<HostProviderDetail[]>([])
  /** 供应商目录：协议白名单 + 模板（只拉一次） */
  readonly providerCatalog = signal<HostProviderCatalog | null>(null)
  /**
   * 输入草稿：按会话 id 存（`WELCOME_DRAFT_KEY` = 欢迎页那一格）。
   *
   * 与桌面端同口径（那边是 `getSessionInput(sessionId)`）：切走再切回来字还在，
   * 切到别的会话时不该看见上一个会话没发出去的字。不落盘（桌面端也只放内存）。
   * 文字与光标在同一格里（见 `HostDraft`）。
   */
  readonly drafts = signal<Readonly<Record<string, HostDraft>>>({})
  /** 当前这批检索命中（空 = 没搜过 / 没命中）；`searchMore` 说明引擎还有下一页 */
  readonly searchHits = signal<HostSearchHit[]>([])
  /** 还有下一页（面板底部「加载更多」是否出现） */
  readonly searchMore = signal(false)
  readonly searching = signal(false)
  /**
   * 这批结果对应的**生效关键词**（trim 后的），片段高亮只能用它。
   *
   * 不读输入框里正在打的字：边打边查时那一格可能已经换了词，而屏上的结果还是上一批的 ——
   * 拿新词去高亮旧片段会一处都标不出来，看起来就是「高亮坏了」。
   */
  readonly searchQuery = signal('')
  /**
   * 待发图片（这一条消息的附件）。
   *
   * 不按会话存：附件的语义是「这一条消息要带的东西」，切会话就该清掉 —— 与草稿（跨会话保留）
   * 刻意不同。发送成功即清空；失败保留（用户不必重选）。
   */
  readonly pendingImages = signal<HostPendingImage[]>([])
  /**
   * 附件引用 → `data:` URL 的缓存（key 是 `attachment://…`）。
   *
   * 本端没有桌面端的自定义协议：气泡里的历史图只能由 Rust 读出 data URL 再喂 `<Image>`。
   * 按内容哈希命名 ⇒ 同一张图跟会话无关，只搬一次。
   */
  readonly attachmentUrls = signal<Readonly<Record<string, string>>>({})
  /** 压缩面板的上下文占用快照（`null` = 还没读 / 读失败） */
  readonly context = signal<HostContext | null>(null)
  /** 正在压缩：面板据此把「开始」换成「停止」并禁掉方式选择 */
  readonly compressing = signal(false)
  /** 上一次压缩的结果行（面板里显示；切会话即清） */
  readonly compressReport = signal<string | null>(null)
  /**
   * 从检索结果跳过去要滚到的那条消息。
   *
   * 消息流滚到位后自己清掉（`clearJump`）：它是一次性的指令，不是持久状态。
   */
  readonly jump = signal<{ sessionId: string; messageId: string } | null>(null)

  private readonly engine: HostEngine
  private listener: number
  /** 当前会话 id 的镜像：事件回调里读 signal 会建立订阅，这里只需要值 */
  private currentId: string | null = null
  /** 检索的序号：边打边查时，旧的回包不许盖掉新的 */
  private searchSeq = 0
  /** 已经请求过的附件（拉失败也不重试：一张死图不该每帧再打一次 IPC） */
  private readonly attachmentRequested = new Set<string>()
  /** 下一页游标（引擎回的 `nextCursor` 原样存成 JSON；`null` = 没有下一页） */
  private searchCursor: string | null = null
  /** 这批结果的条件：续页必须沿用同一份（换词 / 范围 / 角色后游标就指到别处） */
  private searchConditions: {
    query: string
    sessionId: string | null
    role: HostSearchRole
  } | null = null

  constructor(options: HostStoreOptions = {}) {
    this.engine = options.engine ?? new HostEngine(options.dataDir ?? process.dataDir ?? '')
    this.listener = this.engine.onEvent((line) => this.apply(line))
  }

  /** 打开数据根并拉一次会话列表。重复调用无副作用。 */
  async open(): Promise<void> {
    if (this.status() === 'opening') return
    this.status.set('opening')
    this.error.set(null)
    const opened = parse(await this.engine.open())
    if (!opened.ok) {
      this.status.set('error')
      this.error.set(opened.error ?? '打开本机引擎失败')
      return
    }
    this.info.set({
      dbPath: String(opened.dbPath ?? ''),
      demo: opened.demo === true,
      workspace: String(opened.workspace ?? ''),
      providerName: String(opened.providerName ?? ''),
      model: String(opened.model ?? ''),
    })
    this.status.set('ready')
    await this.refreshSessions()
  }

  /**
   * 检索消息（`sessionId` = `null` 时跨会话，`role` = `all` 时不指定角色）。
   *
   * 空关键词不查库（清空结果就好）；回包按序号丢弃过期的 —— 面板是边打边查的用法，
   * 慢的那次不能盖掉快的那次（否则看到的是上一个关键词的结果）。
   */
  async searchMessages(
    query: string,
    sessionId: string | null,
    role: HostSearchRole = 'all',
  ): Promise<void> {
    const body = query.trim()
    const seq = ++this.searchSeq
    // 换条件即重置游标：续页拿的是「上一页最后一条」的位置，条件一变就指到别处
    this.searchCursor = null
    this.searchConditions = null
    if (!body) {
      this.clearSearch()
      return
    }
    this.searching.set(true)
    const reply = parse(
      await this.engine.searchMessages(body, sessionId ?? undefined, roleArg(role)),
    )
    if (seq !== this.searchSeq) return
    this.searching.set(false)
    if (!reply.ok) {
      this.clearSearch()
      this.error.set(reply.error ?? copy.hostSearchFailed)
      return
    }
    this.searchConditions = { query: body, sessionId, role }
    this.searchQuery.set(body)
    this.searchHits.set((reply.items ?? []) as HostSearchHit[])
    this.searchMore.set(reply.hasMore === true)
    this.searchCursor = cursorArg(reply.nextCursor)
  }

  /**
   * 取下一页并**追加**（P1-4）。
   *
   * 条件用这批结果的快照，不是面板此刻的输入：翻页途中用户可能正在改词（还没按回车），
   * 拿新词去翻旧游标取回的就是「另一个查询的第二页」。
   */
  async loadMoreSearch(): Promise<void> {
    const conditions = this.searchConditions
    const cursor = this.searchCursor
    // 没搜过 / 没有下一页 / 上一页还在路上：空操作（连点按钮不该追加两遍）
    if (!conditions || !cursor || this.searching()) return
    const seq = this.searchSeq
    this.searching.set(true)
    const reply = parse(
      await this.engine.searchMessages(
        conditions.query,
        conditions.sessionId ?? undefined,
        roleArg(conditions.role),
        cursor,
      ),
    )
    // 期间换过词 / 范围 / 角色：这一页属于上一批，丢掉
    if (seq !== this.searchSeq) return
    this.searching.set(false)
    if (!reply.ok) {
      // 只停掉翻页，不抹掉已经看到的那些（续页失败不等于这次检索失败）
      this.searchCursor = null
      this.searchMore.set(false)
      this.error.set(reply.error ?? copy.hostSearchFailed)
      return
    }
    this.searchHits.set([...this.searchHits(), ...((reply.items ?? []) as HostSearchHit[])])
    this.searchMore.set(reply.hasMore === true)
    this.searchCursor = cursorArg(reply.nextCursor)
  }

  /** 清空结果与翻页状态（空词 / 失败时，不留上一批让人误以为是这次的）。 */
  private clearSearch(): void {
    this.searchHits.set([])
    this.searchMore.set(false)
    this.searching.set(false)
    this.searchQuery.set('')
    this.searchCursor = null
    this.searchConditions = null
  }

  /**
   * 从一条命中跳到它所在的会话。
   *
   * 先拉会话再设跳转目标：消息没上屏就滚，只能滚到一份空列表。
   * 目标一直留到下一次开会话（那时 `openSession` 会清），因为消息流还要用它在那一行上做高亮。
   */
  async jumpToHit(hit: HostSearchHit): Promise<void> {
    if (this.current()?.id !== hit.sessionId) await this.openSession(hit.sessionId)
    // 会话可能已被删：没打开就别设目标（否则消息流会去找一个不存在的 id）
    if (this.current()?.id !== hit.sessionId) return
    this.jump.set({ sessionId: hit.sessionId, messageId: hit.id })
  }
  /** 某个会话的输入草稿（没有就是空串）。 */
  draftFor(key: string): string {
    return this.drafts()[key]?.text ?? ''
  }

  /** 这格草稿上次留下的光标（没有草稿就是 0；用之前按正文长度夹一次）。 */
  draftCursorFor(key: string): number {
    return this.drafts()[key]?.cursor ?? 0
  }

  /** 记一格草稿的文字；空串即删掉这一格（连同光标，不留一堆空键）。 */
  setDraft(key: string, text: string): void {
    const current = this.drafts()
    const previous = current[key]
    if (!text) {
      if (!previous) return
      const next = { ...current }
      delete next[key]
      this.drafts.set(next)
      return
    }
    // 文字变短（发送失败还原 / 外部改了内容）时把光标拉回正文内
    const cursor = Math.min(previous?.cursor ?? text.length, text.length)
    if (previous && previous.text === text && previous.cursor === cursor) return
    this.drafts.set({ ...current, [key]: { text, cursor } })
  }

  /**
   * 记光标（用户挪了 / 刚切回来）。
   *
   * 没有这格草稿就不动：空串只有 0 一个位置，先有字才有「位置」这回事。
   */
  setDraftCursor(key: string, cursor: number): void {
    const current = this.drafts()
    const entry = current[key]
    if (!entry) return
    const clamped = Math.max(0, Math.min(cursor, entry.text.length))
    if (entry.cursor === clamped) return
    this.drafts.set({ ...current, [key]: { text: entry.text, cursor: clamped } })
  }

  async refreshSessions(): Promise<void> {
    if (this.status() !== 'ready') return
    const listed = parse(await this.engine.sessions())
    if (!listed.ok) {
      this.error.set(listed.error ?? '读取会话列表失败')
      return
    }
    this.sessions.set((listed.sessions ?? []) as HostSession[])
  }

  /** 打开（`null` = 新建）一个会话，连同消息一起取回。 */
  async openSession(sessionId: string | null): Promise<void> {
    const opened = parse(await this.engine.openSession(sessionId))
    if (!opened.ok) {
      this.error.set(opened.error ?? '打开会话失败')
      return
    }
    const session = opened.session as HostSession | undefined
    if (!session) {
      this.error.set('打开会话失败：返回里没有会话')
      return
    }
    const previousId = this.currentId
    this.currentId = session.id
    this.current.set(session)
    this.messages.set((opened.messages ?? []) as EngineMessage[])
    // 历史里的图片：一打开就拉（气泡里的 `<Image>` 只认现成的 data URL）
    for (const message of this.messages()) {
      for (const ref of imageRefsOf(message.content)) void this.ensureAttachmentUrl(ref)
    }
    // 真的换了会话（不是「欢迎页 → 新会话」那一跳）才清待发图片：
    // 发送流程里 previous 是 null，清了就会把刚选的图弄丢
    if (previousId !== null && previousId !== session.id) this.pendingImages.set([])
    this.working.set(opened.working === true)
    // 普通打开会话不带着上一次的跳转（`jumpToHit` 会在这之后自己再设上）
    this.jump.set(null)
    // 压缩的占用与结果都属于上一个会话：留着会让人以为这个会话也被压过
    this.context.set(null)
    this.compressReport.set(null)
    await this.refreshSessions()
  }

  /**
   * 发一条消息；回「引擎收下了吗」—— 输入区据此决定失败时要不要把草稿放回去。
   *
   * 没有当前会话时先建一个：桌面端就是「在欢迎页直接输入 = 开新对话」，
   * 多一步「先点新会话」在桌面上是多余动作。
   *
   * 乐观把用户气泡放上屏（引擎随后 upsert 它自己那条同文本消息）；失败只撤这一条。
   */
  async send(text: string, attachments: readonly string[] = []): Promise<boolean> {
    const body = text.trim()
    // 只有图片也算一条消息（引擎会补一句「分析这张图片」，标题也从它来）
    if (!body && attachments.length === 0) return false
    if (!this.current()) {
      await this.openSession(null)
      if (!this.current()) return false
    }
    const session = this.current()!
    // 乐观气泡的 content 与引擎落库的形状一致（有图就是块数组），否则发送瞬间图片会先消失一下
    const content =
      attachments.length > 0
        ? [
            { type: 'text', text: body || copy.hostImageOnly(attachments.length) },
            ...attachments.map((url) => ({
              type: 'image_url',
              image_url: { url, detail: 'auto' },
            })),
          ]
        : body
    const optimistic: EngineMessage = {
      id: `local-${Date.now()}`,
      role: 'user',
      content,
      timestamp: Date.now(),
    }
    this.messages.set([...this.messages(), optimistic])
    this.working.set(true)
    this.error.set(null)
    const sent = parse(
      await this.engine.send(session.id, body, attachments.length > 0 ? [...attachments] : undefined),
    )
    if (!sent.ok) {
      this.messages.set(this.messages().filter((m) => m.id !== optimistic.id))
      this.working.set(false)
      this.error.set(sent.error ?? '发送失败')
      return false
    }
    this.pendingImages.set([])
    return true
  }

  /**
   * 选图后调：落成附件并加入待发列表（失败只报错，不进列表）。
   *
   * 入参是**字节 + 类型 + 文件名**（不是 `File`）：store 不依赖任何 DOM 类，无头环境直接构造。
   */
  async attachImage(image: { name: string; type: string; bytes: Uint8Array }): Promise<void> {
    const reply = parse(await this.engine.attachImage(image.type || 'image/png', image.bytes))
    const url = reply.ok && typeof reply.url === 'string' ? reply.url : ''
    if (!url) {
      this.error.set(reply.error ?? copy.hostImageFailed)
      return
    }
    this.pendingImages.set([...this.pendingImages(), { url, name: image.name }])
  }

  /** 从待发列表移除一张（输入区那颗小叉）。 */
  removePendingImage(url: string): void {
    this.pendingImages.set(this.pendingImages().filter((item) => item.url !== url))
  }

  /** 附件引用的 `data:` URL：`null` = 还在拉 / 拉失败（气泡里显示占位）。 */
  attachmentUrl(ref: string): string | null {
    return this.attachmentUrls()[ref] ?? null
  }

  /**
   * 确保一张图已经拉成 `data:` URL。重复调用只发一次请求；失败记成空串（不再重试）。
   *
   * `data:` 开头的原样缓存：那不是附件，不需要读盘。
   */
  async ensureAttachmentUrl(ref: string): Promise<void> {
    if (this.attachmentRequested.has(ref)) return
    if (ref.startsWith('data:')) {
      this.attachmentRequested.add(ref)
      this.attachmentUrls.set({ ...this.attachmentUrls(), [ref]: ref })
      return
    }
    if (!ref.startsWith('attachment://')) return
    this.attachmentRequested.add(ref)
    const reply = parse(await this.engine.readAttachment(ref))
    const url = reply.ok && typeof reply.dataUrl === 'string' ? reply.dataUrl : ''
    this.attachmentUrls.set({ ...this.attachmentUrls(), [ref]: url })
  }

  cancel(): void {
    const session = this.current()
    if (!session) return
    parse(this.engine.cancel(session.id))
    this.working.set(false)
  }

  /**
   * 拉当前会话的上下文占用（压缩面板打开时调）。
   *
   * 没有会话 / 读失败都留 `null`：面板显示「读不到」并**照常允许**压缩 ——
   * 闸在引擎侧，本端读不到占用不该把功能一起关掉。
   */
  async loadContext(): Promise<void> {
    const session = this.current()
    if (!session) {
      this.context.set(null)
      return
    }
    const reply = parse(await this.engine.context(session.id))
    // 期间切了会话：这份占用属于上一个会话
    if (this.current()?.id !== session.id) return
    if (!reply.ok) {
      this.context.set(null)
      return
    }
    this.context.set({
      sessionId: session.id,
      tokens: typeof reply.tokens === 'number' ? reply.tokens : null,
      tokensText: typeof reply.tokensText === 'string' ? reply.tokensText : null,
      windowTokens: typeof reply.windowTokens === 'number' ? reply.windowTokens : 0,
      windowText: String(reply.windowText ?? ''),
      percent: typeof reply.percent === 'number' ? reply.percent : null,
      canCompress: reply.canCompress === true,
      reason: typeof reply.reason === 'string' ? reply.reason : null,
      mode: reply.mode === 'raw' ? 'raw' : 'ai',
    })
  }

  /**
   * 压一次上下文（`mode` 由面板选定）。
   *
   * `skipped`（上下文充裕 / 还没有用量数据）与 `cancelled` **不是失败**：只给一条 notice。
   * 把它们当错误弹出来，用户会以为功能坏了 / 明明按了取消却又报错。
   */
  async compress(mode: HostCompressMode): Promise<void> {
    const session = this.current()
    if (!session || this.compressing()) return
    this.compressing.set(true)
    this.error.set(null)
    this.compressReport.set(null)
    const reply = parse(await this.engine.compress(session.id, mode))
    this.compressing.set(false)
    if (!reply.ok) {
      this.error.set(reply.error ?? copy.hostCompressFailed)
      return
    }
    const outcome = String(reply.outcome ?? '')
    if (outcome === 'skipped' || outcome === 'cancelled') {
      this.notice.set(String(reply.reason ?? copy.hostCompressFailed))
      return
    }
    if (outcome !== 'done') {
      this.error.set(copy.hostCompressFailed)
      return
    }
    // 期间切了会话：摘要属于上一个会话，不能追加到这一份列表上
    if (this.current()?.id !== session.id) return
    const message = reply.message as EngineMessage | undefined
    if (message && typeof message.id === 'string') {
      this.messages.set([...this.messages(), message])
    }
    this.compressReport.set(
      copy.hostCompressDone({
        mode: reply.mode === 'raw' ? copy.hostCompressModeRaw : copy.hostCompressModeAi,
        before: String(reply.beforeText ?? '-'),
        beforePercent: typeof reply.beforePercent === 'number' ? reply.beforePercent : null,
        after: String(reply.afterText ?? '-'),
        afterPercent: typeof reply.afterPercent === 'number' ? reply.afterPercent : 0,
        omittedChars: typeof reply.omittedChars === 'number' ? reply.omittedChars : 0,
        elapsedMs: typeof reply.elapsedMs === 'number' ? reply.elapsedMs : 0,
        usage: typeof reply.usageText === 'string' ? reply.usageText : null,
        estimated: reply.estimated === true,
      }),
    )
    // 压完占用变了：刷一次，重新打开面板时不需要再想「这是旧的还是新的」
    void this.loadContext()
  }

  /**
   * 停止正在跑的压缩：只置位。
   *
   * 结果仍由 `compress()` 的那次回包统一收尾（这里再报一句「已取消」会与回包打架）。
   */
  cancelCompress(): void {
    const session = this.current()
    if (!session) return
    parse(this.engine.cancelCompress(session.id))
  }

  /** 回执一次审批卡。`payload` 是引擎侧认识的形状（如 `{"value":"允许"}`）。 */
  async answer(requestId: string, payload: unknown): Promise<void> {
    const answered = parse(await this.engine.answer(requestId, JSON.stringify(payload)))
    if (!answered.ok) {
      this.error.set(answered.error ?? '回执失败')
      return
    }
    this.interactions.set(this.interactions().filter((item) => item.requestId !== requestId))
  }

  clearError(): void {
    this.error.set(null)
  }

  clearNotice(): void {
    this.notice.set(null)
  }

  /**
   * 取走「刚结束的一轮」（读完即清）。
   *
   * 读走即清的语义：页面的通知 effect 每次重挂都会重跑一次，不清就会把上一轮再弹一遍。
   */
  takeRunEnded(): RunNotice | null {
    const value = this.runEnded()
    if (value) this.runEnded.set(null)
    return value
  }

  /**
   * 拉可选的 Provider / 模型（面板打开时、以及每次切换后）。
   *
   * `selected` 用引擎回的那一对，而不是设置里的 `defaultSelectModel`：选中的 Provider
   * 被停用时两者会不同，界面标错一个就会让人以为自己在用另一个模型。
   */
  async loadCatalog(): Promise<void> {
    if (this.status() !== 'ready') return
    const reply = parse(await this.engine.models())
    if (!reply.ok) {
      this.error.set(reply.error ?? copy.hostModelsFailed)
      return
    }
    this.catalog.set((reply.providers ?? []) as HostProviderInfo[])
    const current = reply.current as { providerId?: string; modelId?: string } | null
    this.selected.set(
      current?.providerId
        ? { providerId: current.providerId, modelId: String(current.modelId ?? '') }
        : null,
    )
  }

  /** 换默认模型：写库 → Rust 侧重建引擎 → 这里刷新标题行与清单。 */
  async useModel(providerId: string, modelId: string): Promise<void> {
    const reply = parse(await this.engine.useModel(providerId, modelId))
    if (!reply.ok) {
      this.error.set(reply.error ?? copy.hostUseModelFailed)
      return
    }
    this.error.set(null)
    this.applySummary(reply)
    const info = this.info()!
    this.selected.set({ providerId, modelId: info.model })
    const name =
      this.catalog().find((provider) => provider.id === providerId)?.name ?? info.providerName
    this.notice.set(copy.hostModelSwitched(name, info.model))
    await this.loadCatalog()
    await this.refreshSessions()
  }

  /**
   * 给**当前会话**换模型（桌面端的模型是会话级的：不影响别的会话与新会话）。
   *
   * 没有当前会话时退化成换端级默认：欢迎态选模型 = 选新会话用哪一对。
   */
  async setSessionModel(providerId: string, modelId: string): Promise<void> {
    const session = this.current()
    if (!session) {
      await this.useModel(providerId, modelId)
      return
    }
    const reply = parse(await this.engine.setSessionModel(session.id, providerId, modelId))
    if (!reply.ok) {
      this.error.set(reply.error ?? copy.hostSessionModelFailed)
      return
    }
    this.error.set(null)
    this.applySummary(reply)
    this.applySession(reply)
    const name =
      this.catalog().find((provider) => provider.id === providerId)?.name ??
      this.current()?.providerName ??
      providerId
    this.notice.set(copy.hostSessionSwitched(name, this.current()?.model ?? modelId))
    await this.refreshSessions()
  }

  /** 给当前会话设推理强度（`''` = 跟随 Provider 默认）。 */
  async setSessionEffort(effort: string): Promise<void> {
    const session = this.current()
    if (!session) return
    const reply = parse(await this.engine.setSessionEffort(session.id, effort))
    if (!reply.ok) {
      this.error.set(reply.error ?? copy.hostUseModelFailed)
      return
    }
    this.error.set(null)
    this.applySession(reply)
    this.notice.set(copy.hostEffortSwitched(effort))
    await this.refreshSessions()
  }

  /**
   * 置顶 / 归档（只传要改的那一项；不动 `updatedAt`：两者都不是对话活动）。
   *
   * 归档的正好是当前会话 → 回欢迎态：侧栏里看不到它了，主区如果还接着聊，用户会以为会话丢了。
   */
  async setSessionFlags(
    sessionId: string,
    patch: { pinned?: boolean; archived?: boolean },
  ): Promise<boolean> {
    const reply = parse(
      await this.engine.updateSessionFlags(
        sessionId,
        patch.pinned === undefined ? null : patch.pinned,
        patch.archived === undefined ? null : patch.archived,
      ),
    )
    if (!reply.ok) {
      this.error.set(reply.error ?? copy.hostSessionFlagsFailed)
      return false
    }
    this.error.set(null)
    if (this.currentId === sessionId) this.applySession(reply)
    await this.refreshSessions()
    if (patch.archived === true && this.currentId === sessionId) {
      this.currentId = null
      this.current.set(null)
      this.messages.set([])
      this.working.set(false)
      this.interactions.set([])
    }
    return true
  }

  /**
   * 改会话标题（只改标题，不动 `updated_at`：重命名不是对话活动，改它会让侧栏跳位）。
   */
  async renameSession(sessionId: string, title: string): Promise<boolean> {
    const reply = parse(await this.engine.renameSession(sessionId, title))
    if (!reply.ok) {
      this.error.set(reply.error ?? copy.hostRenameFailed)
      return false
    }
    this.error.set(null)
    if (this.currentId === sessionId) this.applySession(reply)
    await this.refreshSessions()
    return true
  }

  /**
   * 换当前会话的工作目录（**只在会话开始之前**：引擎侧按消息条数判，拒绝时回原句）。
   *
   * 界面不自己判「能不能改」：判据与校验（绝对路径 / 目录存在 / 展开 `~`）都在 Rust
   * （`set_workspace`），两边各写一份只会在某些写法下给出两个答案。
   */
  async setWorkspace(workspace: string): Promise<boolean> {
    const session = this.current()
    if (!session) return false
    const reply = parse(await this.engine.setWorkspace(session.id, workspace))
    if (!reply.ok) {
      this.error.set(reply.error ?? copy.hostWorkspaceFailed)
      return false
    }
    this.error.set(null)
    if (this.currentId === session.id) this.applySession(reply)
    this.notice.set(copy.hostWorkspaceSaved(this.current()?.workspace ?? workspace))
    await this.refreshSessions()
    return true
  }

  /**
   * 删一个会话；删的正好是当前会话就回到欢迎态。
   *
   * 不调 `openSession(null)`：那是「新建一个会话」，删完之后用户要的是空页，不是又多一条。
   */
  async deleteSession(sessionId: string): Promise<boolean> {
    const reply = parse(await this.engine.deleteSession(sessionId))
    if (!reply.ok) {
      this.error.set(reply.error ?? copy.hostDeleteFailed)
      return false
    }
    this.error.set(null)
    await this.refreshSessions()
    if (this.currentId === sessionId) {
      this.currentId = null
      this.current.set(null)
      this.messages.set([])
      this.working.set(false)
      this.interactions.set([])
    }
    // 被删的会话不该在内存里留一份草稿（列表里已经看不到它，再也不会被填回去）
    this.setDraft(sessionId, '')
    return true
  }

  /**
   * 拉编辑用的 Provider 清单（密钥只回掩码）。   *
   * 同时刷 `info` / `selected`：删掉 / 停用一家之后「当前生效的连接」会变，侧栏那行模型名
   * 要跟着变，否则界面上会继续显示一个已经不在清单里的模型。
   */
  async loadProviders(): Promise<void> {
    if (this.status() !== 'ready') return
    const reply = parse(await this.engine.providers())
    if (!reply.ok) {
      this.error.set(reply.error ?? copy.hostProvidersFailed)
      return
    }
    this.applyProviders(reply)
  }

  /** 供应商目录（模板 / 协议），只拉一次；拉不到不挡保存（用户可以手填 Base URL）。 */
  async loadProviderCatalog(): Promise<void> {
    if (this.status() !== 'ready' || this.providerCatalog()) return
    const reply = parse(this.engine.providerCatalog())
    if (!reply.ok) {
      this.error.set(reply.error ?? copy.hostProviderCatalogFailed)
      return
    }
    this.providerCatalog.set({
      types: (reply.types ?? []) as HostProviderCatalog['types'],
      templates: (reply.templates ?? []) as HostProviderTemplate[],
    })
  }

  /**
   * 保存一家 Provider（`id` 空 = 新增）；回「引擎收下了吗」。
   *
   * `apiKey: null` = 保持原密钥（编辑时输入框留空）：界面上从来没有密钥原文可回传。
   */
  async saveProvider(draft: HostProviderDraft): Promise<boolean> {
    const reply = parse(
      await this.engine.saveProvider(
        JSON.stringify({
          id: draft.id,
          name: draft.name,
          templateName: draft.templateName,
          type: draft.type,
          baseUrl: draft.baseUrl,
          apiKey: draft.apiKey,
          models: draft.models,
          enabled: draft.enabled,
        }),
      ),
    )
    if (!reply.ok) {
      this.error.set(reply.error ?? copy.hostProviderSaveFailed)
      return false
    }
    this.error.set(null)
    this.applySummary(reply)
    this.applyProviders(reply)
    this.notice.set(copy.hostProviderSaved(draft.name || draft.type))
    // 模型面板与侧栏那行都读 `catalog` / `info`：保存后一并刷，否则要重开面板才看到新家
    await this.loadCatalog()
    await this.refreshSessions()
    return true
  }

  /** 删除一家 Provider（默认模型指向它时引擎会一并清掉）。 */
  async deleteProvider(id: string): Promise<boolean> {
    const name = this.providers().find((provider) => provider.id === id)?.name ?? id
    const reply = parse(await this.engine.deleteProvider(id))
    if (!reply.ok) {
      this.error.set(reply.error ?? copy.hostProviderDeleteFailed)
      return false
    }
    this.error.set(null)
    this.applySummary(reply)
    this.applyProviders(reply)
    this.notice.set(copy.hostProviderDeleted(name))
    await this.loadCatalog()
    await this.refreshSessions()
    return true
  }

  /** 拉一家的模型列表（真出网）；失败回 `null` 并把原因放 `error`。 */
  async fetchModels(input: HostProviderProbe): Promise<string[] | null> {
    const reply = parse(await this.engine.fetchModels(JSON.stringify(input)))
    if (!reply.ok) {
      this.error.set(reply.error ?? copy.hostFetchModelsFailed)
      return null
    }
    this.error.set(null)
    const models = (reply.models ?? []) as string[]
    // 拉到 0 个也是一条事实（有人把 Base URL 填到别的服务上，接口会回一个空表）
    this.notice.set(copy.hostFetchModelsDone(models.length))
    return models
  }

  /** 验一次连接（一次极小的真实请求，会计费）；成功回模型的回答文本，失败回 `null`。 */
  async verifyProvider(input: HostProviderProbe): Promise<string | null> {
    const reply = parse(await this.engine.verifyProvider(JSON.stringify(input)))
    if (!reply.ok) {
      this.error.set(reply.error ?? copy.hostVerifyFailed)
      return null
    }
    this.error.set(null)
    const text = String(reply.text ?? '')
    this.notice.set(copy.hostVerifyDone(text))
    return text
  }

  /**
   * 从桌面端数据根导入配置（`sourceDir` 省略 = 本平台上桌面端的数据根）。
   *
   * 只在**本机库为空时**能成（Rust 侧 `import_if_empty`）：重复导入会明确报错而不是覆盖。
   * 成功后引擎已经重建，这里只把新的一份 info 换上（不必重开页面）。
   */
  async importSettings(sourceDir?: string | null): Promise<void> {
    const reply = parse(await this.engine.importSettings(sourceDir ?? null))
    if (!reply.ok) {
      this.error.set(reply.error ?? copy.hostImportFailed)
      return
    }
    this.error.set(null)
    const info = this.applySummary(reply)
    const count = Array.isArray(reply.imported) ? reply.imported.length : 0
    this.notice.set(
      info.demo ? copy.hostImportStillDemo : copy.hostImportDone(count, info.providerName, info.model),
    )
    await this.refreshSessions()
  }

  dispose(): void {
    this.engine.removeListener(this.listener)
  }

  // ==================== 内部：回包 → 状态 ====================

  /** 各写操作的回包都带同一份 `summary`：`info` 只从这里落，避免四处各拼一遍字段。 */
  private applySummary(reply: HostReply): HostInfo {
    const info: HostInfo = {
      dbPath: String(reply.dbPath ?? ''),
      demo: reply.demo === true,
      workspace: String(reply.workspace ?? ''),
      providerName: String(reply.providerName ?? ''),
      model: String(reply.model ?? 'demo'),
    }
    this.info.set(info)
    // 写操作的回包带 `current`（`summary_full`）才动 `selected`：导入那种空 Provider 的回包没有它
    if ('current' in reply) this.applySelected(reply)
    return info
  }

  private applySelected(reply: HostReply): void {
    const current = reply.current as { providerId?: string; modelId?: string } | null | undefined
    this.selected.set(
      current && current.providerId
        ? { providerId: current.providerId, modelId: String(current.modelId ?? '') }
        : null,
    )
  }

  private applyProviders(reply: HostReply): void {
    this.providers.set((reply.providers ?? []) as HostProviderDetail[])
    if ('current' in reply) this.applySelected(reply)
  }

  /**
   * 会话写操作的回包带最新的 `session`：模型行 / 强度行都从这里换。
   *
   * 不用 `openSession` 重拉：那会把整个消息列表也拉一遗（选个模型不该重画一遍对话）。
   */
  private applySession(reply: HostReply): void {
    const session = reply.session as HostSession | undefined
    if (!session || !session.id) return
    this.currentId = session.id
    this.current.set(session)
    if (typeof session.working === 'boolean') this.working.set(session.working)
  }

  // ==================== 事件 ====================

  private apply(line: string): void {
    const envelope = parse(line)
    if (envelope.kind === 'raw') {
      this.applyRaw(envelope)
      return
    }
    if (envelope.kind === 'run-end') {
      void this.finishRun(envelope)
      return
    }
    if (envelope.kind !== 'event') return
    this.applyEvent(envelope)
  }

  private applyRaw(envelope: Envelope): void {
    if (envelope.name !== 'agent:user-interaction-request') return
    const payload = envelope.payload as
      | { requestId?: string; sessionId?: string; type?: string; data?: unknown }
      | undefined
    if (!payload?.requestId) return
    const item: HostInteraction = {
      requestId: payload.requestId,
      sessionId: String(payload.sessionId ?? ''),
      type: String(payload.type ?? ''),
      data: payload.data,
    }
    // 别的会话的审批不在这里展示：本页只处理当前会话（切过去时引擎会重发/仍挂着）
    if (item.sessionId && item.sessionId !== this.currentId) return
    this.interactions.set([...this.interactions(), item])
  }

  private applyEvent(envelope: Envelope): void {
    const sessionId = String(envelope.sessionId ?? '')
    if (sessionId && sessionId !== this.currentId) return
    const event = envelope.event
    if (!event || !event.type) return
    if (event.type === 'error' && event.error) {
      this.error.set(event.error)
      return
    }
    const data = (event.data ?? {}) as Record<string, unknown>
    if (event.type === 'assistant_message_created' || event.type === 'tool_result_created') {
      const message = (data.message ?? data) as EngineMessage | undefined
      if (message && typeof message.id === 'string') this.upsert(message)
      return
    }
    if (event.type === 'assistant_message_updated') {
      const messageId = typeof data.messageId === 'string' ? data.messageId : ''
      const patch = (data.patch ?? {}) as Record<string, unknown>
      if (messageId) this.patch(messageId, patch)
    }
  }

  private upsert(message: EngineMessage): void {
    const list = this.messages()
    const index = list.findIndex((item) => item.id === message.id)
    if (index < 0) {
      this.messages.set([...list, message])
      return
    }
    const next = list.slice()
    next[index] = message
    this.messages.set(next)
  }

  private patch(messageId: string, patch: Record<string, unknown>): void {
    const list = this.messages()
    const index = list.findIndex((item) => item.id === messageId)
    if (index < 0) {
      // 创建事件还没到（或这条不在本会话窗口）→ 不凭空造一条缺 role 的消息
      return
    }
    const current = list[index]
    const next = list.slice()
    next[index] = {
      ...current,
      ...(typeof patch.content === 'string' || Array.isArray(patch.content)
        ? { content: patch.content }
        : {}),
      ...(typeof patch.streaming === 'boolean' ? { streaming: patch.streaming } : {}),
      ...(Array.isArray(patch.toolCalls) ? { toolCalls: patch.toolCalls as EngineMessage['toolCalls'] } : {}),
      ...(typeof patch.reasoningContent === 'string'
        ? { reasoningContent: patch.reasoningContent }
        : {}),
    }
    this.messages.set(next)
  }

  private async finishRun(envelope: Envelope): Promise<void> {
    if (envelope.error) this.error.set(envelope.error)
    const sessionId = String(envelope.sessionId ?? '')
    // 通知要看的两样必须在重拉之前取：`openSession` 会换掉消息表，切走了更是拿不到这一轮的正文
    const preview = this.lastAssistantPreview(sessionId)
    const failed = Boolean(envelope.error)
    await this.refreshSessions()
    // 结束的那条会话**不管是不是当前会话都要记**：用户切走后跑完，正是最需要提醒的场合
    if (sessionId) {
      this.runEnded.set({
        sessionId,
        title: this.sessions().find((item) => item.id === sessionId)?.title ?? '',
        preview,
        failed,
      })
    }
    if (!sessionId || sessionId !== this.currentId) return
    this.working.set(false)
    // 以库为权威重拉：流式期间的 patch 是「尽量及时」，定稿顺序才是真的
    await this.openSession(sessionId)
  }

  /**
   * 最后一条有正文的 AI 消息（通知正文的来源）。
   *
   * 只对当前会话有效：切到别的会话后 `messages()` 已经是那一个会话的了，此时返回空串，
   * 由文案兜底成「AI 回复完成」—— 拿别的会话的正文当预览比不报更糟。
   */
  private lastAssistantPreview(sessionId: string): string {
    if (!sessionId || sessionId !== this.currentId) return ''
    const list = this.messages()
    for (let i = list.length - 1; i >= 0; i--) {
      const message = list[i]
      if (message.role !== 'assistant') continue
      const text = previewText(textOf(message.content))
      if (text) return text
    }
    return ''
  }
}

function parse(text: string): HostReply {
  try {
    const value = JSON.parse(text) as unknown
    return (value && typeof value === 'object' ? value : {}) as HostReply
  } catch {
    return {}
  }
}

/** `all` 交给引擎是「不指定」（core 只给 user / assistant），其余原样传。 */
function roleArg(role: HostSearchRole): string | undefined {
  return role === 'all' ? undefined : role
}

/**
 * 引擎回的 `nextCursor` 是 `{ timestamp, rowid }` 对象，本端只原样转交，所以存 JSON 字符串。
 *
 * 形状不对就当「没有下一页」：拿半截游标去查，core 会从更旧的地方开始，静默回到第一页。
 */
function cursorArg(next: unknown): string | null {
  if (!next || typeof next !== 'object') return null
  const cursor = next as { timestamp?: unknown; rowid?: unknown }
  if (typeof cursor.timestamp !== 'number' || typeof cursor.rowid !== 'number') return null
  return JSON.stringify({ timestamp: cursor.timestamp, rowid: cursor.rowid })
}
