// 系统通知的出口与「发哪条、什么时候收掉」（一个可注入的小对象）。
//
// 为什么做成可注入：无头 runner 与 `nsh test --target windows` 的开发宿主里
// `Notifications.permission()` 都是 `unavailable`、`show()` 恒为 `false`（实测，见 08 §8.24）——
// 用例里只有把出口换成替身，才能断言「什么条件下发了哪一条、body 是什么」。
//
// 为什么「发」失败一律吞掉：通知是旁路（结果本来就在界面上），系统没弹不是业务失败。
// 把它变成错误条只会让用户以为对话出了问题。

import { Notifications } from 'nsh'
import { copy } from '../../domain/copy'
import {
  approvalNotificationId,
  parseNotificationId,
  runNotificationId,
  type ApprovalNotice,
  type RunNotice,
} from '../../domain/host-notify'

/** 通知出口：真实实现走系统通知，用例注入替身。 */
export interface NotificationSink {
  /** 确保能弹（幂等；平台不支持 / 用户拒绝时什么都不做）。 */
  ensure(): Promise<void>
  show(options: { id: string; title: string; body: string }): Promise<boolean>
  close(id: string): Promise<void>
  /** 用户点了通知（`id` 是当时给的 id）；返回取消监听的函数。 */
  onPress(listener: (id: string) => void): () => void
}

/**
 * 系统通知。
 *
 * `ensure()` 只在 `default`（还没问过）时请求一次：`granted` / `denied` 都不会再变
 * （后者只由系统设置改），反复请求没有意义。`unavailable` 是正常形态 —— 开发宿主里恒为此值。
 */
export const systemNotifications: NotificationSink = {
  async ensure() {
    try {
      if ((await Notifications.permission()) === 'default') await Notifications.requestPermission()
    } catch {
      // 没有 notifications 能力 / 平台不支持：后面的 show 会回 false，这里不冒到界面
    }
  },
  async show(options) {
    try {
      return await Notifications.show(options)
    } catch {
      return false
    }
  },
  async close(id) {
    try {
      await Notifications.close(id)
    } catch {
      // 同上：收不掉一条通知不值得打扰用户
    }
  },
  onPress(listener) {
    try {
      return Notifications.on('press', (press) => listener(press.id))
    } catch {
      // 没有 notifications 能力时 `on` 会 throw：当作没这个事件，不是错误
      return () => {}
    }
  },
}

/** 通知器：id 的造法、权限只问一次、审批通知 → 会话 id 的对照表。
 *
 * 那张对照表不是冗余：点通知时那张审批卡**可能已经被处理掉**（`interactions` 里查不到了），
 * 此时反查列表只会得到「认不出来」。
 */
export class HostNotifier {
  private ensured: Promise<void> | null = null
  private readonly approvalSessions = new Map<string, string>()

  constructor(private readonly sink: NotificationSink) {}

  /** 一轮跑完（含出错）→ 一条；同一会话替换上一条。 */
  async completed(run: RunNotice): Promise<void> {
    await this.ensure()
    await this.sink.show({
      id: runNotificationId(run.sessionId),
      title: run.title || copy.appName,
      body: run.preview || (run.failed ? copy.hostNotifyFailed : copy.hostNotifyDone),
    })
  }

  /** 等用户确认 → 一条（一条审批一条，不互相替换）。 */
  async approval(notice: ApprovalNotice): Promise<void> {
    this.approvalSessions.set(notice.requestId, notice.sessionId)
    await this.ensure()
    await this.sink.show({
      id: approvalNotificationId(notice.requestId),
      title: notice.title || copy.appName,
      body: copy.hostNotifyApproval(notice.kind),
    })
  }

  /** 卡片被回答 / 被撤销 → 收掉那条通知。 */
  async closeApproval(requestId: string): Promise<void> {
    this.approvalSessions.delete(requestId)
    await this.sink.close(approvalNotificationId(requestId))
  }

  /**
   * 点通知要打开哪个会话（`null` = 认不出来，什么都没发生）。
   *
   * 完成提醒自带会话 id；审批提醒查 `approvalSessions` —— 收到 `closeApproval` 之后就不认了
   * （点一条已经处理掉的提醒，切过去也没有卡可看）。
   */
  sessionOf(notificationId: string): string | null {
    const parsed = parseNotificationId(notificationId)
    if (!parsed) return null
    if (parsed.kind === 'run') return parsed.key
    return this.approvalSessions.get(parsed.key) ?? null
  }

  /** 订阅点击：只把认得出会话的 id 交出去（其余当作没发生）。 */
  onPress(handler: (sessionId: string) => void): () => void {
    return this.sink.onPress((id) => {
      const sessionId = this.sessionOf(id)
      if (sessionId) handler(sessionId)
    })
  }

  private ensure(): Promise<void> {
    this.ensured ??= this.sink.ensure()
    return this.ensured
  }
}
