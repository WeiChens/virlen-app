// 引擎交互（`agent:user-interaction-request`）↔ 卡片：载荷 → `InteractionDTO`，动作 → 回执载荷。
//
// 两个方向都是纯函数，且这是**唯一一份**（`screens/host/interactions.tsx` 只负责摆控件）。
//
// 为什么必须单列并有用例：这里每一格写错都不会报错，只会静默失效 ——
// - 命令审批回的文本不被 `is_approved` 认：用户点了「允许」，命令却没跑；
// - 终端内确认不回 `{"approved":true,"command":…}`：引擎跑的是**旧命令**（用户核对过的那行被丢掉）；
// - `user_choice` 回一句「允许」：模型收到一个不存在的选项。
//
// ⚠️ 分级规则与桌面端 `src/bridge/approval-policy.ts` 是**跨实现镜像**（nsh 不引用 /src）：
// 改一边必须同步另一边，否则同一张卡片在两端要的摩擦等级不同（安全面不能分叉）。

import {
  answerActionError,
  normalizeChoiceAnswer,
  type AnswerAction,
  type AnswerRejectReason,
  type InteractionDTO,
} from '../shared/remote/index'
import type { AnswerOptions } from './interaction-view'
import type { HostInteraction } from '../state/host'

/** 已知权限集合（与桌面端 `approval-policy.ts` 的 `KNOWN_PERMS` 一一对应；漏登记 = 从严）。 */
const KNOWN_PERMS: ReadonlySet<string> = new Set([
  'terminal.normal.execute',
  'terminal.install.execute',
  'terminal.dangerous.execute',
  'script.execute',
  'terminal.background.execute',
  'sandbox.command.execute',
  'sandbox.script.execute',
])

/** 恒判高风险的权限（即使 `risk` 为 safe —— 脚本正文 / 脱壳门禁本身即高危面）。 */
const ALWAYS_HIGH_PERMS: ReadonlySet<string> = new Set([
  'terminal.dangerous.execute',
  'script.execute',
  'sandbox.command.execute',
  'sandbox.script.execute',
])

export interface HostApprovalFacts {
  kind: 'choice' | 'authorization'
  permName?: string
  /** 引擎的风险分类（`safe` / `install` / `dangerous`）。 */
  risk?: string
  /** AI 申请不使用沙盒执行。 */
  sandboxBypass?: boolean
  presentation?: 'modal' | 'terminal'
}

/**
 * 一次交互的分级（照桌面端 `classifyApproval` 的判据逐条落地）。
 *
 * 未知权限一律 `high`：判严的代价是多点一次，判松的代价是一条没核对的命令被放行。
 */
export function classifyHostApproval(facts: HostApprovalFacts): InteractionDTO['tier'] {
  // AI 提问不是安全边界（它自己造不成副作用）
  if (facts.kind === 'choice') return 'low'
  // 终端内确认：只能原样放行，没有编辑余地 —— 值得一次二次确认
  if (facts.presentation === 'terminal') return 'high'
  if (facts.sandboxBypass === true) return 'high'
  if (facts.risk === 'dangerous') return 'high'
  const perm = facts.permName ?? ''
  if (!perm) return 'high'
  if (ALWAYS_HIGH_PERMS.has(perm)) return 'high'
  if (!KNOWN_PERMS.has(perm)) return 'high'
  return 'low'
}

function record(value: unknown): Record<string, unknown> {
  return value && typeof value === 'object' && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {}
}

/** 只有非空字符串才算「有这个字段」：引擎侧可能给 `null` / 数字（不替它纠正，直接当没有）。 */
function text(value: unknown): string | undefined {
  return typeof value === 'string' && value.trim() ? value : undefined
}

function strings(value: unknown): string[] {
  if (!Array.isArray(value)) return []
  return value.filter((item): item is string => typeof item === 'string' && item.trim() !== '')
}

/**
 * 一条引擎交互 → 卡片的 DTO。
 *
 * `createdAt` 恒 0：引擎载荷里没有这个字段，本端也不按它排序（卡片顺序 = 到达顺序）。
 * 不编一个 `Date.now()` —— 那会让「同一份载荷两次转换」得到不同结果，用例没法钉。
 */
export function hostInteractionDTO(item: HostInteraction): InteractionDTO {
  const data = record(item.data)
  const base = {
    interactionId: item.requestId,
    sessionId: item.sessionId,
    createdAt: 0,
  }
  const toolCallId = text(data.toolCallId)

  if (item.type === 'user_choice') {
    return {
      ...base,
      ...(toolCallId ? { toolCallId } : {}),
      kind: 'choice',
      tier: 'low',
      question: text(data.question) ?? '',
      options: strings(data.options),
      // 引擎把模型的非布尔值原样透传（`multi:"yes"`）：按真值判，与桌面端 `!!data.multi` 同口径
      multi: Boolean(data.multi),
      presentation: 'modal',
    }
  }

  const presentation = data.presentation === 'terminal' ? 'terminal' : 'modal'
  const permName = text(data.permName)
  const risk = text(data.risk)
  const title = text(data.title)
  const subTitle = text(data.subTitle)
  const desc = text(data.desc)
  const command = text(data.command)
  const hint = text(data.hint)
  const sandboxBypass = data.sandboxBypass === true
  return {
    ...base,
    ...(toolCallId ? { toolCallId } : {}),
    kind: 'authorization',
    tier: classifyHostApproval({
      kind: 'authorization',
      permName,
      risk,
      sandboxBypass,
      presentation,
    }),
    ...(permName ? { permName } : {}),
    ...(title ? { title } : {}),
    ...(subTitle ? { subTitle } : {}),
    ...(desc ? { desc } : {}),
    ...(command ? { command } : {}),
    ...(hint ? { hint } : {}),
    ...(risk ? { risk } : {}),
    ...(sandboxBypass ? { sandboxBypass: true } : {}),
    presentation,
  }
}

/** 提交被本地闸挡下的原因（取值与共享包的 `AnswerRejectReason` 同名同义，人话在 `answerNotice`）。 */
export type HostAnswerBlocked = AnswerRejectReason

/**
 * 一次点击 → 引擎回执载荷。
 *
 * `blocked` 表示**不发请求**（本地就能判定的三种：动作对不上类型 / 高风险没勾选 / 空回执），
 * 由界面显示同一套人话（`answerNotice`，与客端共用）。
 */
export type HostAnswerPlan = { payload: unknown } | { blocked: HostAnswerBlocked }

export function hostAnswerPlan(
  dto: InteractionDTO,
  action: AnswerAction,
  options: AnswerOptions = {},
): HostAnswerPlan {
  // 动作合法性：协议语义只认共享包那一份（choice 没有 allow、终端内确认没有 shelve）
  const illegal = answerActionError(dto, action)
  if (illegal) return { blocked: illegal }

  if (action === 'shelve') return { payload: { __kind: 'shelved' } }

  if (action === 'choose') {
    const normalized = normalizeChoiceAnswer(options.value)
    // 空回执不能发：引擎那边会变成一条「用户选了什么都没说」的工具结果
    if (!normalized) return { blocked: 'invalid-value' }
    return { payload: { __kind: 'value', value: normalized.content, uiData: normalized.uiData } }
  }

  if (action === 'deny') {
    /*
     * 与桌面端同一条路：UI 的「拒绝」在桥上是 `cancelled`（`commandReject` → reject → `__kind:'cancelled'`）。
     * 不回一句「用户拒绝了」的正文 —— 那会被命令工具当成**普通输出**交给模型（看起来像执行过了）。
     */
    return { payload: { __kind: 'cancelled' } }
  }

  // allow
  if (dto.tier === 'high' && options.confirmed !== true) return { blocked: 'confirm-required' }
  if (dto.presentation === 'terminal') {
    /*
     * 终端内确认必须回命令正文：用户核对（或在电脑上改过）的就是这一行。
     * 只回「批准」会让引擎跑载荷里的旧命令 —— 直接违背这类确认存在的理由。
     */
    const command = (dto.command ?? dto.desc ?? '').trim()
    return { payload: { __kind: 'value', value: JSON.stringify({ approved: true, command }) } }
  }
  return { payload: { __kind: 'value', value: 'approved' } }
}
