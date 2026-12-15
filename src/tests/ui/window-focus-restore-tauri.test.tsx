/**
 * 全局还焦点：**Tauri 窗口焦点事件**那条耳朵。
 *
 * 为什么单独一个文件：要把 `@tauri-apps/api/window` 换成带 `onFocusChanged` 的 mock，
 * 而 `vi.mock` 是文件级的 —— 混在 `window-focus-restore.test.tsx` 里会把那边「纯 DOM」
 * 用例的模拟条件也一起改掉。
 *
 * 场景（真机最常见的那条）：离开窗口后 WebView2 把焦点清掉，而**回到窗口时 DOM 的
 * `window focus` 压根不来**（webview 子窗口没拿回键盘焦点，Chromium 就不会派发）——
 * 只靠 DOM 那条耳朵的写法在这种情况下是聋的，v1/v3 就栽在这儿。所以本用例全程
 * **不派发** `window` 的 focus/blur，只投 Tauri 的窗口焦点事件。
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'

;(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true

// 收集 hook 注册进来的窗口焦点回调（vi.mock 会被提升到文件顶部，只能走 vi.hoisted）
const { focusHandlers } = vi.hoisted(() => ({
  focusHandlers: [] as Array<(e: { payload: boolean }) => void>,
}))

vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: vi.fn(() => ({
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

import { useWindowFocusRestore } from '@/ui/hooks/useWindowFocusRestore'

let root: Root | null = null

beforeEach(() => {
  document.body.innerHTML = ''
  focusHandlers.length = 0
})

afterEach(async () => {
  if (root) {
    await act(async () => root!.unmount())
  }
  root = null
  document.body.innerHTML = ''
  vi.restoreAllMocks()
})

async function renderGlobalHook() {
  const host = document.createElement('div')
  document.body.appendChild(host)
  root = createRoot(host)
  function Probe(): null {
    useWindowFocusRestore()
    return null
  }
  await act(async () => {
    root!.render(<Probe />)
  })
  // onFocusChanged 的注册是异步的（hook 里 `void ... .then(...)`），等它落地
  await act(async () => {
    await Promise.resolve()
  })
  const input = document.createElement('input')
  document.body.appendChild(input)
  return input
}

/** 让 hook 里的重试（setTimeout）都跑完 */
async function settle() {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 100))
  })
}

describe('全局还焦点：靠 Tauri 窗口焦点事件', () => {
  it('DOM 的 window focus 不来时，窗口焦点事件也要把焦点还回去', async () => {
    const input = await renderGlobalHook()
    await act(async () => {
      input.focus()
    })
    expect(document.activeElement).toBe(input)
    expect(focusHandlers.length).toBeGreaterThan(0)

    // 切走：WebView2 清掉 DOM 焦点，但**不派发** window blur/focus
    await act(async () => {
      input.blur()
    })
    expect(document.activeElement).not.toBe(input)

    // 切回来：只有 Tauri 的窗口焦点事件
    await act(async () => {
      for (const cb of [...focusHandlers]) cb({ payload: true })
    })
    expect(document.activeElement).toBe(input)

    await settle()
    expect(document.activeElement).toBe(input)
  })

  it('焦点已经挪到别的控件（用户挪的）→ 窗口焦点事件还给当前控件，不抢回旧控件', async () => {
    const inputA = await renderGlobalHook()
    const inputB = document.createElement('input')
    document.body.appendChild(inputB)

    await act(async () => {
      inputA.focus()
    })
    await settle()
    await act(async () => {
      inputB.focus()
    })

    await act(async () => {
      for (const cb of [...focusHandlers]) cb({ payload: false })
      for (const cb of [...focusHandlers]) cb({ payload: true })
    })
    expect(document.activeElement).toBe(inputB)

    await settle()
    expect(document.activeElement).toBe(inputB)
  })

  it('payload=false（离开窗口）不动焦点', async () => {
    const input = await renderGlobalHook()
    await act(async () => {
      input.focus()
    })
    await act(async () => {
      input.blur()
    })
    await act(async () => {
      for (const cb of [...focusHandlers]) cb({ payload: false })
    })
    expect(document.activeElement).not.toBe(input)
  })
})
