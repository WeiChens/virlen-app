/**
 * 聊天输入框：切窗回来把焦点还给输入框。
 *
 * 背景：Windows 的 WebView2 在窗口失活后会把 webview 里的焦点丢掉，回到窗口时不还
 *（光标没了、接着敲的字没落点）→ `input/use-window-focus-restore.ts` 在窗口重新获得焦点时
 * 把它还回去。四条守卫：
 *   1. 离开窗口那一刻焦点在输入框（焦点落到 body）→ 回来还给它（带重试窗口，WebView2 的
 *      激活流程可能把刚还回去的焦点又清掉）；
 *   2. 页面内自己把焦点挪到别的控件（点侧栏 / Tab）→ 回来不抢；
 *   3. 离开期间已有别的元素拿到焦点（弹窗 / 另一个输入框）→ 回来也不抢；
 *   4. ⚠️ 判据不许用 `document.hasFocus()`：本用例**不模拟**它（恒 true），逻辑仍要正确 ——
 *      WebView2 里它在窗口失焦后不一定变，拿它判会把切窗当成页面内挪走焦点；
 *   5. 刚还完焦点、用户又没点没敲，焦点被宿主挪到别的控件（真机：还焦点后 ~9ms focusin 到
 *      侧栏「用量统计」按钮）→ 抢回来；但用户自己点了别的控件就不抢。
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import ChatInput from '@/ui/pages/chat/components/input'
import { initDefaultAgent } from '@/services/agent-service'

;(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true

beforeEach(() => {
  document.body.innerHTML = ''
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
  return {
    root,
    host,
    textarea: host.querySelector('textarea') as HTMLTextAreaElement,
  }
}

/** 模拟「切到别的窗口」：WebView2 把焦点清掉（焦点回 body） */
async function leaveWindow(target: HTMLElement) {
  await act(async () => {
    target.blur()
  })
}

/** 模拟「切回窗口」 */
async function backToWindow() {
  await act(async () => {
    window.dispatchEvent(new Event('focus'))
  })
}

/** 让 hook 里的重试（setTimeout）都跑完 */
async function settle() {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 100))
  })
}

describe('聊天输入框：切窗回来还焦点', () => {
  it('离开窗口时自己在焦点上 → 回来焦点还在输入框', async () => {
    const { root, textarea } = await renderInput()
    // 挂载就自动聚焦（输入框的既有行为）
    expect(document.activeElement).toBe(textarea)

    await leaveWindow(textarea)
    // WebView2 把 DOM 焦点清掉了（这就是 bug 的现场）
    expect(document.activeElement).not.toBe(textarea)

    await backToWindow()
    expect(document.activeElement).toBe(textarea)

    await settle()
    expect(document.activeElement).toBe(textarea)
    await act(async () => root.unmount())
  })

  it('回来后又被打回 body（WebView2 激活是异步的）→ 重试窗口把它拉回来', async () => {
    const { root, textarea } = await renderInput()
    await leaveWindow(textarea)

    await act(async () => {
      window.dispatchEvent(new Event('focus'))
      // 激活流程随后把刚还回去的焦点又清掉
      textarea.blur()
    })
    await settle()
    expect(document.activeElement).toBe(textarea)

    await act(async () => root.unmount())
  })

  it('页面内自己把焦点挪到别的控件 → 切窗回来不抢', async () => {
    const { root, textarea } = await renderInput()
    const other = document.createElement('input')
    document.body.appendChild(other)
    expect(document.activeElement).toBe(textarea)

    await act(async () => {
      other.focus()
    })
    await settle()

    await leaveWindow(other)
    await backToWindow()
    expect(document.activeElement).not.toBe(textarea)

    await act(async () => root.unmount())
  })

  it('离开期间别的元素已经拿到焦点（弹窗 / 另一个输入框）→ 回来不抢', async () => {
    const { root, textarea } = await renderInput()
    expect(document.activeElement).toBe(textarea)

    await leaveWindow(textarea)
    const modalInput = document.createElement('input')
    document.body.appendChild(modalInput)
    await act(async () => {
      modalInput.focus()
    })

    await backToWindow()
    await settle()
    expect(document.activeElement).toBe(modalInput)

    await act(async () => root.unmount())
  })

  it('切回来焦点被宿主挪到别的控件（还焦点后 ~9ms）→ 抢回输入框', async () => {
    const { root, textarea } = await renderInput()
    const button = document.createElement('button')
    button.textContent = '用量统计'
    document.body.appendChild(button)
    expect(document.activeElement).toBe(textarea)

    await leaveWindow(textarea)
    await act(async () => {
      window.dispatchEvent(new Event('focus'))
    })
    // 宿主在还焦点之后几毫秒把焦点挪到按钮（没人点、没人敲）
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 5))
      button.focus()
    })
    await settle()
    expect(document.activeElement).toBe(textarea)

    await act(async () => root.unmount())
  })

  it('刚切回来用户自己点了别的控件 → 不抢回来', async () => {
    const { root, textarea } = await renderInput()
    const button = document.createElement('button')
    button.textContent = '用量统计'
    document.body.appendChild(button)

    await leaveWindow(textarea)
    await act(async () => {
      window.dispatchEvent(new Event('focus'))
    })
    await act(async () => {
      button.dispatchEvent(new Event('pointerdown', { bubbles: true }))
      button.focus()
    })
    await settle()
    expect(document.activeElement).toBe(button)

    await act(async () => root.unmount())
  })

  it('连续切窗（中间不输入）→ 每次都还回输入框', async () => {
    const { root, textarea } = await renderInput()
    const button = document.createElement('button')
    button.textContent = '用量统计'
    document.body.appendChild(button)

    for (let i = 0; i < 2; i++) {
      await leaveWindow(textarea)
      await act(async () => {
        window.dispatchEvent(new Event('focus'))
      })
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 5))
        button.focus()
      })
      await settle()
      expect(document.activeElement).toBe(textarea)
    }

    await act(async () => root.unmount())
  })
})
