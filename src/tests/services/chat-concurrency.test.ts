// @vitest-environment node
/**
 * chat 并发保护 + 会话激活测试（手机控制 M0 前置改造）
 *
 * 覆盖两件事：
 *  1. `E_BUSY` 并发保护 —— 同一会话同时只能有一个 run。
 *     桌面端靠「按钮禁用」规避重复发送，但手机端是**第二个操作源**，没有这层 UI 保护；
 *     没有该检查时，两端同时发送会起两个引擎 run 去写同一份 messages
 *     （消息交错 / 结构损坏，见 `docs/phone-control-bridge.md` §7-④）。
 *  2. `activateSession` —— 进入会话的数据侧准备（组件与手机接口层共用的唯一入口）。
 */
import { describe, it, expect, afterEach } from 'vitest'
import type { Session } from '@/types'
import { DEFAULT_SESSION_PARAMS } from '@/types'
import { sessionStore } from '@/ui/store/sessionStore'
import {
  getSessionRuntime,
  updateSessionRuntime,
  dropSessionRuntime,
  isSessionRuntimeBusy,
} from '@/ui/store/sessionRuntimeStore'
import {
  sendMessage,
  resumePausedRun,
  sendMessageWithGoal,
  activateSession,
} from '@/services/chat-service'

const BUSY_MSG = '该会话正在回复中，请等待完成或先取消'

/**
 * 两个通道分开收：**「忙」走 `onRejection`**（瞬时拒绝，界面给 toast，不写错误条），
 * 真失败（无模型等）走 `onError`。混在一起就会回到底部的回归缺陷：
 * 忙被写进 `sessionRuntime.error` → 切回该会话时 `handleSelectSession` 复原成错误条，
 * 早已空闲的会话仍然挂着「该会话正在回复中」。
 */
function collect() {
  const rejections: string[] = []
  const errors: string[] = []
  return {
    events: {
      onRejection: (_s: string, m: string) => rejections.push(m),
      onError: (_s: string, m: string) => errors.push(m),
    },
    rejections,
    errors,
  }
}

/** 构造一个最小可用会话（默认**不带** modelId / providerConfigId） */
function makeSession(id: string, over: Partial<Session> = {}): Session {
  return {
    id,
    title: `t-${id}`,
    messages: [],
    providerConfigId: '',
    modelId: '',
    systemPrompt: '',
    params: { ...DEFAULT_SESSION_PARAMS },
    createdAt: Date.now(),
    updatedAt: Date.now(),
    pinned: false,
    tags: [],
    ...over,
  }
}

/** 登记本次测试创建的会话，供 afterEach 清理（避免跨用例串味） */
const created: string[] = []
function seed(over: Partial<Session> = {}): string {
  const id = `m0-${created.length}-${Math.random().toString(36).slice(2, 8)}`
  sessionStore.saveSession(makeSession(id, over))
  created.push(id)
  return id
}

afterEach(() => {
  dropSessionRuntime(created)
  sessionStore.deleteSessions(created.splice(0))
})

describe('会话并发保护（E_BUSY）', () => {
  it('会话正在回复时：sendMessage 被拒绝，且不落到错误条', async () => {
    const id = seed()
    updateSessionRuntime(id, { working: true })
    const c = collect()
    await sendMessage(id, 'hello', c.events)
    expect(c.rejections).toEqual([BUSY_MSG])
    // 错误条（`onError`）与 `sessionRuntime.error` 一条都不能沾：那是持久层
    expect(c.errors).toEqual([])
    expect(getSessionRuntime(id).error).toBeNull()
  })

  it('被拒绝时不写入用户消息（不污染会话内容）', async () => {
    const id = seed()
    updateSessionRuntime(id, { working: true })
    await sendMessage(id, 'hello', { onError: () => {} })
    expect(sessionStore.getSession(id)?.messages.length).toBe(0)
  })

  it('并发检查优先于其它校验（模型未选也先报「忙」）', async () => {
    // 该会话故意不带 modelId：若检查顺序颠倒，这里会报「未选择模型」
    const id = seed()
    updateSessionRuntime(id, { working: true })
    const c = collect()
    await sendMessage(id, 'hello', c.events)
    expect(c.rejections).toEqual([BUSY_MSG])
    expect(c.errors).toEqual([])
  })

  it('空闲时不会被并发检查误拦（继续走到下一道校验）', async () => {
    const id = seed()
    updateSessionRuntime(id, { working: false })
    const errors: string[] = []
    await sendMessage(id, 'hello', { onError: (_s, m) => errors.push(m) })
    expect(errors).toEqual(['未选择模型'])
  })

  it('resumePausedRun / sendMessageWithGoal 受同一判据保护', async () => {
    const id = seed()
    updateSessionRuntime(id, { working: true })
    const resume = collect()
    const goal = collect()
    await resumePausedRun(id, resume.events)
    await sendMessageWithGoal(id, 'hello', 'goal', goal.events)
    expect(resume.rejections).toEqual([BUSY_MSG])
    expect(goal.rejections).toEqual([BUSY_MSG])
    expect([...resume.errors, ...goal.errors]).toEqual([])
  })

  it('暂停态（working+paused）不是「忙」：「继续」能进入恢复流程', async () => {
    // 回归缺陷：resumePausedRun 曾复用 isSessionBusy（只看 working），
    // 而暂停态的 working 仍为 true → 点「继续」必被误拦。此用例锁死该行为。
    const id = seed()
    updateSessionRuntime(id, { working: true, paused: true })
    const errors: string[] = []
    await resumePausedRun(id, { onError: (_s, m) => errors.push(m) })
    // 未被 BUSY_MSG 拦下 → 继续走到「无快照」分支（测试环境无 Tauri 引擎，快照恒为 null）
    expect(errors).toEqual(['没有可恢复的暂停任务'])
  })

  it('会话不存在时仍报「会话不存在」（先于并发检查）', async () => {
    const errors: string[] = []
    await sendMessage('no-such-session', 'hello', {
      onError: (_s, m) => errors.push(m),
    })
    expect(errors).toEqual(['会话不存在'])
  })

  it('本地前置处理（preparing：图片本地识别）不算「忙」，本次发送不被自己的锁拦下', async () => {
    // 回归缺陷（2026-10 用户报）：`chat-view.doSend` 为了点亮「视觉分析中」指示器写了
    // `working: true`，而本地识别结束后紧接着的 sendMessage 开头就是这把锁 ——
    // 用户消息已显示，却报「该会话正在回复中，请等待完成或先取消」。
    // 修法：本地准备换用 `preparing`（锁只认 `working`）。
    const id = seed()
    updateSessionRuntime(id, { preparing: true })
    const errors: string[] = []
    await sendMessage(id, 'hello', { onError: (_s, m) => errors.push(m) })
    // 没被 BUSY 拦下 → 继续走到下一道校验（该会话故意不带 modelId）
    expect(errors).toEqual(['未选择模型'])
  })

  it('同一判据覆盖 sendMessageWithGoal / resumePausedRun', async () => {
    const id = seed()
    updateSessionRuntime(id, { preparing: true })
    const goalErrors: string[] = []
    const resumeErrors: string[] = []
    await sendMessageWithGoal(id, 'hello', 'goal', {
      onError: (_s, m) => goalErrors.push(m),
    })
    await resumePausedRun(id, { onError: (_s, m) => resumeErrors.push(m) })
    // preparing 不算忙 → 走到下一道校验（真失败，进错误条）
    expect(goalErrors).toEqual(['未选择模型'])
    // 恢复路径用的是「活跃执行」判据（working && !paused），preparing 同样不算
    expect(resumeErrors).toEqual(['没有可恢复的暂停任务'])
  })

  it('本地准备结束后重新被锁（preparing 不泄露到 run 阶段）', async () => {
    const id = seed()
    // 识别结束 → 引擎开跑：此时必须重新拦住手机端 / 第二个操作源
    updateSessionRuntime(id, { preparing: false, working: true })
    const c = collect()
    await sendMessage(id, 'hello', c.events)
    expect(c.rejections).toEqual([BUSY_MSG])
  })
})

describe('isSessionRuntimeBusy（界面用的「在忙」，不是锁）', () => {
  it('working 或 preparing 任一为真 → 忙（指示器不因本地识别而闪断）', () => {
    const id = seed()
    const busy = () => isSessionRuntimeBusy(getSessionRuntime(id))
    expect(busy()).toBe(false)
    updateSessionRuntime(id, { preparing: true })
    expect(busy()).toBe(true)
    updateSessionRuntime(id, { preparing: false, working: true })
    expect(busy()).toBe(true)
    updateSessionRuntime(id, { working: false })
    expect(busy()).toBe(false)
  })
})

describe('activateSession（进入会话的数据侧准备）', () => {
  it('会话不存在 → 返回 null（调用方据此不切）', async () => {
    expect(await activateSession('no-such-session')).toBeNull()
  })

  it('激活会清除「新回复」标记', async () => {
    const id = seed()
    updateSessionRuntime(id, { hasNewReply: true })
    const session = await activateSession(id)
    expect(session?.id).toBe(id)
    expect(getSessionRuntime(id).hasNewReply).toBe(false)
  })

  it('重复激活是幂等的（第二次不应报错，也不改变会话标识）', async () => {
    const id = seed()
    const first = await activateSession(id)
    const second = await activateSession(id)
    expect(first?.id).toBe(id)
    expect(second?.id).toBe(id)
  })
})

describe('resumePausedRun 同步防重入（并发恢复回归）', () => {
  it('同一会话并发两次「继续」：只有一次进入，另一个报「忙」', async () => {
    /*
     * 回归：暂存后点「继续」，若两次恢复都通过检查（原忙判据与随后的
     * `await getRunSnapshot` 之间有 await 窗口）→ 各拿同一份快照跑一次 →
     * 同一步重跑 → 同一 tool_call_id 两条 tool 结果 → 服务端 400。
     * 现在防重入在**任何 await 之前**同步占位，第二次直接报「忙」。
     */
    const id = seed()
    updateSessionRuntime(id, { working: true, paused: true })
    const first = collect()
    const second = collect()
    const p1 = resumePausedRun(id, first.events)
    const p2 = resumePausedRun(id, second.events)
    await Promise.all([p1, p2])
    // 第一个进入实现（测试环境无 Tauri 引擎 → 「无快照」），第二个被防重入闸拦下
    expect(first.errors).toEqual(['没有可恢复的暂停任务'])
    // 重复点击是**瞬时拒绝**，不是本轮失败 —— 别让它变成常驻错误条
    expect(second.rejections).toEqual([BUSY_MSG])
    expect(second.errors).toEqual([])
  })

  it('恢复结束后闸门释放（后续「继续」不再被误报「忙」）', async () => {
    const id = seed()
    updateSessionRuntime(id, { working: true, paused: true })
    await resumePausedRun(id, { onError: () => {} })
    const again: string[] = []
    await resumePausedRun(id, { onError: (_s, m) => again.push(m) })
    expect(again).toEqual(['没有可恢复的暂停任务'])
  })
})
