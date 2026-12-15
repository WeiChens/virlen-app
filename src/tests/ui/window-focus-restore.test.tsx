/**
 * 全局还焦点：切窗回来把 DOM 焦点还给「离开窗口前最后聚焦的控件」（任意输入框 / 按钮）。
 *
 * 背景（§11.131 / §11.133）：Windows 上切窗回来，wry 在顶层窗口的 `WM_SETFOCUS` 里调
 * WebView2 的 `MoveFocus(PROGRAMMATIC)`，把 DOM 焦点从原控件挪到页面第一个可聚焦元素
 * （聊天页 = 侧栏「用量统计」按钮）。旧版只给聊天输入框（textarea）装了还焦点，设置页之类的
 * 输入框全被跳过 → 焦点照样跳到按钮上。现在 `useWindowFocusRestore()` 挂在 App 上，管
 * 「最后聚焦的任意控件」。
 *
 * 守这几条：
 *   1. 任意输入框（非聊天输入框）在焦点上 → 切窗回来还给它（带重试窗口）；
 *   2. 宿主把焦点挪到别的控件（第一个可聚焦元素）→ 抢回原控件（不管激活时 DOM 焦点丢没丢）；
 *   3. 用户自己点了 / 敲了别的控件 → 不抢；
 *   4. 页面内把焦点挪到新控件 → 回来还给新控件（不是旧的那个）；
 *   5. 离开期间别的控件拿到焦点（弹窗 / 另一个输入框）→ 回来是它；
 *   6. 连续切窗（中间不输入）→ 每次都还回原控件；
 *   7. 没聚焦过任何控件 / 目标已被移除 → 不抢、不报错；
 *   8. ⚠️ 判据不许用 `document.hasFocus()`：本用例**不模拟**它（恒 true），逻辑仍要正确 ——
 *      WebView2 里它在窗口失焦后不一定变，拿它判会把切窗当成页面内挪走焦点；
 *   9. 契约：全局 hook 挂在 App 上，聊天输入框不再单独挂（别又退回「只管 textarea」）。
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { existsSync, readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { useWindowFocusRestore } from '@/ui/hooks/useWindowFocusRestore'

;(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true

const ROOT = process.cwd()

let root: Root | null = null
let host: HTMLElement | null = null

/** 挂一个只调全局 hook 的空组件（App 里就是这么挂的） */
async function renderGlobalHook() {
  host = document.createElement('div')
  document.body.appendChild(host)
  root = createRoot(host)
  function Probe(): null {
    useWindowFocusRestore()
    return null
  }
  await act(async () => {
    root!.render(<Probe />)
  })
}

beforeEach(() => {
  document.body.innerHTML = ''
})

afterEach(async () => {
  if (root) {
    await act(async () => root!.unmount())
  }
  root = null
  host = null
  document.body.innerHTML = ''
  vi.restoreAllMocks()
})

function appendInput(label: string): HTMLInputElement {
  const el = document.createElement('input')
  el.setAttribute('aria-label', label)
  document.body.appendChild(el)
  return el
}

function appendButton(text: string): HTMLButtonElement {
  const b = document.createElement('button')
  b.textContent = text
  document.body.appendChild(b)
  return b
}

const focus = (el: HTMLElement) =>
  act(async () => {
    el.focus()
  })

/** 模拟「切到别的窗口」：WebView2 把 DOM 焦点清掉（焦点回 body） */
const leaveWindow = (el: HTMLElement) =>
  act(async () => {
    el.blur()
  })

/** 模拟「切回窗口」（DOM 那条耳朵） */
const backToWindow = () =>
  act(async () => {
    window.dispatchEvent(new Event('focus'))
  })

/** 宿主在还焦点之后几毫秒把焦点挪走（真机：侧栏「用量统计」按钮） */
async function hostMovesFocus(button: HTMLElement, afterMs = 5) {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, afterMs))
    button.focus()
  })
}

/** 让 hook 里的重试（setTimeout）都跑完 */
async function settle() {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 100))
  })
}

describe('全局还焦点：切窗回来还给最后聚焦的控件', () => {
  it('设置页这类输入框在焦点上 → 切窗回来焦点还在它上面', async () => {
    await renderGlobalHook()
    const input = appendInput('设置项')
    await focus(input)
    await leaveWindow(input)
    expect(document.activeElement).not.toBe(input)

    await backToWindow()
    expect(document.activeElement).toBe(input)

    await settle()
    expect(document.activeElement).toBe(input)
  })

  it('切回来宿主把焦点挪到第一个可聚焦元素（用量统计按钮）→ 抢回原输入框', async () => {
    await renderGlobalHook()
    const input = appendInput('设置项')
    const button = appendButton('用量统计')
    await focus(input)
    await leaveWindow(input)

    await backToWindow()
    await hostMovesFocus(button)
    await settle()
    expect(document.activeElement).toBe(input)
  })

  it('切回来时 DOM 焦点没丢（Chromium 自己还了）→ 宿主再挪走也抢回来', async () => {
    await renderGlobalHook()
    const input = appendInput('设置项')
    const button = appendButton('用量统计')
    await focus(input)
    // 真机日志里的样子：不失焦直接切回来 → 先 focusin 原控件，~7ms 后宿主挪走
    await backToWindow()
    await hostMovesFocus(button)
    await settle()
    expect(document.activeElement).toBe(input)
  })

  it('刚切回来用户自己点了别的控件 → 不抢回来', async () => {
    await renderGlobalHook()
    const input = appendInput('设置项')
    const button = appendButton('用量统计')
    await focus(input)
    await leaveWindow(input)

    await backToWindow()
    await act(async () => {
      button.dispatchEvent(new Event('pointerdown', { bubbles: true }))
      button.focus()
    })
    await settle()
    expect(document.activeElement).toBe(button)
  })

  it('页面内把焦点挪到另一个输入框 → 切窗回来还给新的那个', async () => {
    await renderGlobalHook()
    const a = appendInput('A')
    const b = appendInput('B')
    await focus(a)
    await focus(b)

    await leaveWindow(b)
    await backToWindow()
    expect(document.activeElement).toBe(b)

    await settle()
    expect(document.activeElement).toBe(b)
  })

  it('离开期间别的控件拿到焦点（弹窗 / 另一个输入框）→ 回来是它，不抢回旧控件', async () => {
    await renderGlobalHook()
    const a = appendInput('A')
    await focus(a)
    await leaveWindow(a)
    const modalInput = appendInput('弹窗输入框')
    await focus(modalInput)

    await backToWindow()
    await settle()
    expect(document.activeElement).toBe(modalInput)
  })

  it('连续切窗（中间不输入）→ 每次都还回原控件', async () => {
    await renderGlobalHook()
    const input = appendInput('设置项')
    const button = appendButton('用量统计')
    await focus(input)

    for (let i = 0; i < 2; i++) {
      await leaveWindow(input)
      await backToWindow()
      await hostMovesFocus(button)
      await settle()
      expect(document.activeElement).toBe(input)
    }
  })

  it('没聚焦过任何控件（焦点本来就在 body）→ 切窗回来不抢', async () => {
    await renderGlobalHook()
    const button = appendButton('用量统计')
    await backToWindow()
    await hostMovesFocus(button)
    await settle()
    expect(document.activeElement).toBe(button)
  })

  it('目标控件已被移除 → 不报错、也不抢', async () => {
    await renderGlobalHook()
    const input = appendInput('设置项')
    const button = appendButton('用量统计')
    await focus(input)
    input.remove()

    await backToWindow()
    await hostMovesFocus(button)
    await settle()
    expect(document.activeElement).toBe(button)
  })

  it('契约：全局 hook 挂在 App 上，聊天输入框不再单独挂', () => {
    const app = readFileSync(resolve(ROOT, 'src/ui/App.tsx'), 'utf8')
    expect(app).toContain('useWindowFocusRestore()')
    const input = readFileSync(
      resolve(ROOT, 'src/ui/pages/chat/components/input/index.tsx'),
      'utf8',
    )
    expect(input).not.toContain("from './use-window-focus-restore'")
    expect(input).not.toMatch(/useWindowFocusRestore\s*\(/)
    expect(
      existsSync(
        resolve(
          ROOT,
          'src/ui/pages/chat/components/input/use-window-focus-restore.ts',
        ),
      ),
    ).toBe(false)
    expect(
      existsSync(resolve(ROOT, 'src/ui/hooks/useWindowFocusRestore.ts')),
    ).toBe(true)
  })
})
