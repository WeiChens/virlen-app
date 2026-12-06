// 消息窗口的纯运算（去重 / 插入位置 / 两阶段补细节）—— 都在 `state/chat.ts` 的写入路径上。
//
// 为什么单列：这三件事的错法全是**静默**的 —— 同 id 两条会让列表 key 冲突（行折叠态张冠李戴），
// 前插落到尾部会让历史跑到最新消息后面，补细节整窗重建会让列表白重渲染。放在 store 里就只能靠人看。

import type { MessageDTO } from '../shared/remote/index'

/**
 * 按 id 去重，保留**首次出现**的那一条与它的位置。
 *
 * 重复从哪来：电脑侧的前插窗口（`[...page.messages, ...既有]`）在游标重叠时会自带重复，
 * 而客户端的另外两条写入通道（`message.added` 按 id 判重、续页按 id 过滤）进不来。
 *
 * 保留先出现的那一条：位置与内容取自同一份快照，不会「位置来自 A、内容来自 B」。
 * 无重复时**原样返回入参**（渲染路径上每帧都跑，换引用会让行模型白白重建）。
 */
export function dedupeMessages<T extends { id: string }>(messages: readonly T[]): T[] {
  if (messages.length < 2) return messages as T[]
  const seen = new Set<string>()
  let duplicated = false
  for (const message of messages) {
    if (seen.has(message.id)) {
      duplicated = true
      break
    }
    seen.add(message.id)
  }
  if (!duplicated) return messages as T[]
  const kept: T[] = []
  const out = new Set<string>()
  for (const message of messages) {
    if (out.has(message.id)) continue
    out.add(message.id)
    kept.push(message)
  }
  return kept
}

/**
 * 一条消息该插到窗口的哪个位置。
 *
 * 为什么不能「新到的一律追加到尾部」：**向前回补**（上滑续页）拿到的消息时间戳比本地最旧的
 * 还早，追加就成了「历史跑到最新消息后面」（真机原话：「加载更早的消息，结果它们追加到了后面」）。
 * 判据用 `createdAt`：两端同源可比，且**与到达顺序无关** —— `message.added` 与续页应答谁先到，
 * 最终顺序一致（先到的按时间插到位，后到的被 id 判重挡掉）。
 */
export function insertionIndexFor(
  messages: readonly Pick<MessageDTO, 'createdAt'>[],
  incoming: Pick<MessageDTO, 'createdAt'>,
): number {
  // 严格大于：时间戳相同的插到它们**之后**（同批消息的相对顺序保持稳定）
  for (let i = 0; i < messages.length; i += 1) {
    if (messages[i].createdAt > incoming.createdAt) return i
  }
  return messages.length
}

/**
 * 本地这条是否**需要**用电脑侧的完整投影替换（两阶段加载的合并判据）。
 *
 * 只在「重字段确实有变化」或「还带着 `deferred`」时替换 —— 换引用会让整窗派生重算。
 */
export function needsDetail(local: MessageDTO, full: MessageDTO): boolean {
  if (local.deferred || full.deferred) return true
  return (
    local.text !== full.text ||
    local.toolArgsFull !== full.toolArgsFull ||
    local.toolArgs !== full.toolArgs ||
    (local.detail ?? null) !== (full.detail ?? null)
  )
}

/**
 * 把完整窗口的重字段按 id 补回本地摘要窗口。
 *
 * 只覆盖本地**已存在**的同 id 条目：不新增 / 不删除 / 不重排 —— 期间经 `message.added`
 * 新到的消息由事件通道负责，续页进来的更早消息也不会被这份「尾部窗口」抹掉。
 */
export function mergeDetails(
  local: readonly MessageDTO[],
  full: readonly MessageDTO[],
): { messages: MessageDTO[]; changed: boolean } {
  if (local.length === 0 || full.length === 0) return { messages: local as MessageDTO[], changed: false }
  const byId = new Map(full.map((message) => [message.id, message]))
  let changed = false
  const merged = local.map((message) => {
    const complete = byId.get(message.id)
    if (!complete || !needsDetail(message, complete)) return message
    changed = true
    return complete
  })
  return { messages: changed ? merged : (local as MessageDTO[]), changed }
}
