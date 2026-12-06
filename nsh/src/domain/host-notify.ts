// 系统通知的「要不要打扰」与「通知叫什么」（纯函数，不碰平台 API）。
//
// 判据只有一条：**窗口不在前台**。与桌面端 `tray/notify.rs::decide_remind` 同口径 ——
// 那边还多 `enabled` / `force_active` 两个参数（设置页的开关），本端没有设置页，因此不设开关；
// `viewing`（正在看这条回复）也不必单独判：窗口在前台就已经不打扰，窗口在后台时它也必然为假。
//
// 为什么判据不在这里读 `focusedWindow()`：那是响应式的，放进同一个 effect 会让「窗口失焦」
// 这件与一轮对话无关的事重跑通知逻辑（旧的一轮会被再弹一遍）。判断所需的「前台」由调用方
// 用一个普通变量维护，这里只接一个布尔。

/** 一条完成提醒的正文上限（与桌面端 `lastAssistantPreview` 同口径：120 字）。 */
export const NOTIFY_PREVIEW_CHARS = 120

/** 该不该弹：窗口失去焦点才弹（窗口在前台时结果就在眼前）。 */
export function shouldNotify(input: { focused: boolean }): boolean {
  return !input.focused
}

/** 完成提醒的 id：同一会话反复跑完只替换同一条，不让系统里堆一屏（nsh 同 id 即替换）。 */
export function runNotificationId(sessionId: string): string {
  return `run:${sessionId}`
}

/**
 * 审批提醒的 id：**一条审批一条**（可能同时挂着两条 —— 替换会让前一条无声消失）。
 *
 * 用 `requestId` 而不是会话 id：卡的生死由它决定，处理掉就 `close` 这一条。
 */
export function approvalNotificationId(requestId: string): string {
  return `ask:${requestId}`
}

/**
 * 解析通知 id：`run:<sessionId>` / `ask:<requestId>`（认不出来返回 `null`）。
 *
 * 点击通知时只有 id 能带信息（那条通知可能是上一次运行留下的）：
 * 完成提醒自带会话 id，审批提醒的会话 id 由通知器自己记（见 `screens/host/notifier.ts`）。
 */
export function parseNotificationId(
  id: string,
): { kind: 'run' | 'ask'; key: string } | null {
  const at = id.indexOf(':')
  if (at <= 0) return null
  const key = id.slice(at + 1)
  if (!key) return null
  const kind = id.slice(0, at)
  if (kind === 'run' || kind === 'ask') return { kind, key }
  return null
}

/**
 * 通知正文：换行折成空格（系统通知只给一行多的高度），过长截断。
 *
 * 空正文返回空串 —— 由调用方换成「AI 回复完成 / 出错」，不让通知只剩一个标题。
 */
export function previewText(text: string, limit = NOTIFY_PREVIEW_CHARS): string {
  const flat = text.replace(/\s+/g, ' ').trim()
  if (flat.length <= limit) return flat
  return `${flat.slice(0, limit).trimEnd()}…`
}

/** 一轮结束的事实（store 在 `run-end` 时记下，页面据此发通知）。 */
export interface RunNotice {
  sessionId: string
  title: string
  /** 最后一条 AI 正文（已截断；切到别的会话时是空串） */
  preview: string
  failed: boolean
}

/** 一条审批通知里要说的三件事（会话标题 + 卡片的类型）。 */
export interface ApprovalNotice {
  requestId: string
  sessionId: string
  title: string
  /** 卡片类型（`tool` / `user_choice` 一类，引擎原样给的） */
  kind: string
}
