// 运行态（`RuntimeDTO`）→ 可渲染的描述。**唯一投影口径**，纯函数。
//
// 三条硬规则（照 docs/nsh-client/05 §6.3，别自创）：
// 1. `runningTools` 与流式正文**并存**（正文在上、工具行在下），有它时不再显示
//    「正在思考…」—— 两个状态同时出现看起来像卡死；
// 2. `runningTools` **不是进度**：没有百分比、没有输出，`args` 是一行摘要；
// 3. `paused` 下既不显示「正在思考…」也不显示 runningTools —— 那些调用是「等继续」
//    而不是「正在执行」，说反了会让用户以为还在跑。
//
// 放在 domain 而不是组件里：这张矩阵的错法全是静默的（少显示一行、多显示一行都不报错），
// 只有纯函数能被逐格钉住。

import type { RunningToolDTO, RuntimeDTO } from '../shared/remote/index'
import { copy } from './copy'

/** 尾部最多列几个正在执行的工具（再多就计入「等 N 个」）。 */
export const RUNNING_TOOLS_MAX = 3

export interface RunningToolRow {
  toolCallId: string
  label: string
}

export interface RunningToolsView {
  /** 要显示的行（最多 `RUNNING_TOOLS_MAX` 条）。 */
  rows: RunningToolRow[]
  /**
   * 没列出来的条数（0 = 全列了）。
   *
   * 为何要摆一个数：一批并行调用可能有十几个，全列会把尾部撑成一屏；
   * 但**少列几条却不告知**就是撞着数（用户以为就这几个）。
   */
  more: number
}

/** 空的视图用同一个常量：每次新建会让下游的依赖比较每次都变。 */
export const EMPTY_RUNNING_TOOLS: RunningToolsView = { rows: [], more: 0 }

/** 字符数 → `1.2k`（与桌面 token 环、手机端 `formatTokens` 同一套显示口径）。 */
export function formatChars(chars: number): string {
  // 非有限值（字段缺失算出来的 NaN）不能吐出一句 "NaN 字符" —— 那比不说更糟
  if (!Number.isFinite(chars)) return '0'
  if (chars < 1000) return String(Math.max(0, Math.trunc(chars)))
  const k = chars / 1000
  return `${Number.isInteger(k) ? k.toFixed(0) : k.toFixed(1)}k`
}

/**
 * 一行「正在执行 X · 参数」。
 *
 * ⚠️ 工具名与入参摘要都是**电脑侧给的**（与已完成卡片的 `toolArgs` 同一个
 * `summarizeToolArgs` 口径）：本端不重新拼、也不从其它字段反推 —— 摘要拿不到时
 * 只报工具名（不编一个「无参数」）。
 */
export function runningToolLabel(tool: { name?: string; args?: string }): string {
  const name = tool.name?.trim() ?? ''
  const args = tool.args?.trim()
  if (!name) return copy.runningToolFallback
  return args ? `${copy.runningToolPrefix} ${name} · ${args}` : `${copy.runningToolPrefix} ${name}`
}

export function runningToolsView(tools: readonly RunningToolDTO[] | undefined): RunningToolsView {
  if (!tools || tools.length === 0) return EMPTY_RUNNING_TOOLS
  const rows = tools.slice(0, RUNNING_TOOLS_MAX).map((tool) => ({
    toolCallId: tool.toolCallId,
    label: runningToolLabel(tool),
  }))
  return { rows, more: tools.length - rows.length }
}

/** 尾部的四种形态：什么都不是 / 思考中 / 正在生成工具调用 / 正在执行工具。 */
export type TailKind = 'none' | 'thinking' | 'tool-progress' | 'running-tools'

export interface TailView {
  kind: TailKind
  /** `thinking` / `tool-progress` 的一句话（`running-tools` 用 `rows`）。 */
  text: string
  rows: readonly RunningToolRow[]
  more: number
}

export const EMPTY_TAIL: TailView = { kind: 'none', text: '', rows: [], more: 0 }

/** 参数累积期的那句话（`toolProgress` 只在**参数累积期**有值，不含参数内容）。 */
export function toolProgressLabel(progress: { name: string; chars: number }): string {
  const name = progress.name.trim()
  const size = progress.chars > 0 ? ` · ${formatChars(progress.chars)} 字符` : ''
  return `${copy.toolProgressPrefix} ${name}${size}…`
}

/**
 * 尾部该显示什么（渲染矩阵的唯一实现）。
 *
 * `text` 与 `rows` 同时存在时由组件决定排版，这里只判「哪一种」。优先级：
 * `runningTools` > `toolProgress` > 「正在思考…」。
 */
export function tailView(runtime: RuntimeDTO): TailView {
  if (!runtime.working || runtime.paused) return EMPTY_TAIL
  const running = runningToolsView(runtime.runningTools)
  if (running.rows.length > 0) {
    return { kind: 'running-tools', text: '', rows: running.rows, more: running.more }
  }
  const progress = runtime.toolProgress
  if (progress && progress.name?.trim()) {
    return { kind: 'tool-progress', text: toolProgressLabel(progress), rows: [], more: 0 }
  }
  return { kind: 'thinking', text: copy.thinking, rows: [], more: 0 }
}

/** 停止按钮是否该出现：`paused` 是「等继续」，对它按「停止」没有意义。 */
export function canStop(runtime: RuntimeDTO): boolean {
  return runtime.working === true && !runtime.paused
}

export type BannerKind = 'error' | 'paused' | 'compacting'

export interface RuntimeBanner {
  kind: BannerKind
  text: string
}

export const EMPTY_BANNERS: readonly RuntimeBanner[] = []

/**
 * 要显示的横条（可同时有多条）。
 *
 * `error` 的文案直接用电脑侧的原文，**不重写**：那边知道具体是什么错（余额、鉴权、
 * provider 限流），本端转述只会丢信息。`error` 何时消失也由电脑侧决定（下一次 send 时清），
 * 本端不自己清 —— 否则会被补推的快照顶回来，红条反复弹。
 */
export function runtimeBanners(runtime: RuntimeDTO): readonly RuntimeBanner[] {
  const banners: RuntimeBanner[] = []
  const error = runtime.error?.trim()
  if (error) banners.push({ kind: 'error', text: error })
  if (runtime.paused) banners.push({ kind: 'paused', text: copy.runtimePaused })
  if (runtime.compacting) banners.push({ kind: 'compacting', text: copy.runtimeCompacting })
  return banners.length > 0 ? banners : EMPTY_BANNERS
}
