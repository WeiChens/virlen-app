// 流式帧合并（`host.event.message.stream`）—— 纯函数，M4 重点单测对象。
//
// 为什么不能「是增量就拼」：客户端手上有多少正文**只有它自己知道**。三种情形会让它落后：
// ① 中途才订阅（前面的增量已经发过了）；② `messages.reset` / 切回会话后本地流式态被清空；
// ③ 断线重连（换链路，基准全丢）。`offset` 让这三种都能被发现：
//   - `offset + text.length ≤ 本地长度` → 完全重复 → 丢掉（只推进 seq）；
//   - `offset ≤ 本地长度`          → 部分重叠 → 只补尾巴；
//   - `offset > 本地长度`          → 真缺一段 → 拉全文重基准（**本帧丢弃**）。
// 没有 `offset` 就只能靠 `seq` 连续性猜，而猜错是**静默的正文错位**（比丢帧难查得多）。

/** 本地正在长的那一条。 */
export interface StreamBuffer {
  messageId: string
  text: string
  seq: number
}

/** 线上的一帧（只取本端用到的字段）。 */
export interface StreamFrame {
  messageId: string
  seq: number
  mode: 'full' | 'delta'
  text: string
  offset?: number
  final: boolean
}

/**
 * 一帧的处理结论。**纯函数只给结论，写 state 的是调用方** —— 于是「三分支」可以在
 * 无链路、无 UI 的情况下逐条验。
 */
export type StreamStep =
  /** 整帧替换（首帧 / 正文被改写 / 老电脑端每帧整段）。 */
  | { kind: 'replace'; buffer: StreamBuffer }
  /** 追加（全新尾段或部分重叠后的尾巴）。 */
  | { kind: 'append'; buffer: StreamBuffer }
  /** 完全重复：正文不动。`buffer` 为 `null` 表示连 seq 都不用记（不是同一条消息）。 */
  | { kind: 'ignore'; buffer: StreamBuffer | null }
  /** 缺了一段：调用方应调 `host.session.message.get` 拉全文重基准。 */
  | { kind: 'resync' }
  /** 收尾：清空流式态，等 `message.added` 落地定稿正文。 */
  | { kind: 'final' }

export function applyStreamFrame(prev: StreamBuffer | null, frame: StreamFrame): StreamStep {
  /*
   * 收尾帧**不采纳**它的 `text`：定稿正文以随后的 `message.added` 为准。
   * 采纳它就会在消息落库之前先把界面钉死在一份可能还没落库的正文上。
   */
  if (frame.final) return { kind: 'final' }

  const same = prev !== null && prev.messageId === frame.messageId
  const base = same ? prev.text : ''

  if (frame.mode === 'full') {
    return { kind: 'replace', buffer: { messageId: frame.messageId, text: frame.text, seq: frame.seq } }
  }

  const offset = frame.offset
  if (offset == null) {
    // 无偏移的增量（本版电脑侧不会发）：只能按 seq 连续性判断，接不上就重基准
    if (same && frame.seq === prev.seq + 1) {
      return { kind: 'append', buffer: { messageId: frame.messageId, text: base + frame.text, seq: frame.seq } }
    }
    return { kind: 'resync' }
  }

  const skip = offset - base.length
  if (skip > 0) return { kind: 'resync' }

  // skip < 0：本地已比对方基准长 —— 只取「本地长度 − offset」之后的那截
  const tail = skip < 0 ? frame.text.slice(-skip) : frame.text
  if (!tail) {
    // 完全重复（重连后服务端仍按旧基准推了几帧）：只推进 seq，不动正文
    return { kind: 'ignore', buffer: same ? { messageId: prev.messageId, text: prev.text, seq: frame.seq } : null }
  }
  return { kind: 'append', buffer: { messageId: frame.messageId, text: base + tail, seq: frame.seq } }
}
