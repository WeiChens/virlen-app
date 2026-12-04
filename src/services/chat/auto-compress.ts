/**
 * chat/auto-compress — agent 跑完一轮回复循环后的**上下文自动压缩**。
 *
 * ## 触发时机
 * 「一轮回复循环跑完」= `flow.ts` 里 `sendMessage` / `sendMessageWithGoal` / `resumePausedRun`
 * 三条路径的 `finishWorking(...)` 之后（即引擎已 emit `stream_end`、最后一轮的助手消息与用量都已落地）。
 * 只在这一刻判一次：中途（工具轮次之间）不压 —— 压缩会整体替换消息列表，跑到一半换掉历史
 * 会让引擎手里的那份上下文与界面不一致。
 *
 * ## 判据
 * ① 设置开关 `contextAutoCompress` 打开（默认**关**）；
 * ② 会话 idle（没在跑、没在压缩、没暂停等回答）；
 * ③ 上下文占用达到**设置里的阈值**（`contextAutoCompressThreshold`，百分比，默认 100%，
 *    口径与 token 环同一份：`@/domain/usage/context-occupancy`，不另立一套百分比）；
 * ④ 真的有可压的东西：压缩切片（`最后一条 summary` 起算）至少 2 条 ——
 *    与 Rust `compress_slice` 同一条判据，不到 2 条时引擎直接报「没有可压缩的消息」；
 * ⑤ “压了值得吗” 交给 Rust 预判：压缩后的**理论下限**（system prompt + 工具 schema）
 *    已≥阈值线时不可能降回线以下 → 命令层提前收工、回 `MSG_COMPRESS_SKIPPED`，这里不弹错误条。
 *    预判需要 token 估算，估算只在 Rust 一份（铁律 3），前端不另算。
 * ⑥ “压了白压”吗（**实测**口径）：上一次压缩后仍在线以上 = 这条阈值对当前会话**不可达**
 *    （底噪本身就超线），再压只会得到差不多大的结果 → 跳过；但上下文已涨到
 *    「压一次至少能砍掉一半」（`tokens ≥ 2 × 上次压缩后占用`）时仍要压 —— 否则低阈值下
 *    上下文会一路涨到模型硬限制。
 *
 * ## 压缩方式
 * 用**设置里的默认方式**（`contextCompressMode`）—— 不传 `modeOverride`，
 * 与点 token 环左键的行为完全一致。
 *
 * ## 为什么占用要读库而不是读内存
 * 引擎跑完最后一轮后，`assistant` 消息的 `usage` 可能还没同步进前端内存列表（落库在 Rust 侧，
 * 经事件回写内存是另一条路），而「占用」只认**最新**那条带 `usage` / `uiData.contextTokens` 的消息。
 * 所以优先取库里的尾部窗口（`cmd_get_message_page`，一次 IPC 拿 30 条即可命中），
 * 读不到时才退回内存 —— 宁可漏压一次（下一轮结束再判），也不能误压。
 */
import { sessionRuntimeState, sessionStore, settingsState } from '@/ui/store'
import {
  contextWindowOf,
  isContextOverThreshold,
  normalizeAutoCompressThreshold,
  pickContextTokens,
} from '@/domain/usage/context-occupancy'
import type { ContextInfoDTO } from 'virlen-remote'
import type { Message } from '@/types'
import { getLastSummaryMessageIndex } from '@/types'
import { sessionRepo } from '@/infrastructure/sessionRepo'
import { showToast } from '@/ui/components/shared/Toast'
import { t, tpl } from '@/ui/i18n'
import { track } from '@/utils/telemetry'
import { compressContext } from './flow'
import { isNormalRoundEnd } from './event-handler'
import type { RoundOutcome } from './event-handler'
import { getSessionMessages } from './messages'
import type { ChatServiceEvents } from './types'

/** 尾窗条数：每轮助手消息都带 `usage`，30 条足够命中「最新一条有用量的消息」 */
const CONTEXT_TAIL_WINDOW = 30

/**
 * 还能被压缩掉多少条 —— 与 Rust `compress_slice` **同一条判据**（铁律 1）：
 * 切片从**最后一条 summary** 起算（含它本身，供下一次叠加），所以没有 summary 时就是全部消息。
 *
 * 只有库尾窗（{@link CONTEXT_TAIL_WINDOW} 条）时它是个**下界**，但结论仍正确：
 * 窗口里没有 summary 时实际切片 ≥ 窗口条数，只要 ≥ 2 就不影响结论。
 */
function compressibleCount(messages: readonly Message[]): number {
  const idx = getLastSummaryMessageIndex([...messages])
  return messages.length - (idx >= 0 ? idx : 0)
}

/**
 * 自动压缩的两条判据一次取齐：占用（阈值）+ 可压缩条数。
 *
 * 先说库尾窗（权威，含刚落库的最后一轮用量），读不到退内存。
 * 两条路都拿不到用量时 `tokens` 为 `null` —— 判定方按「未到阈值」处理。
 */
export async function probeContext(
  sessionId: string,
): Promise<{ context: ContextInfoDTO; compressible: number; compressed: number | null }> {
  const windowTokens = contextWindowOf(settingsState.value.contextWindowTokens)
  const page = await sessionRepo.getMessagePage(sessionId, {
    limit: CONTEXT_TAIL_WINDOW,
  })
  const fromDb = pickContextTokens(page.messages)
  return {
    context: {
      tokens: fromDb ?? pickContextTokens(getSessionMessages(sessionId)),
      windowTokens,
    },
    compressible: compressibleCount(page.messages),
    compressed:
      lastCompressedTokensOf(page.messages) ??
      lastCompressedTokensOf(getSessionMessages(sessionId)),
  }
}

/** 会话是否真的闲着（没在跑、没在压缩、没暂停等回答） */
function isSessionIdle(sessionId: string): boolean {
  const rt = sessionRuntimeState.value.sessions[sessionId]
  if (!rt) return true
  return !rt.working && !rt.compacting && !rt.paused
}

/**
 * 上一次压缩**实测**的「压缩后占用」（最后一条 summary 上的 `uiData.contextTokens`）。
 *
 * 只用实测值：前端不另算 token（铁律 3，估算只在 Rust 一份）。历史上没压过 → `null`，
 * 此时「值不值得压」交由 Rust 的**理论下限**预判（见 {@link maybeAutoCompress} ⑤）。
 */
function lastCompressedTokensOf(messages: readonly Message[]): number | null {
  for (let i = messages.length - 1; i >= 0; i--) {
    if (messages[i].role !== 'summary') continue
    const ctx = messages[i].uiData?.contextTokens
    return typeof ctx === 'number' && ctx > 0 ? ctx : null
  }
  return null
}

/**
 * 一轮回复循环跑完后调用：满足全部判据就自动压一次。
 *
 * @param roundEnd 本轮结束的结论（`finishWorking` 的返回值）。**不传 = 当作正常结束** ——
 *   只有「刚跑完一轮」的调用方才有这个结论，省略它只发生在直接调本函数的测试与内部工具里。
 * @returns 是否真的发起了压缩
 */
export async function maybeAutoCompress(
  sessionId: string,
  events?: ChatServiceEvents,
  roundEnd?: RoundOutcome,
): Promise<boolean> {
  if (!settingsState.value.contextAutoCompress) return false
  /*
   * ⓪ 本轮必须**正常跑完**。
   *
   * 报错收场（provider 报错 / 调用失败）与用户手动停止都会走到收尾，且上下文同样早就超了阈值 ——
   * 但此时模型看到的是一条被打断的对话：压缩会把整段历史换成一段摘要，用户下一步的请求
   * 就建在半截历史上（他要的后续结果在被摘掉的正文里）。
   * 报错还有一种更具体的危害：错误可能是「上下文真的超了模型硬限制」引起的，此时先压一次
   * 看起来正好，但把“为什么报错”和“压完再试”两件事搅在一起，用户看到的是两个现象叠加。
   */
  if (roundEnd && !isNormalRoundEnd(roundEnd)) {
    track('chat.context.auto_compress', {
      status: 'round_interrupted',
      errored: roundEnd.errored,
      cancelled: roundEnd.cancelled,
      paused: roundEnd.paused,
    })
    return false
  }
  // 会话必须真正闲着：暂停等回答 / 又开了新一轮都不压（压缩会整体替换消息列表）
  if (!isSessionIdle(sessionId)) return false
  if (!sessionStore.getSession(sessionId)) return false

  const thresholdPercent = normalizeAutoCompressThreshold(
    settingsState.value.contextAutoCompressThreshold,
  )
  const { context, compressible, compressed } = await probeContext(sessionId)
  if (!isContextOverThreshold(context, thresholdPercent)) return false
  // 没有可压的东西（Rust 侧会直接报「至少需要 2 条」）：**发起之前**就要拦住，
  // 否则每到阈值就多一条「压缩失败」错误条（异常情况：一大段单条消息已经把窗口撞满）
  if (compressible < 2) {
    track('chat.context.auto_compress', {
      status: 'nothing_to_compress',
      tokens: context.tokens,
      window_tokens: context.windowTokens,
      threshold: thresholdPercent,
    })
    return false
  }
  // 等 IPC 期间状态可能变了（用户刚好发了下一条）：再核一次，避免和正在跑的 run 抢消息列表
  if (!isSessionIdle(sessionId)) return false

  const line = Math.round((context.windowTokens * thresholdPercent) / 100)
  /**
   * 压了也白压（**实测**口径）：上一次压缩后仍在线以上 —— 说明这条阈值对当前会话
   * 根本不可达（system prompt + 工具说明 + 摘要本身就已经超线），再压只会得到差不多大的结果。
   *
   * 但不永久封死：上下文已经涨到「压一次至少能砍掉一半」（`tokens ≥ 2 × 上次压缩后占用`）时
   * 依然要压 —— 否则低阈值下上下文会一路涨到模型硬限制（代价比多烧一次调用大得多）。
   */
  if (compressed != null && compressed >= line && (context.tokens ?? 0) < compressed * 2) {
    track('chat.context.auto_compress', {
      status: 'no_gain',
      tokens: context.tokens,
      compressed,
      window_tokens: context.windowTokens,
      threshold: thresholdPercent,
    })
    return false
  }

  track('chat.context.auto_compress', {
    tokens: context.tokens,
    window_tokens: context.windowTokens,
    threshold: thresholdPercent,
    mode: settingsState.value.contextCompressMode,
  })
  showToast(
    tpl('上下文已达 $__pct__%，正在自动压缩...', { pct: thresholdPercent }),
    2000,
  )
  // 不传方式 = 沿用设置里的默认压缩方式（与点 token 环左键同一行为）；
  // 传阈值线 = 让 Rust 预判「压了也降不回线以下」时直接收工（不调模型）
  const outcome = await compressContext(sessionId, events, undefined, line)
  if (outcome === 'skipped') {
    // 不是失败，但也不能完全静默：开关开了却一直不见压缩，至少要说一次为什么
    showToast(
      t('压缩后仍会超出阈值，已跳过本次自动压缩（系统提示词与工具说明过大）'),
      3000,
    )
    return false
  }
  return true
}
