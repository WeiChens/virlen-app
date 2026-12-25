/**
 * 自动继续的输入框入口（主按钮直接开关 + 小箭头选项浮层）—— 会话级配置（按会话隔离）。
 *
 * 守用户可见的承诺：
 *  1. 工具条上主按钮点一下**直接**切换该会话的自动继续开关（不弹浮层）；小箭头才开选项浮层；
 *  2. 开关 / 次数 / 结束条件提示词写进**当前会话**的 `autoContinue`（改别的会话互不影响）；
 *  3. 次数 blur 提交并夹到 1–100（默认 30）；结束条件提示词 blur 提交（trim），「恢复默认」清空；
 *  4. 浮层 ✕ / Esc / 点外部都能关，且关闭前先提交草稿；
 *  5. 披露文案：开启自动继续即联动 AI 自动回应；
 *  6. 没有会话（新对话页）也能开关与设置：先写进 `chatState.selectAutoContinue`，
 *     发第一条消息建会话时带进新会话；只有会话 id 失效（读不到会话行）才禁用。
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { invoke } from '@tauri-apps/api/core'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(() => Promise.resolve()) }))
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(() => Promise.resolve(() => {})),
}))

import AutoContinueMenu from '@/ui/pages/chat/components/input/auto-continue-menu'
import { chatState, sessionStore } from '@/ui/store'
import { defaultAutoContinue } from '@/domain/chat/auto-continue'
import type { AutoContinueSettings, Session } from '@/types'
import { DEFAULT_SESSION_PARAMS } from '@/types'

;(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true

let host: HTMLElement | null = null
let root: Root | null = null
const created: string[] = []

function seedSession(over: Partial<Session> = {}): string {
  const id = `s-menu-${created.length}-${Math.random().toString(36).slice(2, 8)}`
  sessionStore.saveSession({
    id,
    title: 't',
    messages: [],
    providerConfigId: 'p1',
    modelId: 'm1',
    systemPrompt: '',
    params: { ...DEFAULT_SESSION_PARAMS },
    createdAt: 0,
    updatedAt: 0,
    pinned: false,
    tags: [],
    ...over,
  })
  created.push(id)
  return id
}

function acPrefs(over: Partial<AutoContinueSettings> = {}): AutoContinueSettings {
  return { enabled: false, maxRounds: 30, stopPrompt: '', ...over }
}

async function renderMenu(sessionId?: string): Promise<void> {
  if (!root) {
    host = document.createElement('div')
    document.body.appendChild(host)
    root = createRoot(host)
  }
  await act(async () => {
    root!.render(<AutoContinueMenu sessionId={sessionId} />)
  })
}

function setNativeValue(
  el: HTMLInputElement | HTMLTextAreaElement,
  value: string,
): void {
  const proto =
    el instanceof HTMLTextAreaElement
      ? HTMLTextAreaElement.prototype
      : HTMLInputElement.prototype
  const setter = Object.getOwnPropertyDescriptor(proto, 'value')!.set!
  setter.call(el, value)
  el.dispatchEvent(new Event('input', { bubbles: true }))
}

function mainBtn(): HTMLButtonElement {
  return host!.querySelector('.auto-continue-btn') as HTMLButtonElement
}
function caretBtn(): HTMLButtonElement {
  return host!.querySelector('.auto-continue-caret') as HTMLButtonElement
}
async function openPopover(): Promise<void> {
  await act(async () => {
    caretBtn().click()
  })
}

beforeEach(() => {
  vi.mocked(invoke).mockClear()
})

afterEach(async () => {
  if (root) {
    await act(async () => root!.unmount())
    root = null
  }
  host?.remove()
  host = null
  sessionStore.deleteSessions(created.splice(0))
  chatState.setValue('selectAutoContinue', defaultAutoContinue())
})

describe('自动继续入口', () => {
  it('没有会话（新对话页）也能开关：写进 chatState 暂存值，不碰库里任何会话', async () => {
    await renderMenu(undefined)
    expect(mainBtn().disabled).toBe(false)
    expect(caretBtn().disabled).toBe(false)
    expect(mainBtn().title).toContain('自动继续（新会话）：已关闭')

    await act(async () => {
      mainBtn().click()
    })
    expect(chatState.value.selectAutoContinue.enabled).toBe(true)
    expect(mainBtn().classList.contains('is-on')).toBe(true)
    expect(mainBtn().getAttribute('aria-pressed')).toBe('true')
    expect(mainBtn().title).toContain('自动继续（新会话）：已开启')

    await act(async () => {
      mainBtn().click()
    })
    expect(chatState.value.selectAutoContinue.enabled).toBe(false)
  })

  it('没有会话（新对话页）也能改次数与结束条件；浮层提示「发第一条消息后生效」，不触发重判', async () => {
    await renderMenu(undefined)
    await openPopover()
    expect(host!.querySelector('.auto-continue-pending')?.textContent).toContain(
      '发送第一条消息后应用到新会话',
    )

    const num = host!.querySelector('.auto-continue-number') as HTMLInputElement
    expect(num.value).toBe('30')
    await act(async () => {
      setNativeValue(num, '12')
    })
    await act(async () => {
      num.dispatchEvent(new FocusEvent('focusout', { bubbles: true }))
    })
    expect(chatState.value.selectAutoContinue.maxRounds).toBe(12)

    const ta = host!.querySelector('.auto-continue-textarea') as HTMLTextAreaElement
    await act(async () => {
      setNativeValue(ta, '  先回答完我的问题  ')
    })
    await act(async () => {
      ta.dispatchEvent(new FocusEvent('focusout', { bubbles: true }))
    })
    expect(chatState.value.selectAutoContinue.stopPrompt).toBe('先回答完我的问题')

    await new Promise((r) => setTimeout(r, 20))
    expect(
      vi.mocked(invoke).mock.calls.some((c) => c[0] === 'agent_retry_from_stop_point'),
    ).toBe(false)
  })

  it('会话 id 失效（读不到会话行）：两按钮禁用', async () => {
    await renderMenu('missing-session-id')
    expect(mainBtn().disabled).toBe(true)
    expect(caretBtn().disabled).toBe(true)
    await act(async () => {
      caretBtn().click()
    })
    expect(host!.querySelector('.auto-continue-popover')).toBeNull()
  })

  it('主按钮点击直接切换开关（不弹浮层），按钮点亮', async () => {
    const sid = seedSession({ autoContinue: acPrefs() })
    await renderMenu(sid)
    expect(mainBtn().classList.contains('is-on')).toBe(false)
    expect(mainBtn().getAttribute('aria-pressed')).toBe('false')

    await act(async () => {
      mainBtn().click()
    })
    expect(host!.querySelector('.auto-continue-popover')).toBeNull()
    expect(sessionStore.getSession(sid)?.autoContinue?.enabled).toBe(true)
    expect(mainBtn().classList.contains('is-on')).toBe(true)
    expect(mainBtn().getAttribute('aria-pressed')).toBe('true')

    await act(async () => {
      mainBtn().click()
    })
    expect(sessionStore.getSession(sid)?.autoContinue?.enabled).toBe(false)
    expect(mainBtn().classList.contains('is-on')).toBe(false)
  })

  it('小箭头打开选项浮层；✕ 关闭', async () => {
    const sid = seedSession({ autoContinue: acPrefs() })
    await renderMenu(sid)
    expect(host!.querySelector('.auto-continue-popover')).toBeNull()

    await openPopover()
    expect(host!.querySelector('.auto-continue-popover')).toBeTruthy()

    const close = host!.querySelector('.auto-continue-close') as HTMLButtonElement
    await act(async () => {
      close.click()
    })
    expect(host!.querySelector('.auto-continue-popover')).toBeNull()
  })

  it('最多继续次数：默认 30；blur 提交并夹到 1–100', async () => {
    const sid = seedSession({ autoContinue: acPrefs() })
    await renderMenu(sid)
    await openPopover()
    const num = host!.querySelector('.auto-continue-number') as HTMLInputElement
    expect(num.value).toBe('30')

    await act(async () => {
      setNativeValue(num, '999')
    })
    await act(async () => {
      num.dispatchEvent(new FocusEvent('focusout', { bubbles: true }))
    })
    expect(sessionStore.getSession(sid)?.autoContinue?.maxRounds).toBe(100)
    expect(num.value).toBe('100')
  })

  it('结束条件提示词：blur 提交 trim；「恢复默认」清空', async () => {
    const sid = seedSession({ autoContinue: acPrefs() })
    await renderMenu(sid)
    await openPopover()
    const ta = host!.querySelector('.auto-continue-textarea') as HTMLTextAreaElement
    const reset = host!.querySelector('.auto-continue-reset') as HTMLButtonElement
    expect(reset.disabled).toBe(true)

    await act(async () => {
      setNativeValue(ta, '  任务完成且测试全部通过后停止  ')
    })
    await act(async () => {
      ta.dispatchEvent(new FocusEvent('focusout', { bubbles: true }))
    })
    expect(sessionStore.getSession(sid)?.autoContinue?.stopPrompt).toBe(
      '任务完成且测试全部通过后停止',
    )
    expect(reset.disabled).toBe(false)

    await act(async () => {
      reset.click()
    })
    expect(sessionStore.getSession(sid)?.autoContinue?.stopPrompt).toBe('')
    expect(ta.value).toBe('')
  })

  it('Esc 关闭浮层并提交草稿', async () => {
    const sid = seedSession({ autoContinue: acPrefs() })
    await renderMenu(sid)
    await openPopover()
    const ta = host!.querySelector('.auto-continue-textarea') as HTMLTextAreaElement
    await act(async () => {
      setNativeValue(ta, '按我的条件停止')
    })
    await act(async () => {
      document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    })
    expect(host!.querySelector('.auto-continue-popover')).toBeNull()
    expect(sessionStore.getSession(sid)?.autoContinue?.stopPrompt).toBe('按我的条件停止')
  })

  it('披露联动 + 状态标记：开启自动继续即开启 AI 自动回应（含自动批准授权）', async () => {
    const sid = seedSession({ autoContinue: acPrefs({ enabled: true }) })
    await renderMenu(sid)
    await openPopover()
    const warn = host!.querySelector('.auto-continue-warn')
    expect(warn?.textContent).toContain('AI 自动回应')
    expect(warn?.textContent).toContain('自动批准')
    expect(host!.querySelector('.auto-continue-state')?.textContent).toBe('已开启')
  })

  it('会话隔离：每个会话各看自己的开关与次数，切换会话浮层收起', async () => {
    const sidA = seedSession({ autoContinue: acPrefs({ enabled: false, maxRounds: 30 }) })
    const sidB = seedSession({ autoContinue: acPrefs({ enabled: true, maxRounds: 50 }) })
    await renderMenu(sidA)
    expect(mainBtn().classList.contains('is-on')).toBe(false)
    await openPopover()
    expect((host!.querySelector('.auto-continue-number') as HTMLInputElement).value).toBe('30')

    // 切到 B：浮层收起；主按钮显示 B 的开启状态；再打开看到 B 的次数
    await renderMenu(sidB)
    expect(host!.querySelector('.auto-continue-popover')).toBeNull()
    expect(mainBtn().classList.contains('is-on')).toBe(true)
    await openPopover()
    expect((host!.querySelector('.auto-continue-number') as HTMLInputElement).value).toBe('50')

    // 在 B 上关掉开关：不影响 A 的配置
    await act(async () => {
      mainBtn().click()
    })
    expect(sessionStore.getSession(sidB)?.autoContinue?.enabled).toBe(false)
    expect(sessionStore.getSession(sidA)?.autoContinue?.enabled).toBe(false)
    expect(sessionStore.getSession(sidB)?.autoContinue?.maxRounds).toBe(50)
  })

  it('改完结束条件：该会话开着自动继续时触发「停止点重判」（`agent_retry_from_stop_point`）', async () => {
    // 回归（2026-12-23 用户报）：会话停住后再改配置，引擎没有下一个停止点 → 「设了却没继续」
    const sid = seedSession({ autoContinue: acPrefs({ enabled: true }) })
    vi.mocked(invoke).mockImplementation(async (cmd: string) =>
      cmd === 'agent_retry_from_stop_point' ? true : undefined,
    )
    await renderMenu(sid)

    await openPopover()
    const ta = host!.querySelector('.auto-continue-textarea') as HTMLTextAreaElement
    await act(async () => {
      setNativeValue(ta, '回答了五个问题为止')
    })
    await act(async () => {
      ta.dispatchEvent(new FocusEvent('focusout', { bubbles: true }))
    })

    await vi.waitFor(() => {
      const call = vi
        .mocked(invoke)
        .mock.calls.find((c) => c[0] === 'agent_retry_from_stop_point')
      expect(call).toBeTruthy()
      const options = (call![1] as any)?.options
      expect(options.session.id).toBe(sid)
      expect(options.session.autoContinue.stopPrompt).toBe('回答了五个问题为止')
    })
  })

  it('关闭开关后改次数：不触发重判（关着就不该偷偷续跑）', async () => {
    const sid = seedSession({ autoContinue: acPrefs({ enabled: false }) })
    await renderMenu(sid)
    await openPopover()
    const num = host!.querySelector('.auto-continue-number') as HTMLInputElement
    await act(async () => {
      setNativeValue(num, '40')
    })
    await act(async () => {
      num.dispatchEvent(new FocusEvent('focusout', { bubbles: true }))
    })
    await new Promise((r) => setTimeout(r, 20))
    expect(sessionStore.getSession(sid)?.autoContinue?.maxRounds).toBe(40)
    expect(
      vi.mocked(invoke).mock.calls.some((c) => c[0] === 'agent_retry_from_stop_point'),
    ).toBe(false)
  })
})
