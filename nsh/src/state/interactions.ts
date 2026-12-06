// 待应答交互的注册表（M6）—— **全局**，不随会话切换而消失。
//
// 两个来源必须同时用：
// - `host.event.interaction.requested` / `.resolved`：增量，实时；
// - `host.interaction.list`：快照 —— `requested` 是**一次性事件**，链路晚建 / 重连 /
//   切后台回来都可能错过。错过时的表现是「会话卡在 working，界面上却没有任何可点的东西」。
//
// ⚠️ 判新旧只能用**本机到达时刻**（`arrivedAt`）：`createdAt` 是电脑侧时钟，与本机
// `Date.now()` 不同源，拿它比大小会把刚推到的卡片当成僵尸删掉。
//
// ⚠️ 卡片**不进消息窗口**：窗口属于某个会话，交互属于电脑侧的注册表。切会话再切回来，
// 窗口会重建，卡片不该跟着重建（也不能被重建清空）。

import { signal } from 'nsh'
import {
  BridgeError,
  answerActionError,
  normalizeChoiceAnswer,
  type AnswerAction,
  type InteractionDTO,
} from '../shared/remote/index'
import type { RemoteEndpoint } from '../shared/endpoint'
import { copy } from '../domain/copy'
import { answerNotice, resolvedNotice } from '../domain/interaction-view'

/** 「电脑已处理 / 已过期」这类提示停留多久（它是过程信息，不该长期占位）。 */
const NOTICE_TTL_MS = 6000

export interface InteractionEntry {
  dto: InteractionDTO
  /** **本机**到达时刻（ms）——判新旧只认它。 */
  arrivedAt: number
  /** 正在提交的动作：同一 id 串行，按下的那颗按钮转圈。 */
  answering?: AnswerAction
}

export interface AnswerOptions {
  /** `action='choose'` 时的选择结果（宽容解析在共享包里）。 */
  value?: unknown
  /** `tier='high'` 的批准必须为 true（电脑侧独立校验，这里先挡一道）。 */
  confirmed?: boolean
}

export class InteractionsStore {
  readonly items = signal<readonly InteractionEntry[]>([])
  /** 应答被拒 / 电脑已处理 / 拉起失败的一句话（渲染在卡片区上方）。 */
  readonly notice = signal<string | null>(null)
  readonly loading = signal(false)

  private endpoint: RemoteEndpoint | null = null
  private offs: Array<() => void> = []
  /** 到达时刻表：与 `items` 分开存，合并快照时要用它判「谁更晚」。 */
  private readonly arrivedAt = new Map<string, number>()
  private noticeTimer: ReturnType<typeof setTimeout> | null = null

  /** 新链路就绪：重订阅 + 拉快照补齐（**不清空已有卡片**：它们可能仍然有效）。 */
  attach(endpoint: RemoteEndpoint): void {
    this.detach()
    this.endpoint = endpoint
    const events = endpoint.events
    this.offs = [
      events.subscribe('host.event.interaction.requested', (payload) =>
        this.upsert(payload.interaction),
      ),
      events.subscribe('host.event.interaction.resolved', (payload) => {
        // 只对「屏幕上真有过的那张卡」说一句：否则任何终态都会冒出一句无关的提示
        const existed = this.items().some(
          (entry) => entry.dto.interactionId === payload.interactionId,
        )
        this.drop(payload.interactionId)
        if (!existed) return
        const message = resolvedNotice(payload.by, payload.outcome)
        if (message) this.note(message)
      }),
    ]
    void this.refresh()
  }

  detach(): void {
    for (const off of this.offs) off()
    this.offs = []
    this.endpoint = null
    if (this.loading()) this.loading.set(false)
  }

  /** 回登录态：交互属于上一台电脑。 */
  reset(): void {
    this.detach()
    if (this.items().length > 0) this.items.set([])
    if (this.notice() !== null) this.note(null)
    this.arrivedAt.clear()
  }

  /** 某个会话可见的卡片：本会话的 + 全局的（`sessionId === ''`；传 null 则只有全局）。 */
  visibleFor(sessionId: string | null): readonly InteractionEntry[] {
    return this.items().filter(
      (entry) => entry.dto.sessionId === '' || entry.dto.sessionId === sessionId,
    )
  }

  /**
   * 拉「当前待应答」快照并合并。
   *
   * 合并规则（照手机端，别改成「整体覆盖」）：
   * - 快照里有的 → 用快照的 dto 更新（内容可能变了），保留本机到达时刻；
   * - 快照里没有、但**本次拉取开始之后**才到的 → 保留（它比快照新，是竞态不是僵尸）；
   * - 其余本地条目 → 丢弃（电脑侧已不再挂起它，留着就是点不动的僵尸卡片）。
   */
  async refresh(): Promise<void> {
    const endpoint = this.endpoint
    if (!endpoint) return
    const startedAt = Date.now()
    this.loading.set(true)
    try {
      const { interactions } = await endpoint.caller.call('host.interaction.list', {})
      if (this.endpoint !== endpoint) return
      const alive = new Set(interactions.map((item) => item.interactionId))
      const kept = this.items().filter(
        (entry) =>
          alive.has(entry.dto.interactionId) ||
          (this.arrivedAt.get(entry.dto.interactionId) ?? 0) >= startedAt,
      )
      const now = Date.now()
      const merged = kept.map((entry) => {
        const fresh = interactions.find((item) => item.interactionId === entry.dto.interactionId)
        if (!fresh) return entry
        this.arrivedAt.set(fresh.interactionId, entry.arrivedAt)
        return { ...entry, dto: fresh }
      })
      const known = new Set(merged.map((entry) => entry.dto.interactionId))
      const added = interactions
        .filter((item) => !known.has(item.interactionId))
        .map((dto) => {
          this.arrivedAt.set(dto.interactionId, now)
          return { dto, arrivedAt: now }
        })
      const next = [...merged, ...added]
      // 到达时刻只留还在表里的（否则这张表会随「历史上出现过的交互」一直涨）
      const live = new Set(next.map((entry) => entry.dto.interactionId))
      for (const id of [...this.arrivedAt.keys()]) {
        if (!live.has(id)) this.arrivedAt.delete(id)
      }
      this.items.set(next)
    } catch {
      /* 拉起失败不弹错：事件通道若活着，卡片照样会来 */
    } finally {
      if (this.endpoint === endpoint) this.loading.set(false)
    }
  }

  /**
   * 应答一次交互。返回是否被电脑侧接受。
   *
   * 三道本地闸（都是为了少一次注定被拒的 RPC，口径与电脑侧一致）：
   * 1. **串行**：同一 id 在途时忽略后续点击（否则第二次必得 `already-settled`，`by` 还可能记错人）；
   * 2. **动作合法性**：`answerActionError`（共享包，两端同一份）；
   * 3. **高风险确认**：`tier:'high'` 的允许必须带 `confirmed:true`。
   */
  async answer(
    interactionId: string,
    action: AnswerAction,
    options: AnswerOptions = {},
  ): Promise<boolean> {
    const entry = this.find(interactionId)
    if (!entry) return false
    if (entry.answering) return false
    const illegal = answerActionError(entry.dto, action)
    if (illegal) {
      this.note(answerNotice(illegal))
      return false
    }
    if (action === 'allow' && entry.dto.tier === 'high' && options.confirmed !== true) {
      this.note(answerNotice('confirm-required'))
      return false
    }
    let value: unknown
    if (action === 'choose') {
      const normalized = normalizeChoiceAnswer(options.value)
      if (!normalized) {
        this.note(answerNotice('invalid-value'))
        return false
      }
      value = normalized.uiData
    }
    const endpoint = this.endpoint
    if (!endpoint) {
      this.note(copy.answerOffline)
      return false
    }

    this.setAnswering(interactionId, action)
    try {
      const result = await endpoint.caller.call('host.interaction.answer', {
        interactionId,
        action,
        ...(value !== undefined ? { value } : {}),
        ...(options.confirmed ? { confirmed: true } : {}),
      })
      if (!result.accepted) {
        /*
         * 卡片何时收起：三种「这次没走完但交互仍有效」的拒绝必须**留着卡片**
         * （缺确认 / 动作对不上类型 / 内容为空）；另外两种是电脑侧已不再挂起 → 收起，
         * 否则就是点不动的僵尸卡片。
         */
        const keep =
          result.reason === 'confirm-required' ||
          result.reason === 'unsupported-by-host' ||
          result.reason === 'invalid-value'
        if (!keep) this.drop(interactionId)
        this.note(answerNotice(result.reason))
        return false
      }
      this.drop(interactionId)
      this.note(null)
      return true
    } catch (err) {
      // 网络失败不删卡片：交互大概率仍然有效，重连后还能答
      const offline = err instanceof BridgeError && err.code === 'E_TRANSPORT'
      this.note(offline ? copy.answerOffline : `${copy.answerFailed}${detailOf(err)}`)
      return false
    } finally {
      this.clearAnswering(interactionId)
    }
  }

  /* ───────────────────────── 内部 ───────────────────────── */

  private find(interactionId: string): InteractionEntry | undefined {
    return this.items().find((entry) => entry.dto.interactionId === interactionId)
  }

  /** 事件到达：同 id 更新内容（到达时刻不动），否则追加。 */
  private upsert(interaction: InteractionDTO): void {
    const items = this.items()
    const index = items.findIndex((entry) => entry.dto.interactionId === interaction.interactionId)
    if (index >= 0) {
      const next = items.slice()
      next[index] = { ...items[index], dto: interaction }
      this.items.set(next)
      return
    }
    const now = Date.now()
    this.arrivedAt.set(interaction.interactionId, now)
    this.items.set([...items, { dto: interaction, arrivedAt: now }])
    // 新请求到了：上一条「电脑已处理」的提示已经过时
    if (this.notice() !== null) this.note(null)
  }

  private drop(interactionId: string): void {
    this.arrivedAt.delete(interactionId)
    const items = this.items()
    if (!items.some((entry) => entry.dto.interactionId === interactionId)) return
    this.items.set(items.filter((entry) => entry.dto.interactionId !== interactionId))
  }

  private setAnswering(interactionId: string, action: AnswerAction): void {
    this.updateEntry(interactionId, (entry) => ({ ...entry, answering: action }))
  }

  private clearAnswering(interactionId: string): void {
    this.updateEntry(interactionId, (entry) => {
      const { answering: _answering, ...rest } = entry
      return rest
    })
  }

  private updateEntry(
    interactionId: string,
    update: (entry: InteractionEntry) => InteractionEntry,
  ): void {
    const items = this.items()
    const index = items.findIndex((entry) => entry.dto.interactionId === interactionId)
    if (index < 0) return
    const next = items.slice()
    next[index] = update(items[index])
    this.items.set(next)
  }

  /** 一行提示（几秒后自己消失；它是过程信息，不该长期占位）。 */
  private note(text: string | null): void {
    if (this.noticeTimer) {
      clearTimeout(this.noticeTimer)
      this.noticeTimer = null
    }
    this.notice.set(text)
    if (text === null) return
    this.noticeTimer = setTimeout(() => {
      this.noticeTimer = null
      this.notice.set(null)
    }, NOTICE_TTL_MS)
  }
}

function detailOf(err: unknown): string {
  return err instanceof Error && err.message ? `：${err.message}` : ''
}
