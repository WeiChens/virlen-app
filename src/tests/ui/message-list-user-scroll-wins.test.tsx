/**
 * 「用户自己动手之后，列表不能再把位置拽回去」的守卫用例。
 *
 * 症状（真机）：AI 回复期间切到别的窗口，切回来时回复已经结束；这时往上滚看前面的内容，
 * 位置会**抽搐着被拉回原处**（几秒内反复）。
 *
 * 成因：虚拟库把「滚到某处」当成一个**持续追的目标**（`scrollState`）——之后最多 5s 内，
 * 每次内容总高变化都会重发一次目标（`reconcileScroll`），而贴底的目标就是「滚到底部」。
 * 库不会因为用户滚动就放弃目标，必须我们自己请它放弃（见 `abandonPendingScroll`）。
 *
 * 守两条：
 * 1. **切回窗口的复位不留下待追目标**：贴底复位只写一次 scrollTop，不走库的滚动命令；
 * 2. **用户一动手就作废待追目标**：贴底跟随（`followOnAppend`）留下的那个也一样。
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

const SESSION = 's-user-scroll-wins'
const VIEWPORT = 600
/** 单行估算高度（行没布局时库按它占位，见 `measureRowHeight`） */
const ROW = 120
/** 内容高度（`.chat-messages-container` 的 scrollHeight） */
let contentHeight = 0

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
// 浏览器里 `elementScroll` 走的是 `scrollTo`；happy-dom 的 scrollTo 语义不同，这里统一成「写 scrollTop」
Element.prototype.scrollTo = function (
  this: Element,
  options?: ScrollToOptions | number,
): void {
  if (typeof options === 'object' && options && typeof options.top === 'number') {
    ;(this as HTMLElement).scrollTop = options.top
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
    if (this.classList?.contains('chat-messages-container')) return contentHeight
    // 行：0 = 还没布局 → 库里按估算值占位（见 `measureRowHeight`）
    return this.classList?.contains('message-item-wrap') ? 0 : VIEWPORT
  },
})
Object.defineProperty(HTMLElement.prototype, 'offsetHeight', {
  configurable: true,
  get(this: HTMLElement) {
    return this.classList?.contains('message-item-wrap') ? 0 : VIEWPORT
  },
})

function makeMessages(): Message[] {
  return Array.from({ length: 20 }, (_, i) => ({
    id: `m${i}`,
    role: i % 2 === 0 ? 'user' : 'assistant',
    content: `第 ${i} 条`,
    timestamp: i,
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
    params: { temperature: 0.7, topP: 1, maxTokens: 1000, stream: false },
    createdAt: 0,
    updatedAt: 0,
    pinned: false,
    tags: [],
  }
}

let currentMessages: Message[] = []
let container: HTMLDivElement | null = null
let root: Root | null = null

function render(): void {
  root!.render(
    <ChatMessageList
      messages={currentMessages}
      setMessages={() => {}}
      setText={() => {}}
    />,
  )
}

/** 挂载并返回滚动容器 + 内容总高（虚拟 sizer 的高度，用作自洽的 scrollHeight） */
function mount(): { list: HTMLDivElement; total: number } {
  container = document.createElement('div')
  document.body.appendChild(container)
  root = createRoot(container)
  act(() => render())
  const list = container.querySelector('.chat-messages-container') as HTMLDivElement
  const sizer = container.querySelector('.vm-list') as HTMLElement
  return { list, total: parseFloat(sizer.style.height) }
}

/** 追加一条消息（模拟贴底跟随时的新条目），内容总高同步长一行 */
function pushMessage(msg: Message): void {
  currentMessages = [...currentMessages, msg]
  contentHeight += ROW
  act(() => render())
}

function scrollToEl(list: HTMLDivElement, top: number): void {
  act(() => {
    list.scrollTop = top
    list.dispatchEvent(new Event('scroll'))
  })
}

/** 用户动手（滚轮）：只发信号，位置由用例自己写 */
function wheel(list: HTMLDivElement): void {
  act(() => {
    list.dispatchEvent(new WheelEvent('wheel'))
  })
}

/** 等 rAF 跑几帧（happy-dom 的 rAF ≈ 16ms 一拍） */
async function nextFrames(n = 3): Promise<void> {
  await act(async () => {
    for (let i = 0; i < n; i++) await new Promise((r) => setTimeout(r, 20))
  })
}

beforeEach(() => {
  currentMessages = makeMessages()
  settingsState.setValue('hideToolCallThink', true)
  runInAction(() => {
    sessionStore.value.sessions = [makeSession(currentMessages)]
    sessionStore.value.messagePaging = {}
  })
  chatState.setValue('currentSessionId', SESSION)
  /*
   * 会话处于「流式回复中」：切会话的贴底稳定（50ms×N 轮询）会直接跳过，
   * 免得本用例为等它白花 260ms（口径见 `settleToBottom`）。
   */
  updateSessionRuntime(SESSION, { working: true, paused: false })
})

afterEach(() => {
  if (root) {
    act(() => root!.unmount())
    root = null
  }
  container?.remove()
  container = null
  document.body.innerHTML = ''
})

describe('消息列表：用户上滚之后位置不能被抢回去', () => {
  it('切回窗口复位后拖滚动条上翻（只有 scroll 事件）：内容随后改高，位置原地不动', async () => {
    const { list, total } = mount()
    // 自洽：DOM 内容高 = 虚拟 sizer 高，否则「离底部多远」两套口径会对不上
    contentHeight = total
    const bottom = total - VIEWPORT
    await nextFrames(1)
    scrollToEl(list, bottom)
    expect(list.scrollTop).toBe(bottom)

    // 切到别的窗口期间 AI 还在写：内容一路变高，scrollTop 留在原处（没人滚）
    contentHeight = total + 800
    // 切回来：focus → 复位窗口发现「离底部很远」→ 追到新的底部
    act(() => {
      window.dispatchEvent(new Event('focus'))
    })
    await nextFrames(3)
    expect(list.scrollTop).toBe(bottom + 800)

    // 用户上翻 —— 拽滚动条只会有 scroll 事件（没有 wheel / pointerdown 这类「动手信号」）
    const reading = bottom + 800 - 1000
    scrollToEl(list, reading)

    // 上翻途中/之后有行被实测得更矮/更高 → 内容总高变化
    // （真机上这发生在库把新挂载的行从「估算」换成「实测」时）
    contentHeight = total + 1100
    await nextFrames(4)

    // 位置必须留在用户停下的地方：不能被抓去新的底部（bottom + 1100）
    expect(list.scrollTop).toBe(reading)
  })

  it('贴底跟随留下的「追底」目标：用户一上滚就作废', async () => {
    const { list, total } = mount()
    contentHeight = total
    const bottom = total - VIEWPORT
    await nextFrames(1)
    scrollToEl(list, bottom)

    // 贴在底部时追加一条消息：库的 followOnAppend 会留下一个「滚到底部」的目标
    pushMessage({
      id: 'm-new',
      role: 'assistant',
      content: '新回复',
      timestamp: 20,
    } as Message)
    await nextFrames(2)
    expect(list.scrollTop).toBe(bottom + ROW)

    // 用户上滚（位置离底部很远）
    wheel(list)
    const reading = bottom + ROW - 800
    scrollToEl(list, reading)

    // 之后再改高：待追目标必须已经作废，不能把用户拽回去
    contentHeight += 300
    await nextFrames(4)
    expect(list.scrollTop).toBe(reading)
  })
})
