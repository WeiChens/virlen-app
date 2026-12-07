// 消息**行模型** —— 消息数组 → 列表的「行」，以及工具卡片的显示口径（纯函数，可单测）。
//
// 为什么需要中间一层：「一条消息 = 一行」在真机上不成立。
// 1. **连续的工具调用**会把对话流刷屏（一路 `read_file` / `grep`）→ 合成一组，折叠成
//    「N 次工具调用」；组的关键判据是**屏幕上看得见的边界**：纯工具调用轮的 assistant 正文
//    是空串（引擎每轮都先落一条 assistant 再执行工具），按「数组里紧挨着」判合并，真机上
//    几乎不会触发 —— 所以中间那条「什么都渲染不出来」的消息**不打断**合并。
// 2. **什么都渲染不出来的消息**（空正文的 user / assistant）不单独占行。
//
// ⚠️ 与 M4 计划的一处偏差：计划写的是「把 `role:'tool'` 折进发起它的 assistant 的
// `toolCalls[]`」。**不需要**：现在的 DTO 里 `toolName` / `toolArgs` / `toolArgsFull` /
// `isError` 已经是电脑侧按 `toolCallId` 反查好的投影（见 `protocol/api.ts` 的 MessageDTO），
// 客户端再用 assistant 侧索引去合并，只会多出第二份「同一个事实」的来源，而且跨页时
// assistant 那条可能不在窗口里 —— 那时卡片就只能退化。按消息自身成卡才是唯一稳的形状。

import type { MessageDTO } from '../shared/remote/index'
import { copy } from './copy'

/** 列表的一行。 */
export type ChatRow =
  /** 一条自己成行的消息。`key` 直接用消息 id（与展开态记账同一把钥匙）。 */
  | { kind: 'message'; key: string; message: MessageDTO }
  /** 一段连续的工具调用（≥2 条才成组）。 */
  | { kind: 'tools'; key: string; messages: readonly MessageDTO[] }

/**
 * 组行的 key 前缀。
 *
 * 组没有「一条消息的 id」可用（成员会随消息入站往后长），但它必须有个稳定 key 来承载
 * 展开态：用首条成员 id 加前缀 —— 组在尾部长大时首条不变，展开态就跟着它走。
 */
const GROUP_PREFIX = 'tools:'

export function hasBody(message: Pick<MessageDTO, 'text'>): boolean {
  return message.text.trim().length > 0
}

/**
 * 正文是否被电脑侧**按传输档位省略**。
 *
 * 判据是**标记**而不是「正文为空」：空正文有两种含义 —— 真的没输出、被策略省略了 ——
 * 工具卡片的文案恰恰要在这两种情形下说不同的话（说反了就是编一句不成立的结论）。
 * 不穷举取值：有**任何**完整性标记都算「正文不完整」（将来加「截断」档位时仍然诚实）。
 */
export function isDetailOmitted(message: Pick<MessageDTO, 'detail'>): boolean {
  return message.detail != null
}

/**
 * 一条消息是否**什么都渲染不出来**（`user` / `assistant` 的空正文）。
 *
 * `tool` / `system` 恒为 false：它们的卡片头永远有东西可看，哪怕正文是空串 ——
 * 那正是「这次调用没有输出」要说的事。
 * 带引用 / 带文件引用的消息即使不写正文也看得见东西（引用条 / 文件条），不能丢。
 */
export function rendersNothing(
  message: Pick<MessageDTO, 'role' | 'text' | 'quotes' | 'files'> & { reasoning?: string },
): boolean {
  if (message.role === 'tool' || message.role === 'system') return false
  if ((message.quotes?.length ?? 0) > 0) return false
  if ((message.files?.length ?? 0) > 0) return false
  // 只有思考没有正文也要占一行：思考类模型在正文之前会先流很久，丢掉它就是「发了没反应」
  if (message.reasoning?.trim()) return false
  return !hasBody(message)
}

/**
 * 切行：连续的工具调用合成一组，渲染不出东西的消息不占行。
 *
 * 顺序保持原样（列表顺序是权威，本函数只做「合并 / 丢弃」两种减法）。
 */
export function buildRows(messages: readonly MessageDTO[]): ChatRow[] {
  const rows: ChatRow[] = []
  let run: MessageDTO[] = []
  const flush = (): void => {
    if (run.length === 1) rows.push({ kind: 'message', key: run[0].id, message: run[0] })
    else if (run.length > 1) rows.push({ kind: 'tools', key: GROUP_PREFIX + run[0].id, messages: run })
    run = []
  }

  for (const message of messages) {
    if (message.role === 'tool') {
      run.push(message)
      continue
    }
    // 空正文既不打**工具段**（屏幕上它不存在），也不单独成行
    if (rendersNothing(message)) continue
    flush()
    rows.push({ kind: 'message', key: message.id, message })
  }
  flush()
  return rows
}

/**
 * **尾部签名** —— 「列表尾巴是什么」的一句话摘要，UI 据此决定该不该跟着落底。
 *
 * ⚠️ 不能拿「消息条数」当判据：**前插**（加载更早的消息）同样让条数变，而那时用户正盯着
 * 历史看，落底等于把他一把拽到最下面。尾部签名对前插**不变**（只动头部）。
 * 末行是工具组时要带上成员数：往末尾那个组里并进一条工具调用也算「尾部有新内容」。
 */
export function tailSignature(rows: readonly ChatRow[]): string {
  const last = rows[rows.length - 1]
  if (!last) return ''
  return last.kind === 'tools' ? `${last.key}#${last.messages.length}` : last.key
}

/** 行数。末尾空行不算（工具输出几乎都以换行结尾，不扣就会每条都多报一行）。 */
export function countLines(text: string): number {
  const body = text.replace(/\n+$/, '')
  return body.trim() ? body.split('\n').length : 0
}

/**
 * 工具卡片的**视图模型**（组件只负责摆控件，这里决定「显示什么」）。
 *
 * 纪律（与桌面 / 手机端同口径）：
 * - 工具名不猜：电脑侧解析不到就 `null`，由组件显示中性文案；
 * - `args` 是电脑侧已格式化好的一行摘要，**不重拼、也不从正文反推**；
 * - `argsFull` 只允许**用户点开**才渲染（它可能含 `write_file.content` 全文）；
 * - `omitted`（按档位省略）与 `deferred`（马上会补）是**两种不同的事实**，文案不能混；
 * - 成败看 `isError`（缺席按成功），不看正文。
 */
export interface ToolView {
  name: string | null
  args: string | null
  argsFull: string | null
  /** 折叠态右侧：正常是规模（`3 行`）；被省略是「已省略」；真没输出是空串。 */
  size: string
  /** 展开后正文底部的规模（`3 行 · 58 字符`）；无正文时为空串。 */
  meta: string
  omitted: boolean
  deferred: boolean
  status: 'ok' | 'error'
}

export function toolView(message: MessageDTO): ToolView {
  const omitted = isDetailOmitted(message)
  const lines = countLines(message.text)
  const name = message.toolName ?? null
  const args = message.toolArgs ?? null
  const argsFull = message.toolArgsFull ?? null
  const deferred = message.deferred === true
  const status: ToolView['status'] = message.isError ? 'error' : 'ok'

  if (lines === 0) {
    return {
      name,
      args,
      argsFull,
      // 不报「0 行」：那比承认「没有输出」更让人困惑
      size: omitted ? copy.toolOmitted : '',
      meta: '',
      omitted,
      deferred,
      status,
    }
  }
  return {
    name,
    args,
    argsFull,
    size: copy.toolLines(lines),
    meta: copy.toolMeta(lines, message.text.length),
    omitted,
    deferred,
    status,
  }
}

/** 工具组的折叠态小结：只说「调了几次 + 一共多大 + 哪几个工具」，不摆输出预览。 */
export interface ToolGroupView {
  label: string
  /**
   * 工具名预览（组头那颗等宽胶囊）：按**首次出现顺序去重**，最多的三个之后给省略号。
   *
   * 为什么去重而不是逐条列：一次 `read_file` × 8 的组里列 8 个同名项，胶囊会被截成一堆重复字，
   * 反而看不出「这组干了什么」。
   */
  names: string
  /** `共 128 行` / 有省略时 `已省略` / 一条正文都没有时空串。 */
  size: string
  omitted: boolean
}

/** 组头最多预览几个工具名（桌面端 `&__tools` 的 `max-width: 280px` 大约就这么多）。 */
const GROUP_PREVIEW_NAMES = 3

export function toolGroupView(messages: readonly MessageDTO[]): ToolGroupView {
  let lines = 0
  let omitted = false
  const names: string[] = []
  for (const message of messages) {
    lines += countLines(message.text)
    omitted = omitted || isDetailOmitted(message)
    const name = message.toolName
    if (name && !names.includes(name)) names.push(name)
  }
  const preview = names.slice(0, GROUP_PREVIEW_NAMES).join(' · ')
  return {
    label: copy.toolGroupLabel(messages.length),
    names: names.length > GROUP_PREVIEW_NAMES ? `${preview} …` : preview,
    size: lines > 0 ? copy.toolGroupLines(lines) : omitted ? copy.toolOmitted : '',
    omitted,
  }
}

/**
 * 系统消息（压缩产生的上下文摘要）的折叠态「标签 + 预览」。
 *
 * 电脑侧写摘要时正文是 `[上下文摘要] ……`：方括号前缀是它的显示约定，这里拆成小标签，
 * 剩下的当预览。**拿不到前缀就退化为「系统消息」，不猜正文语义**（与工具名同一条纪律）。
 */
export function systemLabel(
  message: Pick<MessageDTO, 'text'>,
): { tag: string; preview: string } {
  const text = message.text.trim()
  const match = /^\[([^\]\n]{1,20})\]\s*/.exec(text)
  if (!match) return { tag: copy.systemFallbackTag, preview: firstLinePreview(text) }
  return { tag: match[1], preview: firstLinePreview(text.slice(match[0].length)) }
}

/** 第一行非空文本，超长截断（折叠态头只有一行）。 */
export function firstLinePreview(text: string, max = 60): string {
  const firstLine = text.split('\n').find((line) => line.trim())
  if (!firstLine) return ''
  const trimmed = firstLine.trim()
  return trimmed.length > max ? `${trimmed.slice(0, max)}…` : trimmed
}
