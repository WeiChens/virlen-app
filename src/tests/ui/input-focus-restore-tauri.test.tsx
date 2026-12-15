/**
 * 聊天输入框：**Tauri 窗口焦点事件**那条耳朵。
 *
 * 为什么单独一个文件：要把 `@tauri-apps/api/window` 换成带 `onFocusChanged` 的 mock，
 * 而 `vi.mock` 是文件级的 —— 混在 `input-focus-restore.test.tsx` 里会把那 4 条「纯 DOM」
 * 用例的模拟条件也一起改掉。
 *
 * 场景（真机最常见的那条）：离开窗口后 WebView2 把焦点清掉，而**回到窗口时 DOM 的
 * `window focus` 压根不来**（webview 子窗口没拿回键盘焦点，Chromium 就不会派发）——
 * 只靠 DOM 那条耳朵的写法在这种情况下是聋的，v1/v3 就栽在这儿。所以本用例全程
 * **不派发** `window` 的 focus/blur，只投 Tauri 的窗口焦点事件。
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import ChatInput from '@/ui/pages/chat/components/input'
import { initDefaultAgent } from '@/services/agent-service'

;(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true

// 收集 hook 注册进来的窗口焦点回调（vi.mock 会被提升到文件顶部，只能走 vi.hoisted）
const { focusHandlers } = vi.hoisted(() => ({
  focusHandlers: [] as Array<(e: { payload: boolean }) => void>,
}))

vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: vi.fn(() => ({
    show: vi.fn(),
    hide: vi.fn(),
    isFocused: vi.fn(() => Promise.resolve(true)),
    isMinimized: vi.fn(() => Promise.resolve(false)),
    isVisible: vi.fn(() => Promise.resolve(true)),
    unminimize: vi.fn(() => Promise.resolve()),
    setFocus: vi.fn(() => Promise.resolve()),
    requestUserAttention: vi.fn(() => Promise.resolve()),
    onFocusChanged: (cb: (e: { payload: boolean }) => void) => {
      focusHandlers.push(cb)
      return Promise.resolve(() => {
        const idx = focusHandlers.indexOf(cb)
        if (idx >= 0) focusHandlers.splice(idx, 1)
      })
    },
  })),
  UserAttentionType: { Critical: 1, Informational: 2 },
}))

beforeEach(() => {
  document.body.innerHTML = ''
  focusHandlers.length = 0
})

afterEach(() => {
  vi.restoreAllMocks()
})

async function renderInput() {
  // 输入框里带 Agent 选择器，它要求默认 Agent 已就位（真实启动流程在 main.ts 里做）
  await initDefaultAgent()
  const host = document.createElement('div')
  document.body.appendChild(host)
  const root = createRoot(host)
  await act(async () => {
    root.render(<ChatInput onSend={() => {}} />)
  })
  // onFocusChanged 的注册是异步的（hook 里 `void ... .then(...)`），等它落地
  await act(async () => {
    await Promise.resolve()
  })
  return {
    root,
    textarea: host.querySelector('textarea') as HTMLTextAreaElement,
  }
}

/** 让 hook 里的重试（setTimeout）都跑完 */
async function settle() {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 100))
  })
}

describe('聊天输入框：靠 Tauri 窗口焦点事件还焦点', () => {
  it('DOM 的 window focus 不来时，窗口焦点事件也要把焦点还回去', async () => {
    const { root, textarea } = await renderInput()
    expect(document.activeElement).toBe(textarea)
    expect(focusHandlers.length).toBeGreaterThan(0)

    // 切走：WebView2 清掉 DOM 焦点，但**不派发** window blur/focus
    await act(async () => {
      textarea.blur()
    })
    expect(document.activeElement).not.toBe(textarea)

    // 切回来：只有 Tauri 的窗口焦点事件
    await act(async () => {
      for (const cb of [...focusHandlers]) cb({ payload: true })
    })
    expect(document.activeElement).toBe(textarea)

    await settle()
    expect(document.activeElement).toBe(textarea)
    await act(async () => root.unmount())
  })

  it('焦点已经挪到别的控件 → 窗口焦点事件不抢', async () => {
    const { root, textarea } = await renderInput()
    const other = document.createElement('input')
    document.body.appendChild(other)

    await act(async () => {
      other.focus()
    })
    await settle()

    await act(async () => {
      for (const cb of [...focusHandlers]) cb({ payload: false })
      for (const cb of [...focusHandlers]) cb({ payload: true })
    })
    expect(document.activeElement).not.toBe(textarea)

    await act(async () => root.unmount())
  })

  it('payload=false（离开窗口）不动焦点', async () => {
    const { root, textarea } = await renderInput()

    await act(async () => {
      textarea.blur()
    })
    await act(async () => {
      for (const cb of [...focusHandlers]) cb({ payload: false })
    })
    expect(document.activeElement).not.toBe(textarea)

    await act(async () => root.unmount())
  })
})
