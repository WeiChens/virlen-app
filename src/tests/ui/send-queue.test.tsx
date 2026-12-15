/**
 * 运行中排队输入（GUI）：
 *   1. `ui/store/queuedMessageStore`：按会话分桶的队列（FIFO / 取走 / 清理）；
 *   2. `services/chat/send-queue` 的两条通道：轮次边界注入（纯文本队首 → user 消息，落进消息流）
 *      与回合结束派发（交给 chat-view 注册的 sender）；
 *   3. 输入框：AI 回复中按 Enter 不再被吞（loading 时 handleSend 仍交给上层入队；压缩中仍拦住）；
 *   4. 排队条渲染与交互（点条目取回 / 点 ✕ 出队）。
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { sessionStore, updateSessionRuntime } from '@/ui/store'
import {
  dropQueuedMessages,
  enqueueQueuedMessage,
  getQueuedMessages,
  queuedMessageState,
  removeQueuedMessage,
  shiftQueuedMessage,
} from '@/ui/store/queuedMessageStore'
import {
  dispatchQueuedAfterRound,
  setQueuedMessageSender,
  takeQueuedMessageForBoundary,
} from '@/services/chat/send-queue'
import { QueueStrip } from '@/ui/pages/chat/components/input/queue-strip'
import { useInputHandlers } from '@/ui/pages/chat/components/input/use-input-handlers'

;(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true

function saveSession(id: string) {
  const now = Date.now()
  sessionStore.saveSession({
    id,
    title: id,
    messages: [],
    providerConfigId: 'p1',
    modelId: 'm1',
    systemPrompt: '',
    params: { temperature: 0, topP: 0, maxTokens: 0, stream: true },
    createdAt: now,
    updatedAt: now,
    pinned: false,
    tags: [],
  })
}

beforeEach(() => {
  sessionStore.clear()
  queuedMessageState.clear()
})

afterEach(() => {
  setQueuedMessageSender(null)
  sessionStore.clear()
  queuedMessageState.clear()
})

async function render(node: React.ReactNode) {
  const host = document.createElement('div')
  document.body.appendChild(host)
  const root = createRoot(host)
  await act(async () => {
    root.render(node)
  })
  return { host, root }
}

/** 卸载也要进 act：否则 React 会报「update to Root was not wrapped in act」 */
async function unmount(root: ReturnType<typeof createRoot>) {
  await act(async () => {
    root.unmount()
  })
}

// ───────────────────────── 1. 队列 store ─────────────────────────

describe('queuedMessageStore —— 按会话分桶的 FIFO 队列', () => {
  it('入队按顺序排；shift 取队首；remove 取走指定条目；drop 清理会话', () => {
    enqueueQueuedMessage('s1', { content: '一' })
    enqueueQueuedMessage('s1', { content: '二' })
    enqueueQueuedMessage('s2', { content: '别的会话' })
    expect(getQueuedMessages('s1').map((x) => x.content)).toEqual(['一', '二'])
    expect(getQueuedMessages('s2')).toHaveLength(1)

    expect(shiftQueuedMessage('s1')?.content).toBe('一')
    expect(getQueuedMessages('s1').map((x) => x.content)).toEqual(['二'])

    const hit = removeQueuedMessage('s1', getQueuedMessages('s1')[0].id)
    expect(hit?.content).toBe('二')
    expect(getQueuedMessages('s1')).toEqual([])
    // 空队列不占键（不给已删会话留残渣）
    expect('s1' in queuedMessageState.value.queues).toBe(false)

    dropQueuedMessages(['s2'])
    expect(getQueuedMessages('s2')).toEqual([])
  })

  it('带附件 / 迭代目标的条目原样保留字段（派发时要交给 doSend）', () => {
    const img = { id: 'i1', url: 'data:image/png;base64,AA' }
    const item = enqueueQueuedMessage('s1', {
      content: '看图',
      images: [img],
      goal: '做完',
    })
    expect(item.id).toBeTruthy()
    expect(getQueuedMessages('s1')[0].images).toEqual([img])
    expect(getQueuedMessages('s1')[0].goal).toBe('做完')
  })
})

// ───────────────────────── 2. 轮次边界注入 ─────────────────────────

describe('takeQueuedMessageForBoundary —— 工具轮次边界注入纯文本队首', () => {
  it('纯文本队首：出队并返回一条 user 消息，同时落进会话消息流', () => {
    saveSession('s1')
    enqueueQueuedMessage('s1', { content: '改用另一个方案' })
    enqueueQueuedMessage('s1', { content: '下一条' })

    const injected = takeQueuedMessageForBoundary('s1')
    expect(injected).toHaveLength(1)
    expect(injected[0].role).toBe('user')
    expect(injected[0].content).toBe('改用另一个方案')
    // 队首已出队，第二条留给下一次
    expect(getQueuedMessages('s1').map((x) => x.content)).toEqual(['下一条'])
    // 消息流里立刻看得见
    const messages = sessionStore.getSession('s1')!.messages
    expect(messages).toHaveLength(1)
    expect(messages[0].id).toBe(injected[0].id)
  })

  it('带附件 / 带迭代目标的队首不注入（留给回合结束后的完整发送），队列原样保留', () => {
    saveSession('s1')
    enqueueQueuedMessage('s1', {
      content: '带图',
      images: [{ id: 'i1', url: 'data:image/png;base64,AA' }],
    })
    enqueueQueuedMessage('s1', { content: '排在后面的纯文本' })
    expect(takeQueuedMessageForBoundary('s1')).toEqual([])
    // 不越过队首：后面的纯文本也不注入（保序）
    expect(getQueuedMessages('s1')).toHaveLength(2)

    queuedMessageState.clear()
    enqueueQueuedMessage('s1', { content: '带目标', goal: '跑通测试' })
    expect(takeQueuedMessageForBoundary('s1')).toEqual([])
    expect(getQueuedMessages('s1')).toHaveLength(1)
  })

  it('队空 → 空数组', () => {
    expect(takeQueuedMessageForBoundary('s-none')).toEqual([])
  })
})

// ───────────────────────── 3. 回合结束后派发 ─────────────────────────

describe('dispatchQueuedAfterRound —— 本轮正常跑完后取队首派发', () => {
  it('空闲时取队首交给 sender，其余留队', () => {
    enqueueQueuedMessage('s1', { content: '一' })
    enqueueQueuedMessage('s1', { content: '二' })
    const sender = vi.fn()
    setQueuedMessageSender(sender)

    expect(dispatchQueuedAfterRound('s1')).toBe(true)
    expect(sender).toHaveBeenCalledTimes(1)
    expect(sender.mock.calls[0][0]).toBe('s1')
    expect(sender.mock.calls[0][1].content).toBe('一')
    expect(getQueuedMessages('s1').map((x) => x.content)).toEqual(['二'])
  })

  it('会话还在忙 / 暂停 / 压缩中 → 不派发（队列保留）', () => {
    for (const patch of [
      { working: true },
      { preparing: true },
      { paused: true },
      { compacting: true },
    ]) {
      sessionStore.clear()
      queuedMessageState.clear()
      saveSession('s1')
      updateSessionRuntime('s1', patch)
      enqueueQueuedMessage('s1', { content: '一' })
      const sender = vi.fn()
      setQueuedMessageSender(sender)
      expect(dispatchQueuedAfterRound('s1'), JSON.stringify(patch)).toBe(false)
      expect(sender).not.toHaveBeenCalled()
      expect(getQueuedMessages('s1')).toHaveLength(1)
    }
  })

  it('没有注册 sender / 队空 → 不派发，队列保留', () => {
    saveSession('s1')
    enqueueQueuedMessage('s1', { content: '一' })
    setQueuedMessageSender(null)
    expect(dispatchQueuedAfterRound('s1')).toBe(false)
    expect(getQueuedMessages('s1')).toHaveLength(1)
  })
})

// ───────────────────────── 4. 输入框：loading 时 Enter 不吞 ─────────────────────────

function SendHarness({
  loading,
  compacting = false,
  onSend,
}: {
  loading: boolean
  compacting?: boolean
  onSend: (content: string) => void
}) {
  const [value, setValue] = useState('排队的一句话')
  const handlers = useInputHandlers({
    sessionId: 's-hook',
    value,
    setValue,
    cursorPos: 0,
    setCursorPos: () => {},
    textareaRef: { current: null },
    images: [],
    files: [],
    quotes: [],
    skills: [],
    goal: '',
    disabled: false,
    loading,
    compacting,
    onSend: (content) => onSend(content),
    clearImages: () => {},
    clearFiles: () => {},
    clearQuotes: () => {},
    clearSkills: () => {},
    setGoal: () => {},
    setGoalExpanded: () => {},
    removeQuote: () => {},
    removeFile: () => {},
    removeImage: () => {},
    addImages: async () => {},
    acceptClipboardFiles: async () => false,
    pasteSeenRef: { current: false },
    setIsDragOver: () => {},
    fileInputRef: { current: null },
    closeAutocomplete: () => {},
  })
  return (
    <button id="send-btn" type="button" onClick={() => handlers.handleSend()}>
      send
    </button>
  )
}

async function clickButton(host: HTMLElement, selector: string) {
  await act(async () => {
    ;(host.querySelector(selector) as HTMLButtonElement).click()
  })
}

describe('useInputHandlers.handleSend —— AI 回复中仍然交给上层（入队），压缩中才拦', () => {
  it('loading=true：handleSend 仍调 onSend（上层据此入队，而不是把这句话丢掉）', async () => {
    const onSend = vi.fn()
    const { host, root } = await render(
      <SendHarness loading onSend={onSend} />,
    )
    await clickButton(host, '#send-btn')
    expect(onSend).toHaveBeenCalledTimes(1)
    expect(onSend).toHaveBeenCalledWith('排队的一句话')
    await unmount(root)
  })

  it('compacting=true：不发送（保持旧口径：压缩中不排队）', async () => {
    const onSend = vi.fn()
    const { host, root } = await render(
      <SendHarness loading compacting onSend={onSend} />,
    )
    await clickButton(host, '#send-btn')
    expect(onSend).not.toHaveBeenCalled()
    await unmount(root)
  })
})

// ───────────────────────── 5. 排队条 ─────────────────────────

describe('QueueStrip —— 有内容才渲染；点条目取回，✕ 出队', () => {
  it('列出条目与附件计数；点条目回调 onRestore；点 ✕ 从队列移除', async () => {
    const first = enqueueQueuedMessage('s-strip', { content: '第一条' })
    enqueueQueuedMessage('s-strip', {
      content: '第二条',
      images: [{ id: 'i1', url: 'data:image/png;base64,AA' }],
    })

    const onRestore = vi.fn()
    const { host, root } = await render(
      <QueueStrip sessionId="s-strip" onRestore={onRestore} />,
    )
    expect(host.querySelectorAll('.queue-strip-item')).toHaveLength(2)
    expect(host.querySelector('.queue-strip-header')!.textContent).toContain(
      '排队 2 条',
    )
    expect(host.textContent).toContain('+1')

    await clickButton(host, '.queue-strip-text')
    expect(onRestore).toHaveBeenCalledWith(
      expect.objectContaining({ id: first.id, content: '第一条' }),
    )

    await clickButton(host, '.queue-strip-remove')
    expect(getQueuedMessages('s-strip').map((x) => x.content)).toEqual(['第二条'])
    await unmount(root)
  })

  it('队空 / 无会话 → 不渲染', async () => {
    const { host, root } = await render(
      <QueueStrip sessionId="s-empty" onRestore={() => {}} />,
    )
    expect(host.querySelector('.queue-strip')).toBeNull()
    await unmount(root)
  })
})
