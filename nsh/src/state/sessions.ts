// 会话列表（M3）：`host.session.list` 拉一次全量 + `host.event.session.list.changed` 全量替换。
//
// ⚠️ 顺序是电脑侧的语义（置顶优先 → `updatedAt` 倒序）：本文件**只存不改**，
// 连个排序工具都不提供 —— 一旦有了 sort，就一定会有人在某处调用它，
// 于是「列表顺序为什么和电脑上不一样」变成永远查不完的问题。
//
// ⚠️ `list.changed` 是**全局事件**，不需要 `host.session.subscribe`
// （那三道订阅门是 `message.*` / `runtime.changed` / `context.changed`，见 store-bridge.ts）。
// 订阅门写错的表现是「列表更新了但消息不动」或反之。

import { signal } from 'nsh'
import type { SessionSummaryDTO } from '../shared/remote/index'
import type { RemoteEndpoint } from '../shared/endpoint'
import { copy } from '../domain/copy'
import { pickEntrySession } from '../domain/session-entry'

export class SessionsStore {
  /** 电脑侧给的顺序，原样存放。 */
  readonly sessions = signal<readonly SessionSummaryDTO[]>([])
  /** 正在看的会话；`null` = 停在列表。 */
  readonly currentId = signal<string | null>(null)
  /** 第一次拉取已结束（成功 / 失败 / 先收到推送）—— 首页据此判断「能自动进入了吗」。 */
  readonly loaded = signal(false)
  readonly loading = signal(false)
  /** 拉取失败的原因（列表本身保留：电脑端没答 ≠ 会话被删光）。 */
  readonly error = signal<string | null>(null)

  private endpoint: RemoteEndpoint | null = null
  private offChanged: (() => void) | null = null
  /**
   * 列表的「代号」：每次推送 / 换链路 +1。
   *
   * 在途的 `refresh()` 回来时代号变了就**丢弃应答** —— 否则一份更旧的快照会盖掉
   * 刚推来的新列表，表现为「改个标题又变回去」的抖动（这类竞态只在慢链路才看得见，
   * 靠手验几乎抓不到）。
   */
  private epoch = 0

  /** 新链路就绪：先订阅再拉全量（先拉后订阅会漏掉这段窗口内的推送）。 */
  attach(endpoint: RemoteEndpoint): void {
    this.detach()
    this.endpoint = endpoint
    this.loaded.set(false)
    this.error.set(null)
    this.offChanged = endpoint.events.subscribe('host.event.session.list.changed', (payload) => {
      this.applyList(payload.sessions)
    })
    void this.refresh()
  }

  /**
   * 摘订阅（掉线 / 换链路）。
   *
   * ⚠️ **保留 `currentId`**：重连拿到的是全新 Endpoint，但用户看的还是同一个会话 ——
   * 清掉它，重连后就会「自动进入」到另一个会话（正在工作的那个），看起来像被踢了一下。
   */
  detach(): void {
    this.offChanged?.()
    this.offChanged = null
    this.endpoint = null
    this.epoch += 1
  }

  /** 回登录态（主动断开 / 硬拒绝）：会话属于上一台电脑，连 `currentId` 一起丢掉。 */
  reset(): void {
    this.detach()
    // 逐项判等再写：`reset` 在 effect 里被调用，无条件 set 会自己触发自己
    if (this.sessions().length > 0) this.sessions.set([])
    if (this.currentId() !== null) this.currentId.set(null)
    if (this.loaded()) this.loaded.set(false)
    if (this.loading()) this.loading.set(false)
    if (this.error() !== null) this.error.set(null)
  }

  /** 重新拉一次全量（失败重试 / 手动刷新）。 */
  async refresh(): Promise<void> {
    const endpoint = this.endpoint
    if (!endpoint) return
    const epoch = this.epoch
    this.loading.set(true)
    try {
      const result = await endpoint.caller.call('host.session.list', {})
      if (epoch !== this.epoch) return
      this.sessions.set(result.sessions)
      this.error.set(null)
    } catch (err) {
      if (epoch !== this.epoch) return
      this.error.set(`${copy.listFailed}${detailOf(err)}`)
    } finally {
      if (epoch === this.epoch) {
        this.loading.set(false)
        this.loaded.set(true)
      }
    }
  }

  /**
   * 进入「该进的那一个」（口径在 `domain/session-entry.ts`，这里只做两件事）：
   * 已有当前会话就原样留着，否则选一个并记下。
   */
  enterDefault(): SessionSummaryDTO | undefined {
    const picked = pickEntrySession(this.sessions(), this.currentId())
    if (!picked) return undefined
    if (this.currentId() !== picked.id) this.currentId.set(picked.id)
    return picked
  }

  /** 打开一个会话（列表点击）。列表里找不到 → `undefined`（调用方不要跳页）。 */
  open(sessionId: string): SessionSummaryDTO | undefined {
    const session = this.sessions().find((item) => item.id === sessionId)
    if (!session) return undefined
    this.currentId.set(sessionId)
    return session
  }

  /** 返回列表：清掉「当前会话」，下次自动进入可以重新选。 */
  close(): void {
    if (this.currentId() !== null) this.currentId.set(null)
  }

  /** 电脑侧推来的全量列表：整体替换，不做增量（增量合并会留下已删会话的幽灵）。 */
  private applyList(sessions: readonly SessionSummaryDTO[]): void {
    this.epoch += 1
    this.sessions.set(sessions)
    this.error.set(null)
    // 推送本身就是权威数据：它到了就不必再等 RPC（弱网下 RPC 可能还在排队）
    if (!this.loaded()) this.loaded.set(true)
    if (this.loading()) this.loading.set(false)
  }
}

function detailOf(err: unknown): string {
  return err instanceof Error && err.message ? `：${err.message}` : ''
}
