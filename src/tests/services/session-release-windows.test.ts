// @vitest-environment node
/**
 * sessionStore.releaseMessageWindows —— 切走即回收消息窗口（§11.118）。
 *
 * 背景：消息窗口是全应用唯一没有上限的常驻数据。回收必须只动内存，且不能碰
 * 正在跑 / 暂停等回答 / 手机订阅中 / 正在回补的会话，否则「清空后新消息只剩一条」
 * 或「手机端被打回尾部窗口」。
 */
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { KEEP_RECENT_MESSAGE_WINDOWS, sessionStore } from '@/ui/store'
import { sessionRepo } from '@/infrastructure/sessionRepo'
import { updateSessionRuntime } from '@/ui/store'
import type { Message, MessageRole, Session } from '@/types'

function msg(id: string, role: MessageRole = 'user'): Message {
  return { id, role, content: `c-${id}`, timestamp: 1 } as unknown as Message
}

/** 直接把会话放进 store（不走 saveSession —— 那会把它标记成「已加载」） */
function seedSession(id: string): void {
  const session: Session = {
    id,
    title: `t-${id}`,
    messages: [],
    providerConfigId: 'p1',
    modelId: 'm1',
    systemPrompt: '',
    params: { temperature: 0.7, topP: 1, maxTokens: 1024, stream: true },
    createdAt: 1,
    updatedAt: 1,
    pinned: false,
    tags: [],
  }
  sessionStore.value.sessions = [
    ...sessionStore.value.sessions.filter((s) => s.id !== id),
    session,
  ]
}

/** 重置私有缓存（跨用例隔离）：测试里直接摸私有字段，不为测试扩公开 API */
function resetCaches(): void {
  const store = sessionStore as unknown as {
    loadedMessageIds: Set<string>
    recentMessageIds: string[]
    messageWindowLeases: Map<string, number>
  }
  store.loadedMessageIds.clear()
  store.recentMessageIds = []
  store.messageWindowLeases.clear()
}

let pageCalls = 0

beforeEach(() => {
  sessionStore.value.sessions = []
  sessionStore.value.messagePaging = {}
  sessionStore.value.userMessageIndex = {}
  resetCaches()
  pageCalls = 0
  vi.spyOn(sessionRepo, 'repairTail').mockResolvedValue(null)
  // 每个会话固定 3 条消息：回收就是「messages 变空」，重载会再调一次
  vi.spyOn(sessionRepo, 'getMessagePage').mockImplementation(async (sessionId: string) => {
    pageCalls++
    return {
      messages: [msg(`${sessionId}-1`), msg(`${sessionId}-2`), msg(`${sessionId}-3`)],
      hasMore: false,
      oldestRowid: 1,
    }
  })
})

afterEach(() => {
  vi.restoreAllMocks()
})

/** 按顺序「加载」若干会话（recentMessageIds 的顺序 = 这里的调用顺序） */
async function load(...ids: string[]): Promise<void> {
  for (const id of ids) {
    seedSession(id)
    await sessionStore.ensureMessagesLoaded(id)
  }
}

describe('sessionStore.releaseMessageWindows', () => {
  it('只回收当前会话与最近用过的几个，其余窗口清空', async () => {
    await load('s1', 's2', 's3', 's4')
    expect(sessionStore.isMessagesLoaded('s1')).toBe(true)

    const released = sessionStore.releaseMessageWindows('s4')

    expect(released).toBe(1)
    expect(sessionStore.getSession('s1')!.messages).toHaveLength(0)
    expect(sessionStore.isMessagesLoaded('s1')).toBe(false)
    // 当前会话 + 最近 KEEP_RECENT_MESSAGE_WINDOWS 个保留
    for (const id of ['s2', 's3', 's4']) {
      expect(sessionStore.isMessagesLoaded(id)).toBe(true)
      expect(sessionStore.getSession(id)!.messages).toHaveLength(3)
    }
    expect(KEEP_RECENT_MESSAGE_WINDOWS).toBe(2)
  })

  it('回收不发 messagesChanged（否则会触发落库与手机端 messages.reset）', async () => {
    await load('s1', 's2')
    const listener = vi.fn()
    const off = sessionStore.onMessagesChanged(listener)
    try {
      sessionStore.releaseMessageWindows('s2', 0)
    } finally {
      off()
    }
    expect(listener).not.toHaveBeenCalled()
  })

  it('正在跑 / 暂停等回答的会话跳过', async () => {
    await load('s1', 's2')
    updateSessionRuntime('s1', { working: true })
    try {
      sessionStore.releaseMessageWindows('s2', 0)
      expect(sessionStore.getSession('s1')!.messages).toHaveLength(3)
    } finally {
      updateSessionRuntime('s1', { working: false })
    }
  })

  it('被手机订阅（租约）的会话跳过；释放租约后才回收', async () => {
    await load('s1', 's2')
    const releaseLease = sessionStore.retainMessageWindow('s1')
    expect(sessionStore.isMessageWindowLeased('s1')).toBe(true)

    sessionStore.releaseMessageWindows('s2', 0)
    expect(sessionStore.getSession('s1')!.messages).toHaveLength(3)

    releaseLease()
    expect(sessionStore.isMessageWindowLeased('s1')).toBe(false)
    sessionStore.releaseMessageWindows('s2', 0)
    expect(sessionStore.getSession('s1')!.messages).toHaveLength(0)
  })

  it('保留用户消息索引与分页状态（右锚点与上滚回补要用）', async () => {
    await load('s1', 's2')
    sessionStore.value.userMessageIndex = {
      s1: [{ id: 'u1', preview: '预览' }],
    }
    sessionStore.value.messagePaging = {
      s1: { hasMoreOlder: true, oldestRowid: 42 },
    }

    sessionStore.releaseMessageWindows('s2', 0)

    expect(sessionStore.getUserMessageIndex('s1')).toHaveLength(1)
    expect(sessionStore.value.messagePaging.s1).toEqual({
      hasMoreOlder: true,
      oldestRowid: 42,
    })
  })

  it('回收后切回去会重新从 SQLite 拉窗口（不是一直空白）', async () => {
    await load('s1', 's2')
    sessionStore.releaseMessageWindows('s2', 0)
    expect(sessionStore.getSession('s1')!.messages).toHaveLength(0)

    const before = pageCalls
    await sessionStore.ensureMessagesLoaded('s1')

    expect(pageCalls).toBe(before + 1)
    expect(sessionStore.getSession('s1')!.messages).toHaveLength(3)
    expect(sessionStore.isMessagesLoaded('s1')).toBe(true)
  })
})
