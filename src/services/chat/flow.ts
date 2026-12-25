/**
 * chat-service 编排层：发消息、暂停恢复、取消、压缩、建会话。
 * 流程：校验入参 → 落用户消息 → 调引擎 → 事件处理器回写 store。引擎恒为 Rust。
 */
import {
  getSessionRuntime,
  sessionRuntimeState,
  sessionStore,
  updateSessionRuntime,
  dropSessionRuntime,
  dropPendingInteractions,
  agentStore,
  chatState,
} from '@/ui/store'
import { v4 } from '@/utils/uuid'
import type { Agent, Message, MessageContent, Session } from '@/types'
import { DEFAULT_SESSION_PARAMS } from '@/types'
import {
  autoContinueOf,
  defaultAutoContinue,
  normalizeAutoContinue,
} from '@/domain/chat/auto-continue'
import { sessionRepo } from '@/infrastructure/sessionRepo'
import type { CompressMode } from '@/domain/ports'
import { settingsState } from '@/ui/store'
import { tpl } from '@/ui/i18n'
import { toolService } from '@/services/tool-service'
import { assembleAgentPrompt, getDefaultAgent } from '@/services/agent-service'
import { invoke } from '@tauri-apps/api/core'
import {
  describeContent,
  engineKind,
  getCompressEngine,
  getEngine,
  providerTypeOf,
  resolveReasoningEffort,
} from './common'
import { activeTraces, markCancelled, markErrored } from './trace'
import { reportChatError, publishChatError, rejectSessionBusy } from './report-error'
import { isCompressCancelled } from './compress-cancel'
import { isCompressSkipped } from './compress-skip'
import {
  addSessionMessage,
  getSessionMessages,
  replaceSessionMessages,
} from './messages'
import { checkAndRepairMessageList, prepareMessagesForSend } from './repair'
import { createEventHandler, isNormalRoundEnd, finishWorking } from './event-handler'
import type { RoundOutcome } from './event-handler'
import { maybeAutoCompress } from './auto-compress'
import type { ChatServiceEvents } from './types'
import {
  track,
  trackError,
  newTraceId,
  hashText,
  setSessionTrace,
  getSessionTrace,
  clearSessionTrace,
  truncateText,
} from '@/utils/telemetry'
import { sanitizeLoneSurrogates } from '@/utils/text'
import { flushTodoDraft, flushTodoDraftMessages } from '@/services/todo-service'
import { dropTodoDrafts } from '@/ui/store/todoDraftStore'
import { dropQueuedMessages } from '@/ui/store/queuedMessageStore'
import { setRoundBoundaryHandler } from '@/services/rust-engine'
import {
  dispatchQueuedAfterRound,
  takeQueuedMessageForBoundary,
} from './send-queue'

/**
 * 会话是否正在跑 run（并发保护的判据）：手机端是第二个操作源，没有这层会起两个 run 写同一份 messages。
 * 入口到 updateSessionRuntime 之间无 await，检查与占位是原子的。
 */
function isSessionBusy(sessionId: string): boolean {
  return sessionRuntimeState.value.sessions[sessionId]?.working === true
}

/**
 * 会话是否处于活跃执行（区别于忙）：暂停态 working && paused 是已挂起的 run，
 * resumePausedRun 恰在此状态下调用，用 isSessionBusy 会把「继续」拦死。
 */
function isSessionActivelyWorking(sessionId: string): boolean {
  const rt = sessionRuntimeState.value.sessions[sessionId]
  return rt?.working === true && rt.paused !== true
}

/**
 * 正在恢复中的会话（同步防重入闸）。resumePausedRun 与随后的 await 之间有窗口，
 * 重复触发会各拿同一份快照恢复一次（重复 tool 结果 / 交互 handler 被顶替）。
 */
const resumingSessions = new Set<string>()

/**
 * 轮次边界要注入本轮消息列表的全部消息（工具已回复、下一次 LLM 请求尚未发出）。
 * ① 用户已「应用」的清单草稿（逐字落地成 feedback）；② 运行中排队的下一句用户消息（纯文本队首）。
 */
function collectRoundBoundaryMessages(sessionId: string): Message[] {
  return [
    ...flushTodoDraftMessages(sessionId, 'round_boundary'),
    ...takeQueuedMessageForBoundary(sessionId),
  ]
}

/**
 * 轮次边界处理器：落地「AI 回复期间用户已应用」的清单变更 / 排队消息，返回要注入的消息。
 * 注册在此（而非 rust-engine 直接 import）避免循环依赖。
 */
setRoundBoundaryHandler(collectRoundBoundaryMessages)

/**
 * 创建新会话（systemPrompt / Agent 默认值在 Service 层组装，持久化委托 store）。
 */
export async function createSession(
  title: string,
  providerConfigId?: string,
  modelId?: string,
  agent?: Agent,
  workspace?: string,
): Promise<Session> {
  const targetAgent = agent ?? (await getDefaultAgent())

  const id = v4()
  const now = Date.now()

  const realWorkspace = workspace || undefined
  const systemPrompt = await assembleAgentPrompt(targetAgent, realWorkspace)

  const effectiveProvider =
    providerConfigId || targetAgent.defaultModel?.providerConfigId
  const effectiveModel = modelId || targetAgent.defaultModel?.modelId

  const session: Session = {
    id,
    title: title || '新对话',
    messages: [],
    providerConfigId: effectiveProvider,
    modelId: effectiveModel,
    systemPrompt,
    params: { ...DEFAULT_SESSION_PARAMS, ...targetAgent.defaultParams },
    createdAt: now,
    updatedAt: now,
    pinned: false,
    archived: false,
    tags: [],
    agentId: targetAgent.id,
    allowedTools: [...targetAgent.allowTools],
    skills: [...(targetAgent.skills || [])],
    systemPromptManuallyEdited: false,
    workspace: realWorkspace,
    // 会话级自动继续配置（默认：关 / 30 / 默认提示词）——按会话隔离，新会话独立一份
    autoContinue: defaultAutoContinue(),
  }
  sessionStore.saveSession(session)
  track('session.create', {
    agent_id: targetAgent.id,
    provider_type: providerTypeOf(session),
    model_id: session.modelId,
    has_workspace: !!realWorkspace,
    allowed_tools_count: session.allowedTools?.length ?? 0,
    skills_count: session.skills?.length ?? 0,
  })
  return session
}

/**
 * 新对话页（还没有会话行）里攒下的选择落到刚建好的会话上：推理强度 + 自动继续配置。
 *
 * 自动继续用后即复位成默认：新建会话的默认是「关 / 30 / 空串」，而开着自动继续 = AI 可自动回应
 * 并自动批准授权 —— 不能让下一次「新对话」在用户没重新看的情况下沿用。
 */
export function applyNewSessionPendingConfig(session: Session): void {
  const effort = chatState.value.selectReasoningEffort
  sessionStore.updateSession(session.id, {
    autoContinue: normalizeAutoContinue(chatState.value.selectAutoContinue),
    ...(effort
      ? { params: { ...session.params, reasoningEffort: effort } }
      : {}),
  })
  chatState.setValue('selectAutoContinue', defaultAutoContinue())
}

/**
 * 把一条压缩摘要转移到新对话（按值拷贝成新会话第一条消息，不动源会话）。
 * 本路径不产生引擎 run，故不会由 Rust 落库，必须自己显式落库。
 * @returns 新会话 id；源会话 / 摘要不存在时 null
 */
export async function transferSummaryToNewSession(
  sourceSessionId: string,
  summaryMessageId: string,
): Promise<string | null> {
  const source = sessionStore.getSession(sourceSessionId)
  if (!source) return null

  // 尾部窗口可能未加载，先补齐再找
  await sessionStore.ensureMessagesLoaded(sourceSessionId)
  const summary = getSessionMessages(sourceSessionId).find(
    (m) => m.id === summaryMessageId && m.role === 'summary',
  )
  if (!summary) return null

  // 沿用源会话的 Agent（缺省则回退默认 Agent，由 createSession 兜底）
  const agent = source.agentId ? agentStore.getAgent(source.agentId) : undefined

  const session = await createSession(
    source.title,
    source.providerConfigId,
    source.modelId,
    agent,
    source.workspace,
  )

  // 摘要按值拷贝（重新分配 id，避免跨会话复用 id），保留 role / content / uiData / timestamp
  const copy: Message = { ...summary, id: v4(), streaming: false }
  addSessionMessage(session.id, copy)

  // 本路径无 run，必须显式落库
  try {
    await invoke('cmd_replace_session_messages', {
      sessionId: session.id,
      messages: sanitizeLoneSurrogates([copy]),
    })
  } catch (err) {
    console.error('[chat] 转移到新对话落库失败:', err)
    trackError('session.save.error', err, {
      props: { session_id: hashText(session.id), op: 'transfer.persist' },
    })
  }

  track('chat.summary.transfer', {
    from_session_id: hashText(sourceSessionId),
    to_session_id: hashText(session.id),
  })
  return session.id
}

/**
 * 删除会话（唯一入口）：先断流，再删库。顺序必须是取消 run → 清快照 → 删会话，
 * 否则 run 仍在跑的 append 会写出孤儿消息。
 * @returns 实际删除的会话数
 */
export async function deleteSessions(ids: string[]): Promise<number> {
  if (ids.length === 0) return 0
  for (const id of ids) {
    // 对已结束的会话 cancel 是 no-op；宁可多调一次也不能漏
    try {
      await getEngine().cancel(id)
      await getEngine().clearRunSnapshot(id)
    } catch {
      // 非 Tauri 环境 / 引擎无该 run：忽略，删除照常执行
    }
  }
  const count = sessionStore.deleteSessions(ids)
  // 同步丢弃运行时状态与清单草稿，否则它们会永久挂在已不存在的会话 id 上
  dropSessionRuntime(ids)
  dropPendingInteractions(ids)
  dropTodoDrafts(ids)
  dropQueuedMessages(ids)
  return count
}

/**
 * 发送消息：确保 session 存在 → 落用户消息 → 调引擎并处理事件 → 维护运行时状态与 UI 回调。
 */
export async function sendMessage(
  sessionId: string,
  content: MessageContent,
  events?: ChatServiceEvents,
  extraFields?: {
    imageVisionAnalyzeOptimize?: boolean
    imageVisionAnalyzeResult?: string
  },
  options?: { skipUserMessage?: boolean },
): Promise<void> {
  let session = sessionStore.getSession(sessionId)
  if (!session) {
    events?.onError?.(
      sessionId,
      reportChatError(sessionId, '会话不存在', 'guard', {
        props: { phase: 'send', reason: 'no_session' },
      }),
    )
    return
  }

  // 并发保护：同一会话同时只能有一个 run（手机端接入后的必备检查）
  // 拒绝走瞬时通道：这是「重复触发」，不是本轮失败（见 `report-error.ts::rejectSessionBusy`）
  if (isSessionBusy(sessionId)) {
    rejectSessionBusy(sessionId, events, 'guard', {
      phase: 'send',
      reason: 'busy',
    })
    return
  }

  if (!session.modelId || !session.providerConfigId) {
    events?.onError?.(
      sessionId,
      reportChatError(sessionId, '未选择模型', 'guard', {
        props: { phase: 'send', reason: 'no_model' },
      }),
    )
    return
  }

  // 会话时间 = 用户最后一次发言；touchSession 是整对象替换，故重新取引用
  sessionStore.touchSession(sessionId)
  session = sessionStore.getSession(sessionId) ?? session

  // 埋点：开启本轮链路
  const traceId = newTraceId()
  activeTraces.set(sessionId, {
    traceId,
    startTime: Date.now(),
    firstTokenSeen: false,
    errored: false,
    cancelled: false,
    rounds: 0,
    toolCallIds: new Set(),
  })
  setSessionTrace(sessionId, traceId)
  const contentDesc = describeContent(content)
  track('chat.message.send', {
    trace_id: traceId,
    session_id: hashText(sessionId),
    content_type: contentDesc.contentType,
    text: truncateText(contentDesc.text, 16384),
    text_len: contentDesc.textLen,
    image_count: contentDesc.imageCount,
    has_skill: !!(session.skills && session.skills.length),
    use_goal: false,
    enable_tools:
      session.allowedTools === undefined || session.allowedTools.length > 0,
    model_id: session.modelId,
    provider_type: providerTypeOf(session),
  })

  // 服务层负责落用户消息；skipUserMessage 时调用方已提前加过（并做了视觉分析）
  if (!options?.skipUserMessage) {
    const userMessage: Message = {
      id: v4(),
      role: 'user',
      content,
      timestamp: Date.now(),
      ...(extraFields?.imageVisionAnalyzeOptimize !== undefined && {
        imageVisionAnalyzeOptimize: extraFields.imageVisionAnalyzeOptimize,
      }),
      ...(extraFields?.imageVisionAnalyzeResult && {
        imageVisionAnalyzeResult: extraFields.imageVisionAnalyzeResult,
      }),
    }
    addSessionMessage(sessionId, userMessage)
    events?.onMessagesUpdate?.(sessionId)
  }

  const sessionRt = getSessionRuntime(sessionId)
  updateSessionRuntime(sessionId, {
    working: true,
    streamingMessageId: null,
  })
  events?.onWorkingChange?.(sessionId, true)

  const toolInteract = await toolService.createToolHandles(sessionId)

  // 发送前：全量加载历史 + 修复悬空 tool_calls
  const currentMessages = await prepareMessagesForSend(sessionId)
  // 收集引擎入参：消息列表 + reasoningEffort
  const providerCfg = settingsState.value.providers.find(
    (p) => p.id === session.providerConfigId,
  )
  const reasoningEffort = resolveReasoningEffort(session, providerCfg)

  track('engine.send.start', {
    engine: engineKind(),
    trace_id: traceId,
    session_id: hashText(sessionId),
    msg_count: currentMessages.length,
    tool_count: session.allowedTools?.length ?? 0,
    max_tool_rounds: settingsState.value.maxToolRounds,
  })
  try {
    await getEngine().sendMessage({
      maxTokens: settingsState.value.maxTokens,
      session,
      messages: currentMessages,
      reasoningEffort,
      onEvent: createEventHandler(sessionId, sessionRt, events, traceId),
      onUserInteraction: toolInteract.handler,
      maxToolRounds: settingsState.value.maxToolRounds,
      // 轮次边界：工具回复后、下一次 LLM 请求前注入用户已应用的清单变更 / 排队消息
      onRoundBoundary: collectRoundBoundaryMessages,
    })
  } catch (e: any) {
    markErrored(sessionId)
    events?.onError?.(
      sessionId,
      reportChatError(sessionId, e?.message || '错误', 'invoke', {
        traceId,
        props: { phase: 'send' },
      }),
    )
  } finally {
    toolInteract.cleanup()
  }

  await finishRound(sessionId, sessionRt, events, content, traceId)
}
/**
 * 一轮回复循环的收尾：先显式收尾（`finishWorking`），再判是否要自动压缩。
 *
 * ⚠️ 三点都不能省：
 * - **必须 await `finishWorking`**：它是 async，且 `working = false` 写在它**第一个 await 之后** ——
 *   不等它回来就判自动压缩，`isSessionIdle()` 会读到本轮还活着的 `working = true`，永远不触发。
 *   （真实踩过的 bug：开关开了、占用早就超 100%，就是不见压缩。）
 * - **只认「正常跑完」的一轮**：报错收场与用户手动停止同样满足「上下文超阈值」，但模型看到的
 *   是一条被打断的对话 —— 此时压一次，用户下一步的请求就建在半截历史上。结论由
 *   `finishWorking` 返回（它必须在删掉链路上下文之前把它取出来）。
 * - **拿不到结论就不压**：`finishWorking` 抛错时（`getRunSnapshot` 失败）本轮到底怎么结束的未知，
 *   按「不正常」处理 —— 与本模块「宁可漏压一次，不能误压」同一取舍，下一轮结束会补上。
 * 三处调用点（发送 / 恢复 / 迭代）共用这一份，避免各写一遍走叉。
 */
async function autoCompressAfterRound(
  sessionId: string,
  events?: ChatServiceEvents,
  roundEnd?: RoundOutcome,
): Promise<void> {
  try {
    await maybeAutoCompress(sessionId, events, roundEnd)
  } catch (err) {
    // 自动压缩是旁路能力：失败不能反过来影响本轮已完成的回复 ——
    // 但**不能静默**：用户已经看到「上下文已满，正在自动压缩...」，没有下文等于卡死在半路。
    // 走到这里的是判据阶段（读占用 / 落库前置）的意外失败，压缩本身的自捕在 compressContext。
    const display = reportChatError(sessionId, err, 'compress', {
      props: { status: 'auto_fail' },
    })
    publishChatError(sessionId, tpl('压缩失败：$__err__', { err: display }))
  }
}

/**
 * 收尾 + 自动压缩（三处调用点共用）。
 *
 * `finishWorking` 报错时**不压也不要抛**：它已经把 `working` 置回 false 之后才可能抛
 *（标题生成那段内部已自捕，实际只在 `getRunSnapshot` 失败时发生），此时本轮到底
 * 是跑完还是被打断无从得知 —— 按「不正常结束」处理（见 `autoCompressAfterRound`）。
 */
async function finishRound(
  sessionId: string,
  sessionRt: ReturnType<typeof getSessionRuntime>,
  events: ChatServiceEvents | undefined,
  content: MessageContent | undefined,
  traceId: string | undefined,
): Promise<void> {
  let outcome: RoundOutcome
  try {
    outcome = await finishWorking(sessionId, sessionRt, events, content, traceId)
  } catch (err) {
    console.warn('[chat] 收尾失败（本轮不判自动压缩）:', err)
    return
  }
  if (!isNormalRoundEnd(outcome)) return
  await autoCompressAfterRound(sessionId, events, outcome)
  /*
   * 本轮正常跑完才续发排队消息（与自动压缩同一判据）：取消 / 报错 / 暂停的半截轮次不自动续发，
   * 队列留给用户自己决定（与 TUI `take_next_queued` 的「回合结束逐条出队」同口径）。
   * 不 await：派发出去的 doSend 自己会走到下一轮 finishRound，await 会把 promise 链无限嵌套。
   */
  dispatchQueuedAfterRound(sessionId)
}

/**
 * 恢复被暂停的 tool run（唯一恢复入口）。拆成薄封装只是为了让防重入在任何 await 之前生效。
 */
export async function resumePausedRun(
  sessionId: string,
  events?: ChatServiceEvents,
): Promise<void> {
  if (resumingSessions.has(sessionId)) {
    rejectSessionBusy(sessionId, events, 'resume', { reason: 'reentrant' })
    return
  }
  resumingSessions.add(sessionId)
  try {
    await resumePausedRunImpl(sessionId, events)
  } finally {
    resumingSessions.delete(sessionId)
  }
}

/** resumePausedRun 的实现（不自带防重入） */
async function resumePausedRunImpl(
  sessionId: string,
  events?: ChatServiceEvents,
): Promise<void> {
  const session = sessionStore.getSession(sessionId)
  if (!session) {
    events?.onError?.(
      sessionId,
      reportChatError(sessionId, '会话不存在', 'resume', {
        props: { reason: 'no_session' },
      }),
    )
    return
  }

  // 用「活跃执行」而非 isSessionBusy：暂停态的 working 仍为 true，但正是本函数的合法入口
  if (isSessionActivelyWorking(sessionId)) {
    rejectSessionBusy(sessionId, events, 'resume', { reason: 'working' })
    return
  }

  const snapshot = await getEngine().getRunSnapshot(sessionId)
  if (!snapshot) {
    events?.onError?.(
      sessionId,
      reportChatError(sessionId, '没有可恢复的暂停任务', 'resume', {
        props: { reason: 'no_snapshot' },
      }),
    )
    return
  }

  const sessionRt = getSessionRuntime(sessionId)
  // 立即清除暂停标记，UI 会立刻隐藏 paused banner
  updateSessionRuntime(sessionId, {
    paused: false,
    working: true,
    streamingMessageId: null,
  })
  events?.onWorkingChange?.(sessionId, true)

  const toolInteract = await toolService.createToolHandles(sessionId)

  // 恢复时不传整份历史：引擎以本地库为权威读回，省掉 O(历史) 的 IPC 开销
  const currentMessages: Message[] = []
  // 埋点用的消息条数：取内存条数（暂停发生在一次完整 run 内，此前已全量加载）
  const messageCount = sessionStore.getSession(sessionId)?.messages.length ?? 0
  const providerCfg = settingsState.value.providers.find(
    (p) => p.id === session.providerConfigId,
  )
  const reasoningEffort = resolveReasoningEffort(session, providerCfg)

  // 埋点：恢复暂停任务
  const traceId = newTraceId()
  activeTraces.set(sessionId, {
    traceId,
    startTime: Date.now(),
    firstTokenSeen: false,
    errored: false,
    cancelled: false,
    rounds: 0,
    toolCallIds: new Set(),
  })
  setSessionTrace(sessionId, traceId)
  track('chat.stream.resume', {
    trace_id: traceId,
    round: snapshot.round,
    resumed_steps: snapshot.steps.filter((s) => s.status !== 'completed')
      .length,
  })
  track('engine.send.start', {
    engine: engineKind(),
    trace_id: traceId,
    session_id: hashText(sessionId),
    msg_count: messageCount,
    resumed: true,
  })

  try {
    await getEngine().sendMessage({
      maxTokens: settingsState.value.maxTokens,
      resumeFromSnapshot: snapshot,

      session,
      messages: currentMessages,
      reasoningEffort,
      onEvent: createEventHandler(sessionId, sessionRt, events, traceId),
      onUserInteraction: toolInteract.handler,
      maxToolRounds: settingsState.value.maxToolRounds,
      // 恢复后同样从轮次边界注入（草稿 / 排队消息可能是暂停期间用户追加的）
      onRoundBoundary: collectRoundBoundaryMessages,
    })
  } catch (e: any) {
    markErrored(sessionId)
    events?.onError?.(
      sessionId,
      reportChatError(sessionId, e?.message || '错误', 'invoke', {
        traceId,
        props: { phase: 'resume' },
      }),
    )
  } finally {
    toolInteract.cleanup()
  }

  // 恢复后若无待执行的工具步骤，主动清快照，避免 finishWorking 误判为暂停
  const remainingSnapshot = await getEngine().getRunSnapshot(sessionId)
  if (
    remainingSnapshot &&
    remainingSnapshot.steps.every((s) => s && s.status === 'completed')
  ) {
    await getEngine().clearRunSnapshot(sessionId)
  }

  // 传 traceId，保证 engine.finish 事件被记录且链路上下文被回收
  await finishRound(sessionId, sessionRt, events, undefined, traceId)
}

/**
 * 自动继续「会话配置改动后的自动续跑」：该会话上一轮正常停在停止点、且会话级自动继续开着时，
 * 立刻让引擎按**该会话当前的配置**重新裁决一次（判 continue 就注入「继续」接着跑；
 * 仍非 continue 就安静地再停下）。
 *
 * 为什么需要它（2026-12-23 用户报）：引擎只在**停止点**现读会话级配置。会话停下来之后
 * 在浮层里改结束条件提示词 / 最多次数 / 开关 → 没有下一个停止点 → 「设了却没继续」。
 *
 * 准入（前端预检只是省一次 IPC，权威闸在 Rust `AgentEngine::retry_from_stop_point`）：
 * - 该会话的 `autoContinue.enabled === true`（会话级；关了就别偷偷续跑）；
 * - 会话空闲（不在跑 / 不在恢复中 / 不在压缩）；有 run 快照 = 挂在未执行的工具步骤上，
 *   那是「继续执行」而不是「停止点重判」。
 */
export async function retryAutoContinueAfterSettingsChange(
  sessionId: string,
  events?: ChatServiceEvents,
): Promise<void> {
  if (!sessionStore.getSession(sessionId)) return
  // 会话元数据落库是 800ms 合并窗口；引擎重判 / 每个停止点**现读会话行** → 先把最新写入发出去
  // （关开关也要立刻落库：正在跑的 run 下一个停止点才现读得到「关了」，不等 800ms）
  await sessionRepo.flushPending()
  // await 期间用户可能又改了配置：以最新会话为准
  const session = sessionStore.getSession(sessionId)
  if (!session) return
  const auto = autoContinueOf(session)
  if (!auto.enabled) return
  if (isSessionBusy(sessionId) || resumingSessions.has(sessionId)) return
  if (!session.modelId || !session.providerConfigId) return
  const rt0 = sessionRuntimeState.value.sessions[sessionId]
  if (rt0?.paused || rt0?.compacting) return
  if (await getEngine().getRunSnapshot(sessionId)) return
  // 查 run 快照又 await 了一次：重新取最新会话（开关可能刚被关掉）
  const latest = sessionStore.getSession(sessionId) ?? session
  const latestAuto = autoContinueOf(latest)
  if (!latestAuto.enabled) return

  const sessionRt = getSessionRuntime(sessionId)
  updateSessionRuntime(sessionId, {
    working: true,
    streamingMessageId: null,
  })
  events?.onWorkingChange?.(sessionId, true)

  const traceId = newTraceId()
  activeTraces.set(sessionId, {
    traceId,
    startTime: Date.now(),
    firstTokenSeen: false,
    errored: false,
    cancelled: false,
    rounds: 0,
    toolCallIds: new Set(),
  })
  setSessionTrace(sessionId, traceId)
  track('chat.auto_continue.retry', {
    trace_id: traceId,
    session_id: hashText(sessionId),
    stop_prompt_len: latestAuto.stopPrompt.length,
    max_rounds: latestAuto.maxRounds,
  })

  const toolInteract = await toolService.createToolHandles(sessionId)
  const providerCfg = settingsState.value.providers.find(
    (p) => p.id === latest.providerConfigId,
  )
  const reasoningEffort = resolveReasoningEffort(latest, providerCfg)

  let ran = false
  try {
    ran = await getEngine().retryFromStopPoint({
      maxTokens: settingsState.value.maxTokens,
      session: latest,
      // 历史以库为准（引擎自己读回，见 `retry_from_stop_point` 的 `reload_model_context`）
      messages: [],
      reasoningEffort,
      onEvent: createEventHandler(sessionId, sessionRt, events, traceId),
      onUserInteraction: toolInteract.handler,
      maxToolRounds: settingsState.value.maxToolRounds,
      onRoundBoundary: collectRoundBoundaryMessages,
    })
  } catch (e: any) {
    /*
     * 兜底分支：`rustEngine` 自己吞异常（走 `onEvent('error')`），实际到不了这里。
     * 真到了也只能当「没真的重判」—— `ran` 保持 false → 走下面的安静摆下（不发托盘通知、
     * 不排 git 刷新），错误本身由 `onError` 上条（`markErrored` 无用：那条 trace 紧接就被删）。
     */
    events?.onError?.(
      sessionId,
      reportChatError(sessionId, e?.message || '错误', 'invoke', {
        traceId,
        props: { phase: 'retry' },
      }),
    )
  } finally {
    toolInteract.cleanup()
  }

  if (!ran) {
    /*
     * 引擎没真的重判（没停在停止点 / 开关未开 / 并发闸忙）：**不走 `finishRound`** ——
     * 那会发「AI 回复完成」托盘通知、排 git 刷新、判自动压缩，看起来像真跑了一轮。
     * 这里只把本轮临时点亮的运行时状态安静收回。
     */
    activeTraces.delete(sessionId)
    clearSessionTrace(sessionId)
    updateSessionRuntime(sessionId, {
      working: false,
      streamingMessageId: null,
      toolProgress: null,
    })
    events?.onWorkingChange?.(sessionId, false)
    return
  }
  await finishRound(sessionId, sessionRt, events, undefined, traceId)
}

/**
 * 发送带迭代目标的消息：引擎每轮 tool 执行后自动验证 goal，未达标则注入反馈重试，
 * 直到达标或超出 maxIterations。
 */
export async function sendMessageWithGoal(
  sessionId: string,
  content: MessageContent,
  goal: string,
  events?: ChatServiceEvents,
  options?: {
    maxIterations?: number
    imageVisionAnalyzeOptimize?: boolean
    imageVisionAnalyzeResult?: string
    /** 跳过用户消息创建（调用方已提前添加） */
    skipUserMessage?: boolean
  },
): Promise<void> {
  let session = sessionStore.getSession(sessionId)
  if (!session) {
    events?.onError?.(
      sessionId,
      reportChatError(sessionId, '会话不存在', 'goal', {
        props: { reason: 'no_session' },
      }),
    )
    return
  }

  // 并发保护：与 sendMessage 同一判据
  if (isSessionBusy(sessionId)) {
    rejectSessionBusy(sessionId, events, 'goal', {
      phase: 'goal',
      reason: 'busy',
    })
    return
  }

  if (!session.modelId || !session.providerConfigId) {
    events?.onError?.(
      sessionId,
      reportChatError(sessionId, '未选择模型', 'goal', {
        props: { reason: 'no_model' },
      }),
    )
    return
  }

  // 会话时间刷新：迭代模式也是「用户发出一条消息」，务必刷一次
  sessionStore.touchSession(sessionId)
  session = sessionStore.getSession(sessionId) ?? session

  // 埋点：开启本轮链路（迭代模式）
  const traceId = newTraceId()
  activeTraces.set(sessionId, {
    traceId,
    startTime: Date.now(),
    firstTokenSeen: false,
    errored: false,
    cancelled: false,
    rounds: 0,
    toolCallIds: new Set(),
  })
  setSessionTrace(sessionId, traceId)
  const goalDesc = describeContent(content)
  track('chat.message.send', {
    trace_id: traceId,
    session_id: hashText(sessionId),
    content_type: goalDesc.contentType,
    text: truncateText(goalDesc.text, 16384),
    text_len: goalDesc.textLen,
    image_count: goalDesc.imageCount,
    has_skill: !!(session.skills && session.skills.length),
    use_goal: true,
    enable_tools:
      session.allowedTools === undefined || session.allowedTools.length > 0,
    model_id: session.modelId,
    provider_type: providerTypeOf(session),
    goal,
  })

  // 创建用户消息（除非调用方已提前添加）
  if (!options?.skipUserMessage) {
    const userMessage: Message = {
      id: v4(),
      role: 'user',
      content,
      timestamp: Date.now(),
      ...(options?.imageVisionAnalyzeOptimize !== undefined && {
        imageVisionAnalyzeOptimize: options.imageVisionAnalyzeOptimize,
      }),
      ...(options?.imageVisionAnalyzeResult && {
        imageVisionAnalyzeResult: options.imageVisionAnalyzeResult,
      }),
    }
    addSessionMessage(sessionId, userMessage)
    events?.onMessagesUpdate?.(sessionId)
  }

  const sessionRt = getSessionRuntime(sessionId)
  updateSessionRuntime(sessionId, {
    working: true,
    streamingMessageId: null,
  })
  events?.onWorkingChange?.(sessionId, true)

  const toolInteract = await toolService.createToolHandles(sessionId)

  // 发送前：全量加载历史 + 修复悬空 tool_calls
  const currentMessages = await prepareMessagesForSend(sessionId)
  const providerCfg = settingsState.value.providers.find(
    (p) => p.id === session.providerConfigId,
  )
  const reasoningEffort = resolveReasoningEffort(session, providerCfg)

  track('engine.send.start', {
    engine: engineKind(),
    trace_id: traceId,
    session_id: hashText(sessionId),
    msg_count: currentMessages.length,
    tool_count: session.allowedTools?.length ?? 0,
    max_tool_rounds: settingsState.value.maxToolRounds,
    iteration_goal: goal,
  })
  try {
    await getEngine().sendMessage({
      maxTokens: settingsState.value.maxTokens,
      session,
      messages: currentMessages,
      reasoningEffort,
      iterationGoal: goal,
      maxIterations: options?.maxIterations ?? 5,
      onEvent: createEventHandler(sessionId, sessionRt, events, traceId),
      onUserInteraction: toolInteract.handler,
      maxToolRounds: settingsState.value.maxToolRounds,
      // 迭代模式：Verifier 反馈与工具轮次同样存在边界，同一时机注入
      onRoundBoundary: collectRoundBoundaryMessages,
    })
  } catch (e: any) {
    markErrored(sessionId)
    events?.onError?.(
      sessionId,
      reportChatError(sessionId, e?.message || '错误', 'invoke', {
        traceId,
        props: { phase: 'goal' },
      }),
    )
  } finally {
    toolInteract.cleanup()
  }

  // 迭代模式同样算「一轮回复循环跑完」→ 同一个收尾入口
  await finishRound(sessionId, sessionRt, events, content, traceId)
}

/** 取消当前正在处理的请求（非暂停状态） */
export async function cancelMessage(sessionId: string): Promise<void> {
  if (sessionId) {
    track('chat.cancel', {
      trace_id: activeTraces.get(sessionId)?.traceId,
      phase: 'streaming',
    })
    /*
     * 先置标记再下发取消。
     *
     * ⚠️ 顺序不能反：引擎那边「流式中取消」是**正常返回**（保留已收的部分正文，
     * `llm_round.rs` 的取消分支），循环 `completed = true` → 照样 emit `stream_end`。
     * 所以前端光看事件流分不出「跑完了」与「被用户停了」，只能靠这个标记 ——
     * 而它必须在 `await` 之前落下，否则收尾可能先读到未标记的状态。
     */
    markCancelled(sessionId)
    await getEngine().cancel(sessionId)
    // 用户点「停止」= 本轮结束：落地清单草稿
    flushTodoDraft(sessionId, 'cancel')
  }
}

/**
 * 取消暂停态的 tool run：给未完成 step 注入空 tool_result（cancelled）并清快照。
 *
 * ⚠️ **解锁（`working=false`）写在函数末尾，调用方不得自己手写**：取消要落 N 条 tool 结果 +
 * 清快照 + 下发取消，而 `agent_cancel` 并不删引擎闸的 token（它只置取消位）—— 早一步把前端
 * `working` 置 false，紧接者的发送就会通过前端锁、然后在引擎闸那里拿到「该会话正在回复中」。
 */
export async function cancelPausedRun(sessionId: string): Promise<void> {
  const snapshot = await getEngine().getRunSnapshot(sessionId)
  if (snapshot) {
    for (const step of snapshot.steps) {
      if (step.status !== 'completed') {
        const toolResultMessage: Message = {
          id: v4(),
          role: 'tool',
          content: 'cancelled',
          toolCallId: step.toolCallId,
          timestamp: Date.now(),
        }
        addSessionMessage(sessionId, toolResultMessage)
      }
    }
    await getEngine().clearRunSnapshot(sessionId)
    await getEngine().cancel(sessionId)
    // 暂停态下用户主动取消：同样视为本轮结束
    flushTodoDraft(sessionId, 'cancel')
  } else {
    await getEngine().cancel(sessionId)
  }
  // 收尾：本轮真正结束（快照已清、取消已下发）后才把会话置回空闲
  updateSessionRuntime(sessionId, {
    working: false,
    paused: false,
    streamingMessageId: null,
    toolProgress: null,
  })
}

export async function getRunSnapshot(sessionId: string) {
  return await getEngine().getRunSnapshot(sessionId)
}

/**
 * 压缩会话上下文。
 *
 * 失败必须**留痕到错误条**：压缩是旁路能力，没有 run 级 `error` 事件，之前失败只弹 2 秒 toast ——
 * 用户看到「正在压缩…」然后界面自己停了，既不知道失败也不知道为什么（2026-12 用户报）。
 * 现在与 run 失败同一条出口：`reportChatError` 给文案 + 埋点，`publishChatError` 落到错误条。
 *
 * 但**用户主动取消不是失败**（`cancelCompress` 下文）：它不写错误条 —— 那张条会留在
 * `sessionRuntime.error` 里跨会话长存，切回会话还在说「压缩失败」。调用方靠返回值分流提示。
 *
 * @param modeOverride 本次压缩方式（token 环右键菜单）；不传则用设置。
 * @param thresholdTokens 自动压缩的**阈值线**（token = 窗口 × 阈值百分比，仅自动压缩传）。
 *        Rust 侧据此预判「压缩后的理论下限已超线」→ 直接回「收益不足」而非白烧一次 AI 调用；
 *        手动压缩不传：用户明确按下的动作不替他判断有没有用。
 * @returns `done` = 拿到并应用了摘要（Rust 侧已完成落库）·
 *          `cancelled` = 用户取消（调用方给瞬时提示即可）·
 *          `skipped` = 收益不足、Rust 侧提前收工（无 AI 调用，调用方给一次轻提示）·
 *          `failed` = 失败（含落库失败；错误条已写）
 */
export type CompressOutcome = 'done' | 'cancelled' | 'skipped' | 'failed'

export async function compressContext(
  sessionId: string,
  events?: ChatServiceEvents,
  modeOverride?: CompressMode,
  thresholdTokens?: number,
): Promise<CompressOutcome> {
  // 压缩方式：调用方指定优先，否则用设置。提到 try 外：失败那一支要把方式记进埋点
  const mode = modeOverride ?? settingsState.value.contextCompressMode ?? 'ai'
  try {
    sessionRuntimeState.setCompacting(sessionId, true)
    const session = sessionStore.getSession(sessionId)
    if (!session) throw new Error('会话不存在')
    // 压缩需基于完整历史，先补齐分页未加载的部分
    await sessionStore.ensureAllMessagesLoaded(sessionId)
    // 工具协议自愈：悬空 tool_calls（工具被中断、占位还没落库就点了压缩）会让摘要请求直接
    // 400 `insufficient tool messages following tool_calls message`。规则与发送前同一套，
    // 顺手把内存与库改成一致（否则界面那张工具卡会一直停在「运行中」）。
    // 暂停态例外：悬空调用是待执行的，补占位会让恢复时丢掉它。
    if (!sessionRuntimeState.value.sessions[sessionId]?.paused) {
      checkAndRepairMessageList(sessionId, false, 'send')
    }
    const allMessages = getSessionMessages(sessionId)
    const beforeCount = allMessages.length
    const beforeTokens = allMessages.reduce(
      (sum, m) =>
        sum +
        (typeof m.content === 'string'
          ? m.content.length
          : JSON.stringify(m.content).length),
      0,
    )
    const compressStart = Date.now()
    // 压缩由 Rust 命令完成（`cmd_compress_context` → core `agent::compress`）：算法、记账与
    // 落库（整批替换 + 遮罩，`compress::persist_result`）都在那一次调用里 —— 成功返回即已入库，
    // 这里只把结果应用到内存 store（落库失败会以 Err 返回，同样走下面的 catch 出口）。
    const result = await getCompressEngine().compressContext(
      session,
      allMessages,
      mode,
      thresholdTokens,
    )
    // 兜底：孤立代理经 serde_json 会报 unexpected end of hex escape，先清洗
    const safeMessages = sanitizeLoneSurrogates(result.messages)
    replaceSessionMessages(sessionId, safeMessages)
    // 通知 UI 重新同步消息列表（含分页补齐的历史 + 新的 summary 消息）
    events?.onMessagesUpdate?.(sessionId)
    track('chat.context.compress', {
      mode,
      before_msg_count: beforeCount,
      after_msg_count: result.messages.length,
      before_tokens_est: beforeTokens,
      duration_ms: Date.now() - compressStart,
      status: 'success',
    })
    return 'done'
  } catch (e: any) {
    const raw = typeof e === 'string' ? e : e?.message || String(e ?? '')
    if (isCompressSkipped(raw)) {
      /*
       * 收益不足（自动压缩的前置判断）：命令层根本没调模型，不是失败 ——
       * 不写错误条、不算失败率，让调用方决定要不要轻轻提示一句。
       */
      track('chat.context.compress', { mode, status: 'skipped' })
      return 'skipped'
    }
    if (isCompressCancelled(raw)) {
      /*
       * 用户主动取消：只留埋点（与 success / fail 同一事件名，漏斗侧能看出「开了又停」），
       * 不写错误条、不算失败率 —— 取消本来就是用户想要的。
       */
      track('chat.context.compress', { mode, status: 'cancelled' })
      return 'cancelled'
    }
    // 展示 + 错误命中走同一条出口（source=compress）：压缩失败比 run 失败更容易被当成「没反应」
    const display = reportChatError(sessionId, e, 'compress', {
      props: { status: 'fail', mode },
    })
    // 与成功那一支的 `chat.context.compress`（status=success）配对：漏斗侧仍要能算失败率
    trackError('chat.context.compress', e, {
      traceId: getSessionTrace(sessionId),
      props: { status: 'fail', session_id: hashText(sessionId) },
    })
    publishChatError(sessionId, tpl('压缩失败：$__err__', { err: display }))
    return 'failed'
  } finally {
    sessionRuntimeState.setCompacting(sessionId, false)
  }
}

/**
 * 取消正在进行的上下文压缩（token 环点击 / 手机端「停止」）。没有在跑的压缩时是 no-op。
 *
 * 真正的取消在 Rust：`cmd_cancel_compress` 置位压缩自己的令牌，AI 摘要那次 provider 请求
 * 随即返回（`select!`）；前端只负责下发 —— **不在这里复位 `compacting`**，那个状态由
 * `compressContext` 的 `finally` 统一收，提前写会出现「已空闲但压缩还在跑」的窗口。
 */
export async function cancelCompress(sessionId: string): Promise<void> {
  if (!sessionId) return
  track('chat.context.compress.cancel', { session_id: hashText(sessionId) })
  await getEngine().cancelCompress(sessionId)
}
