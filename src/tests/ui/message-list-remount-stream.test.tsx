/**
 * 「会话运行中，从轨迹切回对话，消息列表没有停在最下方」的守卫用例。
 *
 * 现场（用户报）：会话正在跑（流式输出），切到「轨迹」再切回「对话」，列表停在中段，
 * 不再贴底；空闲时切来切去没事 —— **只有运行过程中才会**。
 *
 * 为什么会「只有运行中」：切轨迹会把 `ChatMessageList` **卸载**，切回来是重新挂载。
 * 重新挂载后的贴底由 `settleToBottom` 负责，而它分两条路（`use-scroll-controller.ts`）：
 * - 空闲：先滚一次，再每 50ms 轮询布局稳定、稳定后**再滚一次**（`scrollToIndex(末行, {align:'end'})`）；
 * - 运行中：只滚那一次就返回（流式高度永远不稳定，等不到「稳定」）。
 * 于是运行中能不能贴底，全押在这**一条** `scrollToIndex` 命令上。
 *
 * 这条命令会被我们自己的 `userTookOverScroll` 掐死（修前）：
 * - 命令要去的目标按估值算（`scrollToIndex` → `getOffsetForIndex`），写下去是「估值底部」；
 * - 紧接着行挂载、从估值（120）换成实测（这里 300 / 600 / 3000），总高一路涨；
 * - 这期间的 `scroll` 事件（读回的是**上一次写下去的那个偏移**）一到，`userTookOverScroll`
 *   拿它去比「此刻的目标」—— 修前目标取的是目标行的 `start`（行首，不是贴底要对齐的行尾），
 *   长末行时能差好几屏 → 当成「用户接管」→ `abandonPendingScroll` 把命令作废；
 * - 命令没了、又还没贴到底（离底部远 > 120）→ 贴底跟随（`wasAtEnd`）也不接管 → 永远停在中段。
 *
 * 守两条（修前都红）：
 * 1. 流式中重挂后停在最下方（不依赖「行高刚好等于估值」）；
 * 2. 重挂后继续流式增长（行高一直在长）仍跟到底。
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { runInAction } from 'mobx'
import type { Message, Session } from '@/types'

// 气泡本身与本用例无关（只关心行高与滚动位置）
vi.mock('@/ui/pages/chat/components/message/message-bubble', () => ({
  default: ({ message }: { message: Message }) => (
    <div className="bubble" data-id={message.id} />
  ),
}))
// monaco 在 happy-dom 里跑不起来（它的入口 import 了 `@mono-codicon/codicon.css`）
vi.mock('@/monaco/setupMonaco', () => ({
  monaco: { editor: { tokenize: (): unknown[] => [] } },
  virlenDarkTheme: { rules: [] as unknown[] },
}))
vi.mock('@/ui/pages/chat/components/message/code-block', () => ({
  toMonacoLang: (): string | undefined => undefined,
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  default: ({ children }: any) => <pre>{children}</pre>,
}))

import ChatMessageList from '@/ui/pages/chat/components/message/message-list'
import {
  chatState,
  sessionStore,
  settingsState,
  updateSessionRuntime,
} from '@/ui/store'

;(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT =
  true

/** 可控的 RO：本用例不需要它回调（只求「存在」） */
class FakeResizeObserver {
  observe(): void {}
  unobserve(): void {}
  disconnect(): void {}
}
;(globalThis as unknown as { ResizeObserver: unknown }).ResizeObserver =
  FakeResizeObserver

const SESSION = 's-remount-stream'
const VIEWPORT = 600
/** 每行实测高度（按行下标；用例可改） */
let rowHeights: number[] = []

const RECT = {
  x: 0,
  y: 0,
  top: 0,
  left: 0,
  right: 800,
  bottom: VIEWPORT,
  width: 800,
  height: VIEWPORT,
  toJSON: () => ({}),
} as DOMRect
Element.prototype.getBoundingClientRect = () => RECT

/** 写 scrollTop 之后，像浏览器一样在**下一拍宏任务**（早于 rAF）补发 scroll 事件 */
function dispatchScrollSoon(el: Element): void {
  setTimeout(() => {
    if (el.isConnected) el.dispatchEvent(new Event('scroll'))
  }, 0)
}

/** happy-dom 的 scrollTop 不夹取：按浏览器语义夹到 [0, max]，变了才派发 scroll */
function writeScrollTop(el: HTMLElement, top: number): void {
  const max = Math.max(0, el.scrollHeight - el.clientHeight)
  const next = Math.min(Math.max(0, top), max)
  const before = el.scrollTop
  el.scrollTop = next
  if (next !== before) dispatchScrollSoon(el)
}

// 浏览器里 `elementScroll` 走的是 `scrollTo`
Element.prototype.scrollTo = function (
  this: Element,
  options?: ScrollToOptions | number,
): void {
  if (typeof options === 'object' && options && typeof options.top === 'number') {
    writeScrollTop(this as HTMLElement, options.top)
  }
}
Object.defineProperty(HTMLElement.prototype, 'clientHeight', {
  configurable: true,
  get: () => VIEWPORT,
})
Object.defineProperty(HTMLElement.prototype, 'clientWidth', {
  configurable: true,
  get: () => 800,
})
Object.defineProperty(HTMLElement.prototype, 'scrollHeight', {
  configurable: true,
  get(this: HTMLElement) {
    if (this.classList?.contains('chat-messages-container')) {
      // 自洽：DOM 内容高 = 虚拟 sizer 的高度（`.vm-list` 的 inline height）
      const sizer = this.querySelector('.vm-list') as HTMLElement | null
      const h = sizer ? parseFloat(sizer.style.height) || 0 : 0
      return Math.max(VIEWPORT, h)
    }
    return VIEWPORT
  },
})
Object.defineProperty(HTMLElement.prototype, 'offsetHeight', {
  configurable: true,
  get(this: HTMLElement) {
    if (this.classList?.contains('message-item-wrap')) {
      const idx = Number(this.dataset.index ?? -1)
      return idx >= 0 && rowHeights[idx] !== undefined ? rowHeights[idx] : 300
    }
    return VIEWPORT
  },
})
Object.defineProperty(HTMLElement.prototype, 'offsetWidth', {
  configurable: true,
  get: () => 800,
})

function makeMessages(n: number): Message[] {
  return Array.from({ length: n }, (_, i) => ({
    id: `m${i}`,
    role: i % 2 === 0 ? 'user' : 'assistant',
    content: `第 ${i} 条`,
    timestamp: i,
    ...(i === n - 1 ? { streaming: true } : {}),
  })) as Message[]
}

function makeSession(messages: Message[]): Session {
  return {
    id: SESSION,
    title: 't',
    messages,
    providerConfigId: 'p',
    modelId: 'm',
    systemPrompt: '',
    params: { temperature: 0.7, topP: 1, maxTokens: 1000, stream: true },
    createdAt: 0,
    updatedAt: 0,
    pinned: false,
    tags: [],
  }
}

let messages: Message[] = []
let host: HTMLDivElement | null = null
let root: Root | null = null

/** 挂载对话列表（= 平时打开会话 / 从轨迹切回对话） */
function mount(): HTMLDivElement {
  host = document.createElement('div')
  document.body.appendChild(host)
  root = createRoot(host)
  act(() => {
    root!.render(
      <ChatMessageList
        messages={messages}
        setMessages={() => {}}
        setText={() => {}}
      />,
    )
  })
  return host.querySelector('.chat-messages-container') as HTMLDivElement
}

/** 卸载对话列表（= 切到轨迹，`ChatMessages` 换返回树） */
function unmount(): void {
  act(() => root?.unmount())
  root = null
  host?.remove()
  host = null
}

/** 等 n 拍（happy-dom 的 rAF ≈ 16ms 一拍） */
async function nextFrames(n: number): Promise<void> {
  await act(async () => {
    for (let i = 0; i < n; i++) await new Promise((r) => setTimeout(r, 20))
  })
}

function distanceToBottom(list: HTMLDivElement): number {
  return list.scrollHeight - list.clientHeight - list.scrollTop
}

beforeEach(() => {
  messages = makeMessages(20)
  rowHeights = Array.from({ length: 20 }, () => 300)
  settingsState.setValue('hideToolCallThink', true)
  runInAction(() => {
    sessionStore.value.sessions = [makeSession(messages)]
    sessionStore.value.messagePaging = {}
  })
  chatState.setValue('currentSessionId', SESSION)
  // 会话正在跑（流式输出中）—— 用户报的「只有运行中才会」就指它
  updateSessionRuntime(SESSION, { working: true, paused: false })
})

afterEach(() => {
  unmount()
  document.body.innerHTML = ''
})

describe('消息列表：运行中从轨迹切回对话仍停在最下方', () => {
  it('切轨迹（卸载）再切回（重挂）：贴底（行高 > 估值，目标一路在涨）', async () => {
    const first = mount()
    await nextFrames(6)
    expect(distanceToBottom(first)).toBeLessThanOrEqual(120)

    unmount()
    const second = mount()
    await nextFrames(10)

    expect(distanceToBottom(second)).toBeLessThanOrEqual(120)
  })

  it('重挂后继续流式增长（行高不一、末行 300→3000）：一直跟到底', async () => {
    messages = makeMessages(40)
    runInAction(() => {
      sessionStore.value.sessions = [makeSession(messages)]
    })
    rowHeights = Array.from({ length: 40 }, (_, i) => 200 + (i % 5) * 150)
    const first = mount()
    await nextFrames(6)
    expect(distanceToBottom(first)).toBeLessThanOrEqual(120)

    unmount()
    rowHeights[39] = 300
    const second = mount()
    await nextFrames(1)
    for (let i = 1; i <= 40; i++) {
      rowHeights[39] = 300 + i * 80
      messages = messages.map((m, idx) =>
        idx === messages.length - 1 ? { ...m, content: 'x'.repeat(i) } : m,
      )
      act(() => {
        root!.render(
          <ChatMessageList
            messages={messages}
            setMessages={() => {}}
            setText={() => {}}
          />,
        )
      })
      await nextFrames(1)
    }
    await nextFrames(4)

    expect(distanceToBottom(second)).toBeLessThanOrEqual(120)
  })
})
