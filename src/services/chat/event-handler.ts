/**
 * Agent 事件处理器 + 收尾逻辑。
 *
 * ⚠️ AgentEventType 契约在 service 层的唯一落点：新增 / 改名事件类型时三处同步（TS 类型 → Rust emit → 本文件）。
 */
import {
  chatState,
  getSessionRuntime,
  sessionStore,
  updateSessionRuntime,
} from '@/ui/store'
import { settingsState } from '@/ui/store'
import type { AgentEventCallback, Message, MessageContent } from '@/types'
import { messageHasVisibleContent } from '@/utils/messageContent'
import { extractText, getEngine, providerTypeOf } from './common'
import { reportChatError, rejectSessionBusy } from './report-error'
import { isSessionBusyMessage } from './busy'
import { activeTraces, markErrored } from './trace'
import {
  addSessionMessage,
  getSessionMessage,
  getSessionMessages,
  persistMessagesIfNeeded,
  setAgentElapsedMs,
  updateSessionMessage,
} from './messages'
import type { ChatServiceEvents } from './types'
import { trayNotifyCompleted } from '@/services/tray-service'
import { notifyWorkspaceActivity } from '@/services/git-service'
import { flushTodoDraft } from '@/services/todo-service'
import { presentedOf, revealPresented } from '@/services/present-service'
import { t } from '@/ui/i18n'
import {
  track,
  trackPerf,
  hashText,
  truncateText,
  clearSessionTrace,
} from '@/utils/telemetry'

/** 创建通用事件处理器 */
export function createEventHandler(
  sessionId: string,
  sessionRt: ReturnType<typeof getSessionRuntime>,
  events?: ChatServiceEvents,
  traceId?: string,
): AgentEventCallback {
  /**
   * 本轮已产出的正文长度 —— 只服务于报错埋点的 `partial_len`。
   * 以前每帧把整段正文拼进 `sessionRuntime.pendingContent`（全仓没有任何消费方），
   * 一条 28KB 的回复 × 60 帧/秒 ≈ 1.7MB/s 的无用拷贝；现在只数长度。
   */
  let producedChars = 0
  return (event) => {
    // 重试提示的生命周期：只有 `retrying` 会点亮它，**任何其它事件**都说明这次重试已经过了
    // （拿到响应 / 又失败成 error / 整轮结束）——立刻清掉，避免停在「正在重试」上误导用户。
    if (event.type !== 'retrying' && sessionRt.retrying) {
      updateSessionRuntime(sessionId, { retrying: null })
    }
    switch (event.type) {
      case 'assistant_message_created': {
        // engine 创建了 assistant 消息，需要持久化
        if (event.data?.message) {
          const trMsg = activeTraces.get(sessionId)
          // 只把 LLM 产出的 assistant 消息计为一次轮次：迭代反馈与失败报告无 streaming 标记，不计入
          if (
            trMsg &&
            event.data.message.role === 'assistant' &&
            event.data.message.streaming
          ) {
            trMsg.rounds += 1
          }
          addSessionMessage(sessionId, event.data.message)
          // 记录「正在生成的那条消息」（定稿补丁会清掉）。
          // 手机 bridge 的流式通道已直接读 store 里 streaming===true 的消息，这里保持语义正确即可。
          if (event.data.message.role === 'assistant' && event.data.message.streaming) {
            updateSessionRuntime(sessionId, { streamingMessageId: event.data.message.id })
          }
          events?.onMessagesUpdate?.(sessionId)
        }
        break
      }

      case 'assistant_message_updated': {
        // engine 更新了 assistant 消息内容（流式增量 / 结束标记）
        const patch = event.data?.patch
        if (event.data?.messageId && patch) {
          // 首 token 埋点：正文增量首次到达的时刻。GUI 已不再收 `stream_event`
          //（`commands/agent.rs::TauriEventSink` 直接丢弃），埋点就落在这唯一的出口上。
          if (typeof patch.contentDelta === 'string' && patch.contentDelta) {
            producedChars += patch.contentDelta.length
            const tr = activeTraces.get(sessionId)
            if (tr && !tr.firstTokenSeen && traceId) {
              tr.firstTokenSeen = true
              const sess = sessionStore.getSession(sessionId)
              track('chat.stream.first_token', {
                trace_id: traceId,
                first_token_ms: Date.now() - tr.startTime,
                model_id: sess?.modelId,
                provider_type: sess ? providerTypeOf(sess) : undefined,
              })
            }
          }
          updateSessionMessage(
            sessionId,
            event.data.messageId,
            resolveAssistantPatch(
              sessionId,
              event.data.messageId,
              patch,
            ),
          )
          // 定稿补丁（streaming:false）→ 该条不再生成中
          if (patch.streaming === false) {
            updateSessionRuntime(sessionId, { streamingMessageId: null })
          }
          events?.onMessagesUpdate?.(sessionId)
        }
        break
      }

      case 'tool_result_created':
        // engine 创建了 tool_result 消息，需要持久化
        if (event.data?.message) {
          addSessionMessage(sessionId, event.data.message)
          events?.onMessagesUpdate?.(sessionId)
          // `present`：交付文件 / 网址摊到右侧面板 —— 落进**这条结果所属会话**的那一桶
          //（`sessionId` 必须带上）。以前按「当前会话」一刀切：用户正看着别的会话 / 新对话页时
          // 交付就被静悄悄丢了。现在标签进它自己那一桶，侧栏徠标会亮，切回去就是打开着的样子
          //（口径见 `services/present-service`）
          revealPresented({ ...presentedOf(event.data.message), sessionId })
        }
        // 这次工具可能改了工作区文件 → 排期一次 git 状态刷新（防抖在 git-service）
        scheduleGitRefresh(sessionId)
        break

      case 'vision_image_created':
        /*
         * 工具把图片交给模型（`role='vision_image'`，见 Rust `vision/image_send.rs`）：
         * 界面不渲染它（`rows.ts` 跳过），但必须进内存 —— 下一次发送的 `options.messages`
         * 就是这份列表，缺了它图片就只存于库里、模型下一轮看不到。
         */
        if (event.data?.message) {
          addSessionMessage(sessionId, event.data.message)
          events?.onMessagesUpdate?.(sessionId)
        }
        break

      case 'tool_progress': {
        // 引擎在累积工具参数期间推送的进度：这段时间没有其它事件，用它显示「正在写入 · 1.2k 字符」。
        const tp = event.data ?? {}
        updateSessionRuntime(sessionId, {
          toolProgress: { name: String(tp.name ?? ''), chars: Number(tp.chars ?? 0) },
        })
        break
      }

      case 'retrying': {
        /*
         * 请求失败、马上重试（引擎在 4 秒等待前发）。**不是失败**：不 markErrored、不上错误条，
         * 只点亮一条「正在重试」提示（清空口径见本函数开头）。
         */
        const rt = event.data ?? {}
        const attempt = Number(rt.attempt ?? 0)
        const max = Number(rt.max ?? 0)
        if (attempt > 0) {
          updateSessionRuntime(sessionId, {
            retrying: { attempt, max, error: String(rt.error ?? '') },
          })
          track('chat.stream.retry', {
            trace_id: traceId,
            attempt,
            max,
            delay_ms: Number(rt.delayMs ?? 0),
          })
        }
        break
      }

      case 'tool_call': {
        const trTc = activeTraces.get(sessionId)
        const toolCallId = event.data?.id
        if (trTc && typeof toolCallId === 'string') {
          trTc.toolCallIds.add(toolCallId)
        }
        // 参数已生成完、工具开始执行 —— 进度该收了
        updateSessionRuntime(sessionId, { toolProgress: null })
        events?.onMessagesUpdate?.(sessionId)
        break
      }

      case 'iteration_verify_start':
        events?.onVerifyingChange?.(sessionId, true)
        break

      case 'iteration_verify_end':
        events?.onVerifyingChange?.(sessionId, false)
        break

      case 'iteration_verify_pass':
      case 'iteration_verify_fail': {
        // engine.iteration.verify / fix
        const v = event.data?.result
        const issues = Array.isArray(v?.issues) ? v.issues : []
        track('engine.iteration.verify', {
          trace_id: traceId,
          iteration: event.data?.iteration,
          passed: !!v?.passed,
          summary: v?.summary,
          issue_count: issues.length,
          severity_list: issues.map((it: any) => it?.severity).filter(Boolean),
        })
        if (!v?.passed) {
          track('engine.iteration.fix', {
            trace_id: traceId,
            iteration: event.data?.iteration,
            issue_count: issues.length,
          })
        }
        break
      }

      case 'iteration_max_exceeded':
        track('engine.iteration.max_exceeded', {
          trace_id: traceId,
          iteration: event.data?.iteration,
          max_iterations: event.data?.maxIterations,
        })
        break

      case 'auto_continue': {
        // 自动继续：裁决结果 / 停止原因（Rust `agent/auto_continue.rs`）—— 只做埋点，不上卡片
        const ac = event.data ?? {}
        track('chat.auto_continue', {
          trace_id: traceId,
          status: String(ac.status ?? ''),
          action: ac.action,
          progress: ac.progress,
          compress_mode: ac.compressMode,
          round: Number(ac.round ?? 0),
        })
        break
      }

      case 'context_compressed': {
        // 自动继续（或同一份压缩实现）产出的 summary 消息：引擎已落库，这里同步内存
        if (event.data?.message) {
          addSessionMessage(sessionId, event.data.message)
          events?.onMessagesUpdate?.(sessionId)
          track('chat.context.compress', {
            trace_id: traceId,
            status: 'auto_continue',
            mode: String(event.data.mode ?? ''),
            context_tokens: Number(event.data.contextTokens ?? 0),
            before_tokens: Number(event.data.beforeTokens ?? 0),
            omitted_chars: Number(event.data.omittedChars ?? 0),
          })
        }
        break
      }

      case 'user_message_created': {
        // 引擎注入的用户消息（自动继续的「继续」）：引擎已落库，这里只同步内存
        if (event.data?.message) {
          addSessionMessage(sessionId, event.data.message)
          events?.onMessagesUpdate?.(sessionId)
        }
        break
      }

      case 'stream_end': {
        const trEnd = activeTraces.get(sessionId)
        const totalMs = trEnd ? Date.now() - trEnd.startTime : undefined
        if (event.data?.paused) {
          const snap = event.data?.snapshot
          track('chat.stream.pause', {
            trace_id: traceId,
            total_ms: totalMs,
            round: snap?.round,
            pending_steps: Array.isArray(snap?.steps)
              ? snap.steps.filter((s: any) => s?.status !== 'completed').length
              : undefined,
          })
          updateSessionRuntime(sessionId, { paused: true })
          events?.onMessagesUpdate?.(sessionId)
        } else {
          // 跑完最后一条回复：本轮 agent 循环总耗时挂到最后一条助手消息上（界面在 message-actions 显示）。
          // 只在这条分支写：paused 是挂起、error / 用户取消根本不会走到 stream_end，都不算「完成整个循环」。
          recordAgentElapsed(sessionId, totalMs, trEnd?.rounds ?? 0)
          const sessEnd = sessionStore.getSession(sessionId)
          const lastAssistant = sessEnd
            ? [...sessEnd.messages].reverse().find((m) => m.role === 'assistant')
            : undefined
          const replyText = lastAssistant
            ? extractText(lastAssistant.content)
            : ''
          track('chat.stream.end', {
            trace_id: traceId,
            status: trEnd?.errored ? 'fail' : 'success',
            total_ms: totalMs,
            text_len: replyText.length,
            reasoning_elapsed_ms: lastAssistant?.reasoningElapsedMs,
            usage: lastAssistant?.usage
              ? {
                  prompt: lastAssistant.usage.promptTokens,
                  completion: lastAssistant.usage.completionTokens,
                  total: lastAssistant.usage.totalTokens,
                }
              : undefined,
          })
          // perf.stream.tps（10% 采样）：仅非暂停的正常结束
          const tokens = lastAssistant?.usage?.completionTokens ?? 0
          if (totalMs && totalMs > 0 && tokens > 0) {
            trackPerf('perf.stream.tps', {
              trace_id: traceId,
              tokens,
              duration_ms: totalMs,
              tps: Math.round((tokens / (totalMs / 1000)) * 10) / 10,
            })
          }
          // 埋点：AI 回复正文 —— 每轮 assistant 结束时发一次
          if (lastAssistant) {
            const replyReasoning = lastAssistant.reasoningContent ?? ''
            track('chat.message.received', {
              trace_id: traceId,
              session_id: hashText(sessionId),
              text: truncateText(replyText, 16384),
              text_len: replyText.length,
              reasoning_text: replyReasoning
                ? truncateText(replyReasoning, 16384)
                : undefined,
              reasoning_len: replyReasoning.length,
              paused: false,
            })
          }
          updateSessionRuntime(sessionId, {
            paused: false,
            streamingMessageId: null,
          })
          // 本轮真正结束（非 paused）→ 落地任务清单草稿；paused 分支刻意不落地（草稿留到恢复后合并）
          flushTodoDraft(sessionId, 'stream_end')
          events?.onStreamEnd?.(sessionId)
          events?.onMessagesUpdate?.(sessionId)
        }
        // TS 引擎路径兜底：整批落库当前消息（覆盖 assistant 流式最终内容）
        persistMessagesIfNeeded(sessionId, getSessionMessages(sessionId))
        break
      }

      case 'error': {
        const errMsg = event.error || '未知错误'
        /*
         * 引擎闸的「忙」也是**瞬时拒绝**（`engine.rs` 的 `active_cancels` 里已有该会话）：
         * 这是「上一次 run 还没退完」，不是本轮失败 —— 不能 `markErrored`（会让收尾以为是本轮出错、
         * 托盘报 error），也不能上错误条（它会被写进 sessionRuntime.error 并跨会话长期留存）。
         * 识别只能靠文案：两端刻意逐字相同（`busy.ts::MSG_SESSION_BUSY`）。
         */
        if (isSessionBusyMessage(errMsg)) {
          rejectSessionBusy(sessionId, events, 'engine', {
            reason: 'engine_busy',
          })
          break
        }
        markErrored(sessionId)
        const errSess = sessionStore.getSession(sessionId)
        const httpMatch = /API Error \((\d{3})\)/.exec(errMsg)
        // 埋点与展示同一出口：埋点里既有原始错误也有界面文案（见 report-error.ts）
        events?.onError?.(
          sessionId,
          reportChatError(sessionId, errMsg, 'engine', {
            traceId,
            props: {
              ...(errSess ? { provider_type: providerTypeOf(errSess) } : {}),
              partial_len: producedChars,
              paused: !!sessionRt.paused,
              http_status: httpMatch ? Number(httpMatch[1]) : undefined,
            },
          }),
        )
        break
      }
    }
  }
}

/**
 * 本轮 agent 循环总耗时 → 挂到最后一条助手消息的 `uiData` 上（
 * `utils/messageMeta.ts::AGENT_ELAPSED_KEY`，随消息落库）。
 *
 * 只认「最后一条助手消息」：气泡的操作栏只在它身上渲染；更早的回合挂上去会张冠李戴。
 * 最后一条没有可见内容（空壳）时不写 —— 那种气泡连操作栏都没有，写了也看不到。
 *
 * `rounds` 是本轮 LLM 轮次数（`assistant_message_created` 计数）：为 0 说明这一轮没产出任何
 * 助手消息，最后一条属于上一回合，不能拿本轮耗时去标它。
 * 暂停恢复的那一轮从「恢复时刻」起算（`activeTraces` 在 resumePausedRun 里重建），不含挂起前的部分。
 */
function recordAgentElapsed(
  sessionId: string,
  totalMs: number | undefined,
  rounds: number,
): void {
  if (!totalMs || totalMs <= 0 || rounds <= 0) return
  const messages = getSessionMessages(sessionId)
  for (let i = messages.length - 1; i >= 0; i--) {
    if (messages[i].role !== 'assistant') continue
    if (!messageHasVisibleContent(messages[i])) return
    setAgentElapsedMs(sessionId, messages[i].id, totalMs)
    return
  }
}

/**
 * 还原 assistant 消息补丁：把流式增量补丁拼成完整正文 / 完整思考。
 *
 * 引擎流式期间只回传**增量**（全量会让 IPC 载荷 O(n²)）：正文 `patch.contentDelta`、
 * 思考 `patch.reasoningDelta`。结束帧仍回传全量 `patch.content` / `patch.reasoningContent`；
 * 思考快照被整体改写时，引擎也会改发全量 `reasoningContent` —— 这里按覆盖处理。
 * 拼不上时退化为「只应用其余字段」，交给结束帧纠正 —— 不做猜测式兜底。
 */
function resolveAssistantPatch(
  sessionId: string,
  messageId: string,
  patch: Record<string, any>,
): Partial<Message> {
  const hasContent = typeof patch?.contentDelta === 'string'
  const hasReasoning = typeof patch?.reasoningDelta === 'string'
  if (!hasContent && !hasReasoning) return patch
  const { contentDelta, reasoningDelta, ...rest } = patch
  const message = getSessionMessage(sessionId, messageId)
  const out: Partial<Message> = { ...rest }
  if (hasContent && typeof message?.content === 'string') {
    out.content = message.content + contentDelta
  }
  if (hasReasoning) {
    out.reasoningContent = (message?.reasoningContent ?? '') + reasoningDelta
  }
  return out
}

/** 会话的工作目录 —— 会话活动的 git 自动刷新用它定位要刷新的仓库 */
function workspaceOf(sessionId: string): string | null {
  return sessionStore.getSession(sessionId)?.workspace || null
}

/**
 * 会话有活动（工具调用结束 / 一轮对话结束）→ 排期一次工作目录的 git 刷新。
 * ⚠️ 只认当前选中的会话：后台会话的活动与用户看到的目录无关。
 */
function scheduleGitRefresh(sessionId: string): void {
  if (chatState.value.currentSessionId !== sessionId) return
  notifyWorkspaceActivity(workspaceOf(sessionId))
}

/**
 * 取该会话最后一条有正文的助手消息，作为完成提醒的预览。拿不到时返回空串，交给 Rust 用标题兜底。
 */
function lastAssistantPreview(sessionId: string): string {
  const messages = getSessionMessages(sessionId)
  for (let i = messages.length - 1; i >= 0; i--) {
    const message = messages[i]
    if (message.role !== 'assistant') continue
    const text = extractText(message.content).trim()
    if (text) return text.slice(0, 120)
  }
  return ''
}

/**
 * 本轮结束的三种事实 —— `finishWorking` 的返回值，供调用方判「算不算正常跑完」。
 *
 * 
 * 三者分开记的理由：取消**不是失败**（不写错误条、托盘不报 error），但它和报错一样
 * 属于「模型只看到半截对话」—— 依赖「正常跑完」的旁路能力（自动压缩）必须把它们归一类。
 */
export interface RoundOutcome {
  paused: boolean
  errored: boolean
  cancelled: boolean
}

/**
 * 本轮是否**正常跑完**（没挂起、没报错、没被用户停止）。
 *
 * ⚠️ 自动压缩只认这个结论：压缩会整体替换消息列表，在被打断的一轮上压，等于让用户
 * 下一步的请求建立在半截历史上（模型还没看到它自己刚要的后续结果就被摘掉了）。
 */
export function isNormalRoundEnd(outcome: RoundOutcome): boolean {
  return !outcome.paused && !outcome.errored && !outcome.cancelled
}

/** 收尾：清理本轮运行的 runtime state（暂停态则保留 working/paused）。 */
export async function finishWorking(
  sessionId: string,
  sessionRt: ReturnType<typeof getSessionRuntime>,
  events?: ChatServiceEvents,
  content?: MessageContent,
  traceId?: string,
): Promise<RoundOutcome> {
  const snapshot = await getEngine().getRunSnapshot(sessionId)

  const isPaused = !!snapshot
  const tr = activeTraces.get(sessionId)
  // 结论必须在 `activeTraces.delete` **之前**取：那里之后本轮链路上下文就没了，
  // 而下方的自动压缩还得靠它判「是不是被打断的一轮」。
  const outcome: RoundOutcome = {
    paused: isPaused,
    errored: !!tr?.errored,
    cancelled: !!tr?.cancelled,
  }
  if (traceId) {
    track('engine.finish', {
      trace_id: traceId,
      total_ms: tr ? Date.now() - tr.startTime : undefined,
      rounds: tr?.rounds,
      tool_calls_total: tr?.toolCallIds.size,
      status: outcome.errored ? 'fail' : 'success',
      paused: isPaused,
      cancelled: outcome.cancelled,
    })
  }
  // 无论是否带 traceId 都回收链路上下文，否则 activeTraces / sessionTraces 持续残留。
  activeTraces.delete(sessionId)
  clearSessionTrace(sessionId)
  updateSessionRuntime(sessionId, {
    working: isPaused,
    paused: isPaused,
  })

  if (!isPaused) {
    const errored = outcome.errored
    updateSessionRuntime(sessionId, {
      streamingMessageId: null,
      // 本轮结束：工具进度必须一起收，否则界面会一直挂着「正在生成…」
      toolProgress: null,
    })
    /*
     * 本轮完整跑完（且**不是本节出错**）→ 把上一次失败的错误条清掉。
     *
     * 不清的后果不是「多苟一行字」：`sessionRuntime.error` 跨会话长期留存，切回该会话时
     * `chat-view::handleSelectSession` 会把它重新贴回界面上 —— 于是早就恢复的会话仍然挂着一条旧报错
     * （「该会话正在回复中」就是这么冒出来的，见 `report-error.ts::rejectSessionBusy`）。
     * 只在 `!errored` 时清：本轮的错是 `error` 事件写的，`markErrored` 置位后这里跳过。
     */
    if (!errored) {
      updateSessionRuntime(sessionId, { error: null })
      if (chatState.value.currentSessionId === sessionId) {
        chatState.setValue('error', null)
      }
    }
    events?.onWorkingChange?.(sessionId, false)
    events?.onMessagesUpdate?.(sessionId)
    // 一轮对话跑完：期间的工具调用很可能改过工作区文件 → 排期一次 git 刷新
    scheduleGitRefresh(sessionId)
    // 托盘提醒：真的跑完（含出错）才提醒；是否打扰、走哪条通道由 Rust 判断（窗口聚焦时不打扰）
    trayNotifyCompleted(sessionId, {
      title: sessionStore.getSession(sessionId)?.title ?? '',
      // 空正文（只调工具、没输出文本）用 i18n 文案兜底 —— 系统通知正文不能是空的；
      // 文案由前端给（原生侧不养第二套语言逻辑）
      preview:
        lastAssistantPreview(sessionId) ||
        t(errored ? 'AI 回复出错' : 'AI 回复完成'),
      status: errored ? 'error' : 'success',
    })
  }

  // 自动设置标题（仅标题仍为默认值「新对话」时触发一次）：优先生成，关闭或失败回退到用户消息截取
  if (!isPaused && content) {
    const updatedSession = sessionStore.getSession(sessionId)
    if (updatedSession && updatedSession.title === '新对话') {
      const text = extractText(content)
      const fallbackTitle = text.slice(0, 30) + (text.length > 30 ? '...' : '')
      let title = fallbackTitle
      const titleStart = Date.now()
      let titleStatus: 'ai' | 'fallback' | 'fail' | 'disabled' = 'fallback'
      let titleError: string | undefined
      try {
          // 设置项关闭时不发起标题生成的 LLM 调用
        if (!settingsState.value.aiGenerateTitle) {
          titleStatus = 'disabled'
        } else {
          const aiTitle = await getEngine().generateTitle(
            updatedSession,
            getSessionMessages(sessionId),
          )
          if (aiTitle) {
            title = aiTitle
            titleStatus = 'ai'
          }
        }
      } catch (e: any) {
        titleStatus = 'fail'
        titleError = e?.message || String(e)
        console.warn('[chat-service] AI 生成标题失败，回退到用户消息截取:', e)
      }
      track('chat.title.generate', {
        status: titleStatus,
        duration_ms: Date.now() - titleStart,
        error: titleError,
      })
      // 二次检查：标题可能已被用户手动修改或并发设置
      const current = sessionStore.getSession(sessionId)
      if (current && current.title === '新对话') {
        sessionStore.updateSession(sessionId, { title })
      }
    }
  }
  return outcome
}
