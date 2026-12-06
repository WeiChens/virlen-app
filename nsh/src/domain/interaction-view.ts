// 待应答交互的**展示口径**（标题 / 正文 / 按钮 / 拒绝原因 / 终态）—— 纯函数，唯一一份。
//
// 为什么单列：这张表里每一条都对应一个**安全或误导**后果 ——
// 高风险没标出来、终端内确认多给了「暂存」、应答被拒却提示成功……
// 全是静默的（界面看起来正常），只有纯函数能被逐条钉住。
//
// 动作合法性不在这里：那是协议语义，用共享包的 `answerActionError`（两端同一份）。

import type {
  AnswerAction,
  AnswerRejectReason,
  InteractionDTO,
  InteractionOutcome,
} from '../shared/remote/index'
import { copy } from './copy'

/**
 * 卡片要的两样东西：DTO + 「正在提交哪个动作」。
 *
 * 写成结构类型（不是某个 store 的类）：客端的 `InteractionEntry` 与本机模式的条目
 * 都能直接满足它 —— 卡片于是只有一份实现，两边各自提供数据。
 */
export interface InteractionCardEntry {
  dto: InteractionDTO
  answering?: AnswerAction
}

/** 应答时可带的两个限定（与共享包的 `host.interaction.answer` 参数同义）。 */
export interface AnswerOptions {
  /** `action='choose'` 时的选择结果（宽容解析在共享包里）。 */
  value?: unknown
  /** `tier='high'` 的批准必须为 true（电脑侧独立校验，这里先挡一道）。 */
  confirmed?: boolean
}

/** 卡片唯一的出口：应答一次交互，返回是否被接受。 */
export interface InteractionAnswerer {
  answer(
    interactionId: string,
    action: AnswerAction,
    options?: AnswerOptions,
  ): Promise<boolean>
}

/** 卡片的标题行：说清「这是什么」，再补两个限定（高风险 / 不归属会话）。 */
export function interactionHeadline(dto: InteractionDTO): {
  label: string
  high: boolean
  global: boolean
} {
  const label =
    dto.kind === 'choice'
      ? copy.interactionChoice
      : dto.presentation === 'terminal'
        ? copy.interactionTerminal
        : dto.title?.trim() || copy.interactionAuth
  return {
    label,
    // `tier` 只有 low/high 两档，但旧电脑端可能压根不发 —— 只有明确的 'high' 才算高风险
    high: dto.tier === 'high',
    global: dto.sessionId === '',
  }
}

/**
 * 要用户核对的原文本体。
 *
 * 顺序有讲究：`desc`（脚本正文）优先于 `command`，因为那边**已经**是命令本身或比命令更完整；
 * 都没有才退到 `question`（提问型交互被误当授权时，至少能看到问的是什么）。
 */
export function interactionBody(dto: InteractionDTO): string {
  const candidates = [dto.desc, dto.command, dto.question]
  for (const text of candidates) {
    const trimmed = text?.trim()
    if (trimmed) return trimmed
  }
  return copy.interactionNoBody
}

/** 主按钮文案（三种交互各不同：提交 / 原样执行 / 允许）。 */
export function primaryLabel(dto: InteractionDTO): string {
  if (dto.kind === 'choice') return copy.submitChoice
  if (dto.presentation === 'terminal') return copy.runAsIs
  return copy.allow
}

/** 拒绝按钮文案：提问是「取消」，授权是「拒绝」（电脑侧两种都落到 `deny`）。 */
export function denyLabel(dto: InteractionDTO): string {
  return dto.kind === 'choice' ? copy.cancel : copy.deny
}

/**
 * 能不能「暂存」。
 *
 * 终端内确认**没有暂存语义**（命令已就绪等你按回车，没有可暂存的对象）——
 * 共享包的 `answerActionError` 也是这么判的，这里只决定按钮画不画。
 */
export function canShelve(dto: InteractionDTO): boolean {
  return dto.kind === 'authorization' && dto.presentation !== 'terminal'
}

/** 多选时切换一个选项（单选：选中别的会替换，再点自己会取消）。 */
export function toggleChoice(
  selected: readonly string[],
  option: string,
  multi: boolean,
): string[] {
  if (multi) {
    return selected.includes(option)
      ? selected.filter((item) => item !== option)
      : [...selected, option]
  }
  return selected.includes(option) ? [] : [option]
}

/** 至少选了 / 写了点什么才能提交（空回执会让 AI 无从判断用户选了什么）。 */
export function canSubmitChoice(selected: readonly string[], reply: string): boolean {
  return selected.length > 0 || reply.trim() !== ''
}

/** 风险等级的展示文案（不认识的取值照原样显示：不能因为不认识就把风险标记藏起来）。 */
export function riskLabel(risk: string | undefined): string | null {
  const value = risk?.trim()
  if (!value) return null
  switch (value) {
    case 'safe':
      return copy.riskSafe
    case 'install':
      return copy.riskInstall
    case 'dangerous':
      return copy.riskDangerous
    default:
      return value
  }
}

/** 应答被拒原因 → 一句人话（**不弹错误框**：这些都不是故障，是「已经处理过了」）。 */
export function answerNotice(reason: AnswerRejectReason | undefined): string {
  switch (reason) {
    case 'not-found':
      return copy.answerNotFound
    case 'already-settled':
      return copy.answerAlreadySettled
    case 'confirm-required':
      return copy.answerConfirmRequired
    case 'invalid-value':
      return copy.answerInvalidValue
    case 'unsupported-by-host':
      return copy.answerUnsupported
    default:
      return copy.answerUnknown
  }
}

/**
 * 「这张卡怎么没的」 —— 只在两端之一先处理时要说一句。
 *
 * - 电脑侧先答了（`by:'host'`）：必须说「电脑已处理」，否则用户会以为卡片自己坏了；
 * - `expired`：电脑侧已不再挂起（会话被取消），说「已过期」；
 * - 本端自己答的（`by:'mobile'`）：静默（那份操作是用户刚刚做的）。
 */
export function resolvedNotice(
  by: 'host' | 'mobile',
  outcome: InteractionOutcome | undefined,
): string | null {
  if (outcome === 'expired') return copy.interactionExpired
  if (by === 'host') return copy.interactionHostHandled
  return null
}

/** 这颗按钮是不是正在提交（按下的那颗才转圈）。 */
export function isAnswering(answering: AnswerAction | undefined, action: AnswerAction): boolean {
  return answering === action
}
