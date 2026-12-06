// 「这一下 Enter 该不该发」—— 纯函数。
//
// 为什么值得单列：四道闸里有两道是**平台相关**的，而它们的错法都很糟：
// - 中文输入法组合期间的 Enter 是**选字**，不是发送（发出去就是一串拼音）；
// - 断链时把草稿清掉，用户敲的一整段话没了（比「没发出去」严重得多）。
// 放在组件里只能靠手验，而手验恰恰覆盖不到「用户装了三种输入法」的组合。

export type IgnoreReason =
  /** 输入法正在组合（Enter 属于输入法，不属于应用）。 */
  | 'composing'
  /** 全是空白：发出去是一条空气泡。 */
  | 'empty'
  /** 未连接 / 链路没就绪：写清楚「没发出去」，但**不动草稿**。 */
  | 'offline'
  /** 上一条还在发：挡住双击 Enter 造成的重复消息。 */
  | 'in-flight'

export type SubmitDecision = { kind: 'send'; text: string } | { kind: 'ignore'; reason: IgnoreReason }

/**
 * Enter / 点发送的判定。顺序即优先级：
 * 组合中 → 空文 → 离线 → 在途。
 *
 * 组合判定必须在最前：组合期间 `draft` 可能已经有内容（用户先打字、再改一个字），
 * 只看「文不空」就会把拼音发出去。
 */
export function decideSubmit(input: {
  draft: string
  composing: boolean
  online: boolean
  inFlight: boolean
}): SubmitDecision {
  if (input.composing) return { kind: 'ignore', reason: 'composing' }
  const text = input.draft.trim()
  if (!text) return { kind: 'ignore', reason: 'empty' }
  if (!input.online) return { kind: 'ignore', reason: 'offline' }
  if (input.inFlight) return { kind: 'ignore', reason: 'in-flight' }
  return { kind: 'send', text }
}
