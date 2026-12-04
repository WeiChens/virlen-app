// @vitest-environment node
/**
 * 上下文**自动压缩** —— 判据与触发（`services/chat/auto-compress.ts`）。
 *
 * 为什么 mock `./flow` 与 `sessionRepo`：真实 `compressContext` 会拉起 Rust 引擎并落库，
 * 在单测里是噪音。本文件只回答六件事：
 *
 * 1. 开关默认**关** → 什么都不做（不许"顺手"压一下）；
 * 2. 占用未达**阈值**（默认 100% = 上下文窗口，可在设置里调 1–100）→ 不压；
 * 3. 占用达到阈值 → 用**设置里的默认方式**压一次，并把**阈值线**（窗口 × 百分比）交给压缩，
 *    由 Rust 预判「压了也降不回线以下」；
 * 4. 没有可压的东西（切片 < 2 条）→ **不发起**（否则每轮都会多一条「压缩失败」错误条）；
 * 5. 压缩回 `skipped`（收益不足）→ 不弹错误条、返回 false，给一次轻提示；
 * 6. 会话忙 / 暂停 / 正在压缩 → 不压（压缩会整体替换消息列表）。
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Message, Session } from '@/types'
import type { SessionRepo } from '@/infrastructure/sessionRepo'

vi.mock('@/services/chat/flow', () => ({
  compressContext: vi.fn(async () => 'done'),
}))

vi.mock('@/ui/components/shared/Toast', () => ({
  showToast: vi.fn(),
}))

/** 库里尾部窗口的返回（本测试的“权威占用来源” + 「可压缩条数」来源） */
const dbPage: { messages: Message[]; hasMore: boolean; oldestRowid: number | null } = {
  messages: [],
  hasMore: false,
  oldestRowid: null,
}
/**
 * 只 mock `sessionStore` 真会碰到的方法，一个都不能少：
 *
 * - `getMessagePage`：本测试的占用口径来源；
 * - `saveDiff`：`saveSession()` / `clear()` 都会经 `persist()` 回写元数据 ——
 *   漏掉它，`beforeEach` 的 `saveSession` 与 `afterEach` 的 `clear()` 直接
 *   `this.repo.saveDiff is not a function`，本文件会整片红而不是某一条红；
 * - `persistSession`：消息变更防抖落库（`messagesChanged` → 300ms 后调）。
 *
 * `satisfies` 是护栏：`SessionRepo` 改签名时这里会编译期报错，
 * 而不是等到运行时才炸出 “is not a function”。
 */
vi.mock('@/infrastructure/sessionRepo', () => ({
  sessionRepo: {
    getMessagePage: vi.fn(async () => dbPage),
    saveDiff: vi.fn(),
    persistSession: vi.fn(async () => undefined),
  } satisfies Pick<SessionRepo, 'getMessagePage' | 'saveDiff' | 'persistSession'>,
}))

import { maybeAutoCompress } from '@/services/chat/auto-compress'
import { compressContext } from '@/services/chat/flow'
import { showToast } from '@/ui/components/shared/Toast'
import { sessionStore, settingsState, updateSessionRuntime } from '@/ui/store'

const mockedCompress = vi.mocked(compressContext)
const mockedToast = vi.mocked(showToast)
const DEFAULT_WINDOW = 200_000

function makeSession(id: string): Session {
  const now = Date.now()
  return {
    id,
    title: '会话',
    messages: [],
    providerConfigId: 'p1',
    modelId: 'm1',
    systemPrompt: 'SP',
    params: { temperature: 0, topP: 0, maxTokens: 0, stream: true },
    createdAt: now,
    updatedAt: now,
    pinned: false,
    tags: [],
  }
}

/** 一条带真实用量的助手消息（占用口径取 usage.totalTokens） */
function usageMessage(tokens: number): Message {
  return {
    id: `m-${tokens}`,
    role: 'assistant',
    content: 'hi',
    timestamp: Date.now(),
    usage: {
      promptTokens: tokens - 100,
      completionTokens: 100,
      totalTokens: tokens,
    },
  }
}

function userMessage(id = 'u1'): Message {
  return { id, role: 'user', content: 'q', timestamp: Date.now() }
}

/**
 * 一段正常历史：用户 + 带用量的助手 = 压缩切片 2 条（Rust 的「至少 2 条」下界）。
 * 条数不是凑数：切片只有 1 条时压缩没有意义，判据会直接跳过。
 */
function round(tokens: number): Message[] {
  return [userMessage(), usageMessage(tokens)]
}

beforeEach(() => {
  vi.clearAllMocks()
  sessionStore.saveSession(makeSession('s1'))
  settingsState.setValue('contextWindowTokens', DEFAULT_WINDOW)
  settingsState.setValue('contextAutoCompress', false)
  settingsState.setValue('contextAutoCompressThreshold', 100)
  dbPage.messages = []
})

afterEach(() => {
  sessionStore.clear()
  settingsState.setValue('contextAutoCompress', false)
  settingsState.setValue('contextAutoCompressThreshold', 100)
  settingsState.setValue('contextWindowTokens', DEFAULT_WINDOW)
})

describe('maybeAutoCompress —— 判据', () => {
  it('开关默认关：占用再满也不压', async () => {
    dbPage.messages = round(DEFAULT_WINDOW * 2)
    expect(await maybeAutoCompress('s1')).toBe(false)
    expect(mockedCompress).not.toHaveBeenCalled()
  })

  it('开关打开但占用未达阈值（99%）→ 不压', async () => {
    settingsState.setValue('contextAutoCompress', true)
    dbPage.messages = round(Math.floor(DEFAULT_WINDOW * 0.99))
    expect(await maybeAutoCompress('s1')).toBe(false)
    expect(mockedCompress).not.toHaveBeenCalled()
  })

  it('开关打开 + 占用达到 100% → 用设置里的默认方式压一次，并把阈值线交给 Rust', async () => {
    settingsState.setValue('contextAutoCompress', true)
    settingsState.setValue('contextCompressMode', 'raw')
    dbPage.messages = round(DEFAULT_WINDOW)
    expect(await maybeAutoCompress('s1')).toBe(true)
    // 第三个参数缺省 = 沿用设置（与点 token 环左键同形）；第四个 = 阈值线（100% × 窗口）
    expect(mockedCompress).toHaveBeenCalledTimes(1)
    expect(mockedCompress).toHaveBeenCalledWith('s1', undefined, undefined, DEFAULT_WINDOW)
  })

  it('超过 100%（2 倍窗口）同样触发', async () => {
    settingsState.setValue('contextAutoCompress', true)
    dbPage.messages = round(DEFAULT_WINDOW * 2)
    expect(await maybeAutoCompress('s1')).toBe(true)
  })

  it('没有任何用量数据 → 不压（没有数据就不假设上下文满了）', async () => {
    settingsState.setValue('contextAutoCompress', true)
    dbPage.messages = []
    expect(await maybeAutoCompress('s1')).toBe(false)
    expect(mockedCompress).not.toHaveBeenCalled()
  })

  it('阈值 50%：占用 60% 就压，阈值线按比例算（不是一律用满环）', async () => {
    settingsState.setValue('contextAutoCompress', true)
    settingsState.setValue('contextAutoCompressThreshold', 50)
    dbPage.messages = round(Math.floor(DEFAULT_WINDOW * 0.6))
    expect(await maybeAutoCompress('s1')).toBe(true)
    expect(mockedCompress).toHaveBeenCalledWith('s1', undefined, undefined, DEFAULT_WINDOW / 2)
  })

  it('阈值 50%：占用 40% 不压', async () => {
    settingsState.setValue('contextAutoCompress', true)
    settingsState.setValue('contextAutoCompressThreshold', 50)
    dbPage.messages = round(Math.floor(DEFAULT_WINDOW * 0.4))
    expect(await maybeAutoCompress('s1')).toBe(false)
    expect(mockedCompress).not.toHaveBeenCalled()
  })

  it('阈值被写成越界值（0 / 300）→ 校正回 1–100 再判，不会退化成「每轮都压」', async () => {
    settingsState.setValue('contextAutoCompress', true)
    settingsState.setValue('contextAutoCompressThreshold', 0)
    dbPage.messages = round(Math.floor(DEFAULT_WINDOW * 0.005))
    // 0 → 1%：占用 0.5% 仍未到线
    expect(await maybeAutoCompress('s1')).toBe(false)

    settingsState.setValue('contextAutoCompressThreshold', 300)
    // 300 → 100%：占用 0.5% 远不到线
    dbPage.messages = round(Math.floor(DEFAULT_WINDOW * 0.005))
    expect(await maybeAutoCompress('s1')).toBe(false)
  })
})

describe('maybeAutoCompress —— 有没有可压的东西', () => {
  it('切片只有 1 条（Rust 侧会报「至少需要 2 条」）→ 不发起，也不弹错误提示', async () => {
    settingsState.setValue('contextAutoCompress', true)
    dbPage.messages = [usageMessage(DEFAULT_WINDOW * 2)]
    expect(await maybeAutoCompress('s1')).toBe(false)
    expect(mockedCompress).not.toHaveBeenCalled()
    expect(mockedToast).not.toHaveBeenCalled()
  })

  it('切片从最后一条 summary 起算：summary + 其后 1 条 = 2 条 → 可压', async () => {
    settingsState.setValue('contextAutoCompress', true)
    dbPage.messages = [
      { id: 's', role: 'summary', content: '摘要', timestamp: Date.now() },
      userMessage('u2'),
    ]
    // 占用取最后一条带用量的消息；这里直接给 summary 带上（压缩后它就是最新占用）
    dbPage.messages[0].usage = {
      promptTokens: DEFAULT_WINDOW,
      completionTokens: 0,
      totalTokens: DEFAULT_WINDOW,
    }
    expect(await maybeAutoCompress('s1')).toBe(true)
    expect(mockedCompress).toHaveBeenCalledTimes(1)
  })

  it('只剩一条 summary（没有可叠加的新消息）→ 不压', async () => {
    settingsState.setValue('contextAutoCompress', true)
    dbPage.messages = [
      {
        id: 's',
        role: 'summary',
        content: '摘要',
        timestamp: Date.now(),
        usage: {
          promptTokens: DEFAULT_WINDOW,
          completionTokens: 0,
          totalTokens: DEFAULT_WINDOW,
        },
      },
    ]
    expect(await maybeAutoCompress('s1')).toBe(false)
    expect(mockedCompress).not.toHaveBeenCalled()
  })
})

describe('maybeAutoCompress —— 压了值得吗（实测口径）', () => {
  /** 一条 summary 消息（带上压缩后的实测占用 `contextTokens`） */
  function summaryMessage(contextTokens: number): Message {
    return {
      id: 's',
      role: 'summary',
      content: '摘要',
      timestamp: Date.now(),
      uiData: { contextTokens },
    }
  }

  it('上次压完仍在线以上、上下文几乎没涨 → 不压（再压只会得到差不多大的结果）', async () => {
    settingsState.setValue('contextAutoCompress', true)
    // 上次压缩后实测占用已经超过 100% 的窗口：说明底噪（system prompt + 工具 + 摘要）本身就超线
    dbPage.messages = [
      summaryMessage(Math.floor(DEFAULT_WINDOW * 1.05)),
      userMessage('u2'),
    ]
    expect(await maybeAutoCompress('s1')).toBe(false)
    expect(mockedCompress).not.toHaveBeenCalled()
  })

  it('但上下文已涨到上次压缩后的两倍以上 → 依然压（否则会一路涨到模型硬限制）', async () => {
    settingsState.setValue('contextAutoCompress', true)
    settingsState.setValue('contextAutoCompressThreshold', 50) // 线 = 100k
    dbPage.messages = [summaryMessage(120_000), usageMessage(300_000)]
    expect(await maybeAutoCompress('s1')).toBe(true)
    expect(mockedCompress).toHaveBeenCalledWith('s1', undefined, undefined, DEFAULT_WINDOW / 2)
  })

  it('上次压完在线以下 → 不拦（阈值本就是为了「压回线以下」）', async () => {
    settingsState.setValue('contextAutoCompress', true)
    dbPage.messages = [summaryMessage(20_000), usageMessage(DEFAULT_WINDOW * 2)]
    expect(await maybeAutoCompress('s1')).toBe(true)
  })
})

describe('maybeAutoCompress —— 压缩结局', () => {
  it('Rust 预判「压了也超阈值」（skipped）→ 返回 false、不弹错误条，只给一次轻提示', async () => {
    settingsState.setValue('contextAutoCompress', true)
    dbPage.messages = round(DEFAULT_WINDOW * 2)
    mockedCompress.mockResolvedValueOnce('skipped')

    expect(await maybeAutoCompress('s1')).toBe(false)
    expect(mockedToast).toHaveBeenCalledWith(
      expect.stringContaining('已跳过本次自动压缩'),
      3000,
    )
  })

  it('正常压完 → 返回 true', async () => {
    settingsState.setValue('contextAutoCompress', true)
    dbPage.messages = round(DEFAULT_WINDOW * 2)
    mockedCompress.mockResolvedValueOnce('done')
    expect(await maybeAutoCompress('s1')).toBe(true)
  })
})

describe('maybeAutoCompress —— 并发保护', () => {
  it('会话在跑 → 不压', async () => {
    settingsState.setValue('contextAutoCompress', true)
    dbPage.messages = round(DEFAULT_WINDOW * 2)
    updateSessionRuntime('s1', { working: true })
    expect(await maybeAutoCompress('s1')).toBe(false)
    expect(mockedCompress).not.toHaveBeenCalled()
    updateSessionRuntime('s1', { working: false })
  })

  it('暂停等回答 → 不压', async () => {
    settingsState.setValue('contextAutoCompress', true)
    dbPage.messages = round(DEFAULT_WINDOW * 2)
    updateSessionRuntime('s1', { paused: true })
    expect(await maybeAutoCompress('s1')).toBe(false)
    expect(mockedCompress).not.toHaveBeenCalled()
    updateSessionRuntime('s1', { paused: false })
  })

  it('正在压缩 → 不压（避免并发两次压缩）', async () => {
    settingsState.setValue('contextAutoCompress', true)
    dbPage.messages = round(DEFAULT_WINDOW * 2)
    updateSessionRuntime('s1', { compacting: true })
    expect(await maybeAutoCompress('s1')).toBe(false)
    expect(mockedCompress).not.toHaveBeenCalled()
    updateSessionRuntime('s1', { compacting: false })
  })
})

/**
 * 本轮被打断（报错 / 用户手动停止）→ **不压**（用户报回，2026-12）。
 *
 * 场景：上下文早就超阈值，但这一轮没跑完 —— 要么 provider 报错收场，要么用户直接点了停止。
 * 两条路都会走到同一个收尾，若只按「占用 + idle」判就会在一条半截对话上压一次：
 * 模型还没看到它自己要的后续结果，整段历史就被换成摘要了。
 */
describe('maybeAutoCompress —— 本轮被打断（报错 / 用户停止）不压', () => {
  const normal = { paused: false, errored: false, cancelled: false }

  it('正常跑完 → 照压（闸不能过宽）', async () => {
    settingsState.setValue('contextAutoCompress', true)
    dbPage.messages = round(DEFAULT_WINDOW * 2)
    expect(await maybeAutoCompress('s1', undefined, normal)).toBe(true)
    expect(mockedCompress).toHaveBeenCalledTimes(1)
  })

  it('本轮报错 → 不压', async () => {
    settingsState.setValue('contextAutoCompress', true)
    dbPage.messages = round(DEFAULT_WINDOW * 2)
    expect(
      await maybeAutoCompress('s1', undefined, { ...normal, errored: true }),
    ).toBe(false)
    expect(mockedCompress).not.toHaveBeenCalled()
  })

  it('用户手动停止 → 不压（取消不是失败，但同样算打断）', async () => {
    settingsState.setValue('contextAutoCompress', true)
    dbPage.messages = round(DEFAULT_WINDOW * 2)
    expect(
      await maybeAutoCompress('s1', undefined, { ...normal, cancelled: true }),
    ).toBe(false)
    expect(mockedCompress).not.toHaveBeenCalled()
  })
})

/**
 * 回归（真实踩到的 bug）：调用点曾经写成
 *
 *     finishWorking(...)          // 没 await
 *     void maybeAutoCompress(...)
 *
 * `finishWorking` 是 async，且 `working = false` 写在它的**第一个 await 之后**，
 * 于是自动压缩总是读到本轮的 `working = true`，一次也不会触发 ——
 * 表现为「开关开了、占用早就超过 100%，但就是不见压缩」。
 *
 * 这里锁的是**时序契约**：只有在 `finishWorking` 把 working 置回 false 之后才该压。
 */
describe('maybeAutoCompress —— 收尾时序（回归）', () => {
  it('本轮 working 未落地时（finishWorking 仍在 await 中）→ 不压；落地后才压', async () => {
    settingsState.setValue('contextAutoCompress', true)
    dbPage.messages = round(DEFAULT_WINDOW * 2)

    // 模拟 run 进行中：finishWorking 还没跑到 working=false 那一行
    updateSessionRuntime('s1', { working: true })
    expect(await maybeAutoCompress('s1')).toBe(false)
    expect(mockedCompress).not.toHaveBeenCalled()

    // finishWorking 收尾落地
    updateSessionRuntime('s1', { working: false })
    expect(await maybeAutoCompress('s1')).toBe(true)
    expect(mockedCompress).toHaveBeenCalledTimes(1)
  })
})
