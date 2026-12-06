// 消息窗口 + 运行态（M4 / M5）：一个会话的只读窗口、流式态、事件分发、发送与停止。
//
// 三处「窗口整体替换」走**同一条路**（`loadWindow`）：`messages.reset`（压缩 / 删消息）、
// 换会话、重连后的 resync。不要试图做增删 diff —— 压缩会把整段历史换成一条摘要，
// diff 只会得到一份错位的历史。
//
// ⚠️ 顺序不能错：**先 subscribe，再拉窗口**。反过来的那个空洞里产生的消息会被电脑侧的订阅门
// 拦掉且**永不再补**，界面就停在一份过期快照上；反过来最多重复一条，而 `message.added` 按 id 幂等。
//
// ⚠️ 只留**当前会话**的窗口：电脑侧的订阅按集合推，别的会话的事件到达时直接忽略
// （否则串会话）。切换到第二个会话时**不退订第一个** —— 协议里也没有退订，
// 而退订会让「后台那个会话出错」从订阅集合里消失。

import { computed, signal } from 'nsh'
import {
  BridgeError,
  MESSAGES_DETAIL_CAPABILITY,
  type HostEvents,
  type MessageDTO,
  type RuntimeDTO,
} from '../shared/remote/index'
import type { RemoteEndpoint } from '../shared/endpoint'
import { copy } from '../domain/copy'
import { buildRows, type ChatRow } from '../domain/message-rows'
import { dedupeMessages, insertionIndexFor, mergeDetails } from '../domain/message-window'
import { applyStreamFrame, type StreamBuffer } from '../domain/stream-apply'

/** 拉一窗消息的超时。比协议默认 10 秒宽一点：真机上 60 条的投影偶尔过秒。 */
const MESSAGE_LOAD_TIMEOUT_MS = 15_000

/**
 * 停止指令发出后等电脑侧收敛的上限。
 *
 * 到点就恢复按钮：引擎要收敛交互、清理 pending，但「永远不恢复」的话按钮会一直转圈，
 * 用户只能退出去重连。它只是视觉兜底 —— 真正的结束仍由 `runtime.changed(working=false)` 说。
 */
const CANCEL_SETTLE_MS = 20_000

/** 一条「已经发出去、还没等到 `message.added`」的用户消息。 */
export interface PendingMessage {
  localId: string
  sessionId: string
  /** 与发出去的是同一份（已去首尾空白）。 */
  text: string
  at: number
  status: 'sending' | 'sent' | 'failed'
  /** 电脑端回来的 id —— 只用于「推送到了就收掉这一行」，**不用它插消息**。 */
  serverId?: string
  error?: string
}

/** `send` 的结果：调用方据此决定「清不清草稿」（只有 `sent` 才清）。 */
export type SendOutcome =
  | { kind: 'sent' }
  | { kind: 'offline' }
  | { kind: 'failed'; message: string }

export interface ChatStoreOptions {
  /**
   * 电脑端 hello 应答里有没有某个能力（两阶段加载的门）。
   *
   * 判据必须是**电脑端**声明的：旧电脑端会静默忽略 `detail`（当 full），不先确认就会
   * 「先拉一次 full（慢）再拉一次 full（更慢）」。
   */
  can?: (capability: string) => boolean
}

export class ChatStore {
  /** 当前窗口（按电脑侧给的顺序）。 */
  readonly messages = signal<readonly MessageDTO[]>([])
  /** 行模型：纯函数派生，只有窗口变了才重算（不必在滚动里重拼）。 */
  readonly rows = computed<ChatRow[]>(() => buildRows(this.messages()))
  /** 正在长的那一条（一次只可能有一条）。 */
  readonly streaming = signal<StreamBuffer | null>(null)
  /** 当前会话；`null` = 还没打开过任何会话。 */
  readonly sessionId = signal<string | null>(null)
  readonly loading = signal(false)
  readonly loadingOlder = signal(false)
  readonly loadingDetails = signal(false)
  readonly hasMore = signal(false)
  readonly error = signal<string | null>(null)
  /**
   * 当前会话的运行态（电脑侧权威，只经 `runtime.changed` 更新）。
   *
   * ⚠️ 没收到过事件时它与真实状态无关（初始值只是 `working:false` 的形状）——
   * 所以另设 `runtimeKnown`，界面据此决定要不要退到会话列表自带的 `working`。
   */
  readonly runtime = signal<RuntimeDTO>({ working: false })
  /** 是否**至少收到过一帧**运行态（没有时界面用列表的 `working` 打底）。 */
  readonly runtimeKnown = signal(false)
  /** 已发停止、等电脑侧收敛（按钮转圈 + 不许重复发 RPC）。 */
  readonly cancelling = signal(false)
  /** 本会话里还没落到窗口的发送（乐观行，见 `send`）。 */
  readonly pending = signal<readonly PendingMessage[]>([])
  /** 属于当前会话的乐观行（换会话后不会把上一个会话的“发送中”贴过来）。 */
  readonly pendingVisible = computed<readonly PendingMessage[]>(() => {
    const sessionId = this.sessionId()
    return sessionId === null ? [] : this.pending().filter((row) => row.sessionId === sessionId)
  })
  /** 发送 / 停止的提示（未连接、正在回复、会话已删）。 */
  readonly notice = signal<string | null>(null)

  private readonly can: (capability: string) => boolean
  private endpoint: RemoteEndpoint | null = null
  private offs: Array<() => void> = []
  /** 更早一页的游标（不透明，原样回传）。UI 不需要它，故不是 signal。 */
  private cursor: number | null = null
  /** 窗口属于哪个会话（`loaded` 的伴随判据：同会话重开才能跳过重拉）。 */
  private windowSession: string | null = null
  private loaded = false
  /** 补细节的并发闸：已有一轮在跑时记一笔，结束后再补一次。 */
  private detailsInFlight = false
  private detailsDirty = false
  /** 正在对齐的流式消息（避免缺口帧把 RPC 打成连发）。 */
  private readonly resyncingStreams = new Set<string>()
  private pendingSeq = 0
  private cancelTimer: ReturnType<typeof setTimeout> | null = null

  constructor(options: ChatStoreOptions = {}) {
    this.can = options.can ?? (() => false)
  }

  /** 新链路就绪：重订阅 + 重拉（基准全丢，见文件头）。 */
  attach(endpoint: RemoteEndpoint): void {
    this.detach()
    this.endpoint = endpoint
    this.subscribe()
    const sessionId = this.sessionId()
    if (!sessionId) return
    this.loaded = false
    this.streaming.set(null)
    void this.loadWindow(sessionId)
  }

  /** 摘订阅（掉线 / 换链路）。窗口保留，用户还能看已加载的部分。 */
  detach(): void {
    for (const off of this.offs) off()
    this.offs = []
    this.endpoint = null
    // 流式基准是链路级的：换链路后旧的一半正文没有意义
    this.streaming.set(null)
    // 停止要重发才有意义（新链路对面可能是新实例），不该带着上一份的"正在停止"
    this.clearCancelling()
    // 没有链路就没有运行态可谈：退到列表的 `working`，别拿一个过期结论骗人
    if (this.runtimeKnown()) this.runtimeKnown.set(false)
  }

  /** 回登录态：会话与窗口都属于上一台电脑。 */
  reset(): void {
    this.detach()
    if (this.messages().length > 0) this.messages.set([])
    if (this.sessionId() !== null) this.sessionId.set(null)
    if (this.hasMore()) this.hasMore.set(false)
    if (this.loading()) this.loading.set(false)
    if (this.loadingOlder()) this.loadingOlder.set(false)
    if (this.loadingDetails()) this.loadingDetails.set(false)
    if (this.error() !== null) this.error.set(null)
    if (this.pending().length > 0) this.pending.set([])
    if (this.notice() !== null) this.notice.set(null)
    this.clearCancelling()
    if (this.runtimeKnown()) this.runtimeKnown.set(false)
    if (this.runtime().working) this.runtime.set({ working: false })
    this.cursor = null
    this.windowSession = null
    this.loaded = false
  }

  /**
   * 打开一个会话（列表点击 / 自动进入）。
   *
   * 同一会话已加载就直接返回：窗口由事件维护，重进列表再回来不该白拉一次 60 条。
   */
  async open(sessionId: string): Promise<void> {
    const same = this.sessionId() === sessionId && this.loaded && this.windowSession === sessionId
    if (this.sessionId() !== sessionId) {
      // 换会话：先清窗口，避免新会话的首帧到达前还显示上一个会话的消息
      this.sessionId.set(sessionId)
      this.messages.set([])
      this.hasMore.set(false)
      this.error.set(null)
      this.streaming.set(null)
      // 运行态与乐观行都属于上一个会话（留着就会把「别人的正在执行」贴到这边）
      this.runtime.set({ working: false })
      this.runtimeKnown.set(false)
      this.notice.set(null)
      this.pending.set(this.pending().filter((row) => row.sessionId === sessionId))
      this.clearCancelling()
      this.cursor = null
      this.windowSession = null
      this.loaded = false
    }
    if (same) return
    await this.loadWindow(sessionId)
  }

  /** 整体重拉当前会话（`messages.reset` / 压缩 / 手动重试）。 */
  async refresh(): Promise<void> {
    const sessionId = this.sessionId()
    if (!sessionId) return
    this.loaded = false
    await this.loadWindow(sessionId)
  }

  /** 上滑回补更早一页（前置，不追加 —— 追加会让历史跑到最新消息后面）。 */
  async loadOlder(): Promise<void> {
    const endpoint = this.endpoint
    const sessionId = this.sessionId()
    if (!endpoint || !sessionId) return
    if (this.loadingOlder() || !this.hasMore()) return
    this.loadingOlder.set(true)
    const twoPhase = this.can(MESSAGES_DETAIL_CAPABILITY)
    try {
      const page = await endpoint.caller.call(
        'host.session.messages',
        {
          sessionId,
          ...(this.cursor != null ? { fromRowid: this.cursor } : {}),
          ...(twoPhase ? { detail: 'summary' as const } : {}),
        },
        MESSAGE_LOAD_TIMEOUT_MS,
      )
      // 期间切了会话 / 换了链路：这一页已经不属于当前窗口
      if (this.sessionId() !== sessionId || this.endpoint !== endpoint) return
      const known = new Set(this.messages().map((message) => message.id))
      const older = page.messages.filter((message) => !known.has(message.id))
      this.messages.set(dedupeMessages([...older, ...this.messages()]))
      this.hasMore.set(page.hasMore)
      this.cursor = page.cursor ?? null
      if (twoPhase && older.some((message) => message.deferred)) void this.loadDetails(sessionId)
    } catch (err) {
      if (this.sessionId() !== sessionId) return
      this.error.set(`${copy.loadOlderFailed}${detailOf(err)}`)
    } finally {
      if (this.sessionId() === sessionId) this.loadingOlder.set(false)
    }
  }

  /* ───────────────────────── 发送 / 停止（M5） ───────────────────────── */

  /**
   * 发一句。**调用方只在 `sent` 时清草稿**（离线 / 失败都要把原文留着）。
   *
   * 乐观行单独存（不进 `messages`）：窗口是电脑侧的投影，混进本地行会让按 id 去重、
   * 按 `createdAt` 插位、两阶段补细节三处都多一条“没有服务端身份”的数据。
   */
  async send(text: string): Promise<SendOutcome> {
    const endpoint = this.endpoint
    const sessionId = this.sessionId()
    const body = text.trim()
    if (!endpoint || !sessionId) {
      this.notice.set(copy.offlineCannotSend)
      return { kind: 'offline' }
    }
    // 同一段文字已有失败行 → 复用那一行（否则重发会在流尾留下两行一模一样的字）
    const existing = this.pending().find(
      (row) => row.sessionId === sessionId && row.status === 'failed' && row.text === body,
    )
    const row: PendingMessage = {
      localId: existing?.localId ?? `local-${++this.pendingSeq}-${Date.now()}`,
      sessionId,
      text: body,
      at: Date.now(),
      status: 'sending',
    }
    this.pending.set(
      existing
        ? this.pending().map((item) => (item.localId === existing.localId ? row : item))
        : [...this.pending(), row],
    )
    this.notice.set(null)
    try {
      const { messageId } = await endpoint.caller.call('host.session.send', {
        sessionId,
        text: body,
      })
      // 只改状态、不拿 id 造消息：真正的落库与顺序由电脑侧的推送说话
      this.updatePending(row.localId, (item) => ({ ...item, status: 'sent', serverId: messageId }))
      // 推送可能比应答先到（已在窗口里）—— 那就当场收口，别再显示一行“发送中”
      this.settleAgainst(this.messages())
      return { kind: 'sent' }
    } catch (err) {
      const message = this.noticeForSendError(err)
      this.updatePending(row.localId, (item) => ({
        ...item,
        status: 'failed',
        error: messageOf(err),
      }))
      this.notice.set(message)
      return { kind: 'failed', message }
    }
  }

  /** 重发一条失败行（复用同一行，不再造临时行）。 */
  async retry(localId: string): Promise<SendOutcome> {
    const row = this.pending().find((item) => item.localId === localId)
    if (!row) return { kind: 'failed', message: copy.sendFailedNotice }
    return this.send(row.text)
  }

  /**
   * 停止当前回复。
   *
   * 立刻置 `cancelling`（不等 RPC）：`cancel` 之后引擎要收敛交互、清理 pending，
   * 那一段有可见延迟；等应答再变的话用户会以为没点上、反复点。
   * 重复点击不再发 RPC（本函数开头就挡）。
   */
  async cancel(): Promise<void> {
    const endpoint = this.endpoint
    const sessionId = this.sessionId()
    if (!endpoint || !sessionId || this.cancelling()) return
    this.cancelling.set(true)
    this.armCancelTimer()
    try {
      await endpoint.caller.call('host.session.cancel', { sessionId })
    } catch (err) {
      this.clearCancelling()
      const offline = err instanceof BridgeError && err.code === 'E_TRANSPORT'
      this.notice.set(offline ? copy.stopOffline : `${copy.stopFailed}${detailOf(err)}`)
    }
  }

  /* ───────────────────────── 内部 ───────────────────────── */

  private subscribe(): void {
    const endpoint = this.endpoint
    if (!endpoint) return
    const events = endpoint.events
    this.offs = [
      events.subscribe('host.event.message.added', (payload) => this.onMessageArrived(payload)),
      events.subscribe('host.event.message.updated', (payload) => this.onMessageArrived(payload)),
      events.subscribe('host.event.message.stream', (payload) => this.onStreamFrame(payload)),
      events.subscribe('host.event.session.messages.reset', (payload) => {
        // 压缩 / 删消息：窗口整体作废并重拉（不做逐条对账）
        if (payload.sessionId !== this.sessionId()) return
        void this.refresh()
      }),
      events.subscribe('host.event.session.runtime.changed', (payload) => {
        if (payload.sessionId !== this.sessionId()) return
        this.applyRuntime(payload.runtime)
      }),
    ]
  }

  /**
   * 拉一窗（`detail:'summary'` 时随后在后台补细节）。
   *
   * 订阅与快照**并行**发出（少一个 RTT），但函数返回时订阅必须已落地 —— 电脑侧是在应答
   * 之前完成登记的，所以「返回即可发消息」有保证。
   */
  private async loadWindow(sessionId: string): Promise<void> {
    const endpoint = this.endpoint
    if (!endpoint) return
    this.loading.set(true)
    this.error.set(null)
    const twoPhase = this.can(MESSAGES_DETAIL_CAPABILITY)
    // 订阅失败不弹错：真有问题时下面的快照会报得更准（会话不存在 → E_NOT_FOUND）
    const subscribed = endpoint.caller
      .call('host.session.subscribe', { sessionId })
      .catch(() => undefined)
    try {
      const page = await endpoint.caller.call(
        'host.session.messages',
        { sessionId, ...(twoPhase ? { detail: 'summary' as const } : {}) },
        MESSAGE_LOAD_TIMEOUT_MS,
      )
      if (this.sessionId() !== sessionId || this.endpoint !== endpoint) return
      const messages = dedupeMessages(page.messages)
      this.messages.set(messages)
      this.hasMore.set(page.hasMore)
      this.cursor = page.cursor ?? null
      this.windowSession = sessionId
      this.loaded = true
      // 换窗口 = 流式基准重置（旧的一半正文可能来自另一份快照）
      this.streaming.set(null)
      // 快照里已经有这条用户消息（推送丢了 / 先拉后推）：乐观行当场收口
      this.settleAgainst(messages)
      // 第二阶段：只有确实延后了东西才发，否则白拉一次整窗
      if (twoPhase && messages.some((message) => message.deferred)) void this.loadDetails(sessionId)
    } catch (err) {
      if (this.sessionId() !== sessionId || this.endpoint !== endpoint) return
      this.error.set(`${copy.messagesFailed}${detailOf(err)}`)
    } finally {
      if (this.sessionId() === sessionId) this.loading.set(false)
      await subscribed
    }
  }

  /**
   * 两阶段加载的第二阶段：后台拉一次**完整窗口**，按 id 把重字段补回已渲染的摘要窗口。
   *
   * 整窗重拉而不是逐条：电脑侧不带游标时返回的就是已加载窗口的全部消息，一次拿全，
   * 且天然幂等（新到的消息由 `message.added` 推，这里只覆盖同 id）。
   *
   * ⚠️ **失败静默**：摘要已经能看，重字段缺失只是「展开工具卡看不到输出」——
   * 弹一条错误反而吓用户。下次打开会话 / 重连会再拉一次。
   */
  private async loadDetails(sessionId: string): Promise<void> {
    const endpoint = this.endpoint
    if (!endpoint) return
    if (this.detailsInFlight) {
      // 已有一轮在跑：记一笔，等它结束后再补（重拉整窗会把新增页一并补齐）
      this.detailsDirty = true
      return
    }
    this.detailsInFlight = true
    this.loadingDetails.set(true)
    try {
      const page = await endpoint.caller.call(
        'host.session.messages',
        { sessionId },
        MESSAGE_LOAD_TIMEOUT_MS,
      )
      if (this.sessionId() !== sessionId || this.endpoint !== endpoint) return
      const merged = mergeDetails(this.messages(), page.messages)
      if (merged.changed) this.messages.set(dedupeMessages(merged.messages))
    } catch {
      /* 见方法注释：补细节失败静默 */
    } finally {
      this.detailsInFlight = false
      if (this.detailsDirty) {
        this.detailsDirty = false
        void this.loadDetails(sessionId)
      } else if (this.sessionId() === sessionId) {
        this.loadingDetails.set(false)
      }
    }
  }

  /** 定稿消息（added / updated）：同 id 替换，否则按 `createdAt` 插到位。 */
  private onMessageArrived(payload: HostEvents['host.event.message.added']): void {
    if (payload.sessionId !== this.sessionId()) return
    const message = payload.message
    // 定稿到了：流式态收口（`final` 帧与 `message.added` 谁先到都行）
    const streaming = this.streaming()
    if (streaming && streaming.messageId === message.id) this.streaming.set(null)
    // 乐观行收口：用户消息一到，那条「发送中」就不再成立
    this.settleAgainst([message])

    const messages = this.messages()
    const index = messages.findIndex((item) => item.id === message.id)
    if (index >= 0) {
      const next = messages.slice()
      next[index] = message
      this.messages.set(next)
      return
    }
    const next = messages.slice()
    next.splice(insertionIndexFor(messages, message), 0, message)
    this.messages.set(next)
  }

  /** 流式帧：三分支的结论由 `applyStreamFrame` 给，这里只落 state。 */
  private onStreamFrame(payload: HostEvents['host.event.message.stream']): void {
    if (payload.sessionId !== this.sessionId()) return
    const step = applyStreamFrame(this.streaming(), payload)
    switch (step.kind) {
      case 'final':
        this.streaming.set(null)
        return
      case 'replace':
      case 'append':
        this.streaming.set(step.buffer)
        return
      case 'ignore':
        if (step.buffer) this.streaming.set(step.buffer)
        return
      case 'resync':
        void this.resyncStream(payload.sessionId, payload.messageId)
        return
    }
  }

  /**
   * 增量接不上时**拉全文对齐**（`host.session.message.get` 就是为它准备的）。
   *
   * 为何不「等下一个整帧」：下一个整帧要等到**定稿**（长回复可能几十秒），
   * 这段等待里用户看到的是一段不会再变长的半截正文 —— 比多一次 RPC 糟得多。
   */
  private async resyncStream(sessionId: string, messageId: string): Promise<void> {
    const endpoint = this.endpoint
    if (!endpoint) return
    const key = `${sessionId}\u0001${messageId}`
    if (this.resyncingStreams.has(key)) return
    this.resyncingStreams.add(key)
    try {
      const { message } = await endpoint.caller.call(
        'host.session.message.get',
        { sessionId, messageId },
        MESSAGE_LOAD_TIMEOUT_MS,
      )
      const current = this.streaming()
      // 只在「还盯着同一条」且「拉回来的确实更长」时采用：期间可能已定稿，或又收到更新的整帧
      if (current?.messageId !== messageId) return
      if (message.text.length <= current.text.length) return
      this.streaming.set({ messageId, text: message.text, seq: current.seq })
    } catch {
      /* 拉不到（旧电脑端没这个方法 / 链路刚好断了）：退化为「等下一个整帧」，不弹错 */
    } finally {
      this.resyncingStreams.delete(key)
    }
  }

  /** 运行态落 state（唯一入口：事件与将来可能的 resync 都走它）。 */
  private applyRuntime(runtime: RuntimeDTO): void {
    this.runtimeKnown.set(true)
    this.runtime.set(runtime)
    // 停止真的生效了：按钮恢复成「发送」（不等那个视觉兜底计时器）
    if (!runtime.working) this.clearCancelling()
  }

  /**
   * 把已落到实处（`messages` 里已有）的用户消息对应的乐观行收掉。
   *
   * 判据只靠「角色 + 同一段文字」：`createdAt` 是电脑侧时钟，与本机 `Date.now()` 不同源，
   * 拿它做时间窗会在时钟偏移的机器上永远对不上。同文多条时取**最早那条**，
   * 于是「连发两句一样的」也能一条一条收完。
   */
  private settleAgainst(messages: readonly MessageDTO[]): void {
    const pending = this.pending()
    if (pending.length === 0) return
    const settled = new Set<string>()
    for (const message of messages) {
      if (message.role !== 'user') continue
      const match = pending.find(
        (row) =>
          !settled.has(row.localId) &&
          row.status !== 'failed' &&
          ((row.serverId != null && row.serverId === message.id) || row.text === message.text),
      )
      if (match) settled.add(match.localId)
    }
    if (settled.size === 0) return
    this.pending.set(pending.filter((row) => !settled.has(row.localId)))
  }

  private updatePending(
    localId: string,
    update: (row: PendingMessage) => PendingMessage,
  ): void {
    const current = this.pending()
    const index = current.findIndex((row) => row.localId === localId)
    // 已收口（推送先到）或已换会话：对应答的后续处理直接丢掉
    if (index < 0) return
    const next = current.slice()
    next[index] = update(current[index])
    this.pending.set(next)
  }

  private noticeForSendError(err: unknown): string {
    if (err instanceof BridgeError) {
      if (err.code === 'E_BUSY') return copy.sendBusy
      if (err.code === 'E_NOT_FOUND') return copy.sendSessionGone
      // 链路断了：与「电脑端拒了」区分 —— 这句还能重发，且草稿一个字没动
      if (err.code === 'E_TRANSPORT') return copy.offlineCannotSend
    }
    return `${copy.sendFailedNotice}${detailOf(err)}`
  }

  private armCancelTimer(): void {
    this.clearCancelTimer()
    this.cancelTimer = setTimeout(() => {
      this.cancelTimer = null
      this.cancelling.set(false)
    }, CANCEL_SETTLE_MS)
  }

  private clearCancelTimer(): void {
    if (this.cancelTimer) {
      clearTimeout(this.cancelTimer)
      this.cancelTimer = null
    }
  }

  private clearCancelling(): void {
    this.clearCancelTimer()
    if (this.cancelling()) this.cancelling.set(false)
  }
}

function messageOf(err: unknown): string {
  return err instanceof Error && err.message ? err.message : String(err)
}

function detailOf(err: unknown): string {
  return err instanceof Error && err.message ? `：${err.message}` : ''
}
