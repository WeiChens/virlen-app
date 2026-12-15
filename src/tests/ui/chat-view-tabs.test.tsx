/**
 * 视图切换 tab（对话 / 轨迹 / 后台服务）—— 对齐 dsh 的 conversation tab。
 *
 * 钉这些容易回归的点：
 * 1. 有会话时三枚 tab，顺序固定为「对话」→「轨迹」→「后台服务」；新对话页没有轨迹那枚；
 *    没有后台服务时「后台服务」那枚不出现（showServices=false）；
 * 2. 选中态走 `aria-selected` + `.is-active`（下划线由 CSS 的 ::after 画），默认是「对话」；
 * 3. 点击只上报目标视图，不自己改状态（状态归 ChatView 持有，按会话记）；
 * 4. 「后台服务」上的运行中数量徽标：0 不显示，> 99 收敛成 `99+`。
 */
import { afterEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import {
  ChatViewTabs,
  type ChatViewTab,
  type ChatViewTabsProps,
} from '@/ui/pages/chat/components/tabs/chat-view-tabs'

;(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT =
  true

let root: Root | null = null
let container: HTMLDivElement | null = null

function render(
  props: Partial<ChatViewTabsProps> & { value: ChatViewTab },
  onChange = vi.fn(),
): HTMLDivElement {
  container = document.createElement('div')
  document.body.appendChild(container)
  root = createRoot(container)
  act(() => {
    root!.render(<ChatViewTabs onChange={onChange} {...props} />)
  })
  return container
}

function tabs(el: HTMLElement): HTMLButtonElement[] {
  return [...el.querySelectorAll<HTMLButtonElement>('.chat-view-tab')]
}

afterEach(() => {
  act(() => {
    root?.unmount()
  })
  container?.remove()
  root = null
  container = null
})

describe('对话 / 轨迹 / 后台服务 tab', () => {
  it('三枚 tab，顺序固定：对话、轨迹、后台服务', () => {
    const el = render({ value: 'chat' })
    expect(el.querySelector('[role="tablist"]')).not.toBeNull()
    expect(tabs(el).map((tab) => tab.textContent)).toEqual(['对话', '轨迹', '后台服务'])
    expect(el.querySelectorAll('[role="tab"]')).toHaveLength(3)
  })

  it('新对话页（showTrajectory=false）：没有轨迹那枚，只剩对话 + 后台服务', () => {
    const el = render({ value: 'chat', showTrajectory: false })
    expect(tabs(el).map((tab) => tab.textContent)).toEqual(['对话', '后台服务'])
  })

  it('没有后台服务（showServices=false）：「后台服务」那枚不出现，只剩对话 + 轨迹', () => {
    const el = render({ value: 'chat', showServices: false })
    expect(tabs(el).map((tab) => tab.textContent)).toEqual(['对话', '轨迹'])
  })

  it('默认选中「对话」：aria-selected 与 is-active 只落在它身上', () => {
    const el = render({ value: 'chat' })
    const [chat, trajectory, services] = tabs(el)
    expect(chat!.getAttribute('aria-selected')).toBe('true')
    expect(chat!.classList.contains('is-active')).toBe(true)
    expect(trajectory!.getAttribute('aria-selected')).toBe('false')
    expect(trajectory!.classList.contains('is-active')).toBe(false)
    expect(services!.getAttribute('aria-selected')).toBe('false')
  })

  it('选中「轨迹」时高亮换过去', () => {
    const el = render({ value: 'trajectory' })
    const [chat, trajectory] = tabs(el)
    expect(chat!.getAttribute('aria-selected')).toBe('false')
    expect(trajectory!.getAttribute('aria-selected')).toBe('true')
    expect(trajectory!.classList.contains('is-active')).toBe(true)
  })

  it('选中「后台服务」时高亮换过去', () => {
    const el = render({ value: 'services' })
    const [chat, trajectory, services] = tabs(el)
    expect(chat!.getAttribute('aria-selected')).toBe('false')
    expect(trajectory!.classList.contains('is-active')).toBe(false)
    expect(services!.getAttribute('aria-selected')).toBe('true')
    expect(services!.classList.contains('is-active')).toBe(true)
  })

  it('点击只上报目标视图（对话 → chat，轨迹 → trajectory，后台服务 → services）', () => {
    const onChange = vi.fn()
    const el = render({ value: 'chat' }, onChange)
    const [chat, trajectory, services] = tabs(el)

    act(() => {
      trajectory!.click()
    })
    expect(onChange).toHaveBeenLastCalledWith('trajectory')

    act(() => {
      services!.click()
    })
    expect(onChange).toHaveBeenLastCalledWith('services')

    act(() => {
      chat!.click()
    })
    expect(onChange).toHaveBeenLastCalledWith('chat')
  })

  it('运行中徽标：0 不显示，有数字就挂在「后台服务」上，超 99 收敛成 99+', () => {
    const el = render({ value: 'chat', serviceRunning: 0 })
    expect(el.querySelector('.chat-view-tab-badge')).toBeNull()

    act(() => {
      root!.unmount()
    })
    container!.remove()
    const withTwo = render({ value: 'chat', serviceRunning: 2 })
    const [, , services] = tabs(withTwo)
    expect(services!.querySelector('.chat-view-tab-badge')!.textContent).toBe('2')
    // 徽标只在「后台服务」这一枚上，别的 tab 不带
    expect(withTwo.querySelectorAll('.chat-view-tab-badge')).toHaveLength(1)

    act(() => {
      root!.unmount()
    })
    container!.remove()
    const withMany = render({ value: 'chat', serviceRunning: 120 })
    const servicesMany = tabs(withMany)[2]
    expect(servicesMany!.querySelector('.chat-view-tab-badge')!.textContent).toBe('99+')
  })
})
