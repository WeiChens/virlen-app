/**
 * 自动继续的输入框入口（方框描边一体化按钮：文案开关 + 齿轮开配置弹窗）—— 会话级配置（按会话隔离）。
 *
 * 守用户可见的承诺：
 *  1. 工具条上文案按钮点一下**直接**切换该会话的自动继续开关（不弹窗）；齿轮才开配置弹窗；
 *  2. 开关 / 次数 / 结束条件提示词写进**当前会话**的 `autoContinue`（改别的会话互不影响）；
 *  3. 次数 blur 提交并夹到 1–100（默认 30）；结束条件提示词 blur 提交（trim），「恢复默认」清空；
 *  4. 弹窗（`Modal`，portal 到 body）用 ✕ / Esc 都能关，且关闭前先提交草稿；点遮罩不关；
 *  5. 弹窗放大（width 560）且文案精简：只留控件与标签（不放介绍 / 披露 / 「留空…」提示）；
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
  return host!.querySelector('.auto-continue-label') as HTMLButtonElement
}
/** 方框描边外框：开启时 `is-on`（描边 / 文案变主色） */
function boxEl(): HTMLElement {
  return host!.querySelector('.auto-continue-box') as HTMLElement
}
function configBtn(): HTMLButtonElement {
  return host!.querySelector('.auto-continue-config') as HTMLButtonElement
}
/** 配置弹窗（Modal，portal 到 document.body，所以不在 host 里） */
function dialogEl(): HTMLElement | null {
  return document.querySelector('.auto-continue-dialog')
}
async function openDialog(): Promise<void> {
  await act(async () => {
    configBtn().click()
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
    expect(configBtn().disabled).toBe(false)
    expect(mainBtn().title).toContain('自动继续（新会话）：已关闭')

    await act(async () => {
      mainBtn().click()
    })
    expect(chatState.value.selectAutoContinue.enabled).toBe(true)
    expect(boxEl().classList.contains('is-on')).toBe(true)
    expect(mainBtn().getAttribute('aria-pressed')).toBe('true')
    expect(mainBtn().title).toContain('自动继续（新会话）：已开启')

    await act(async () => {
      mainBtn().click()
    })
    expect(chatState.value.selectAutoContinue.enabled).toBe(false)
  })

  it('没有会话（新对话页）也能改次数与结束条件；弹窗提示「发第一条消息后生效」，不触发重判', async () => {
    await renderMenu(undefined)
    await openDialog()
    expect(dialogEl()?.querySelector('.auto-continue-pending')?.textContent).toContain(
      '发送第一条消息后应用到新会话',
    )

    const num = dialogEl()!.querySelector('.auto-continue-row .unit-input input') as HTMLInputElement
    expect(num.value).toBe('30')
    await act(async () => {
      setNativeValue(num, '12')
    })
    await act(async () => {
      num.dispatchEvent(new FocusEvent('focusout', { bubbles: true }))
    })
    expect(chatState.value.selectAutoContinue.maxRounds).toBe(12)

    const ta = dialogEl()!.querySelector('.auto-continue-textarea') as HTMLTextAreaElement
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
    expect(configBtn().disabled).toBe(true)
    await act(async () => {
      configBtn().click()
    })
    expect(dialogEl()).toBeNull()
  })

  it('文案按钮点击直接切换开关（不弹窗），外框点亮', async () => {
    const sid = seedSession({ autoContinue: acPrefs() })
    await renderMenu(sid)
    expect(boxEl().classList.contains('is-on')).toBe(false)
    expect(mainBtn().getAttribute('aria-pressed')).toBe('false')

    await act(async () => {
      mainBtn().click()
    })
    expect(dialogEl()).toBeNull()
    expect(sessionStore.getSession(sid)?.autoContinue?.enabled).toBe(true)
    expect(boxEl().classList.contains('is-on')).toBe(true)
    expect(mainBtn().getAttribute('aria-pressed')).toBe('true')

    await act(async () => {
      mainBtn().click()
    })
    expect(sessionStore.getSession(sid)?.autoContinue?.enabled).toBe(false)
    expect(boxEl().classList.contains('is-on')).toBe(false)
  })

  it('齿轮打开配置弹窗；✕ 关闭；点遮罩不关', async () => {
    const sid = seedSession({ autoContinue: acPrefs() })
    await renderMenu(sid)
    expect(dialogEl()).toBeNull()

    await openDialog()
    expect(dialogEl()).toBeTruthy()
    // 弹窗放大（原 420）：宽度 560，文本框 10 行
    expect(dialogEl()!.style.width).toBe('560px')
    expect(
      dialogEl()!.querySelector('.auto-continue-textarea')?.getAttribute('rows'),
    ).toBe('10')
    // 次数输入用设置页同款「带单位数值输入」：setting-control > unit-input(input + 单位「次」)
    expect(
      dialogEl()!.querySelector('.auto-continue-row .setting-control .unit-input .unit')
        ?.textContent,
    ).toBe('次')

    // 点遮罩不关（弹窗只认 ✕ / Esc）
    const overlay = document.querySelector('.modal-overlay') as HTMLElement
    await act(async () => {
      overlay.dispatchEvent(new MouseEvent('mousedown', { bubbles: true }))
      overlay.click()
    })
    expect(dialogEl()).toBeTruthy()

    const close = document.querySelector('.auto-continue-dialog .modal-close') as HTMLButtonElement
    await act(async () => {
      close.click()
    })
    expect(dialogEl()).toBeNull()
  })

  it('最多继续次数：默认 30；blur 提交并夹到 1–100', async () => {
    const sid = seedSession({ autoContinue: acPrefs() })
    await renderMenu(sid)
    await openDialog()
    const num = dialogEl()!.querySelector('.auto-continue-row .unit-input input') as HTMLInputElement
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
    await openDialog()
    const ta = dialogEl()!.querySelector('.auto-continue-textarea') as HTMLTextAreaElement
    const reset = dialogEl()!.querySelector('.auto-continue-reset') as HTMLButtonElement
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

  it('Esc 关闭弹窗并提交草稿', async () => {
    const sid = seedSession({ autoContinue: acPrefs() })
    await renderMenu(sid)
    await openDialog()
    const ta = dialogEl()!.querySelector('.auto-continue-textarea') as HTMLTextAreaElement
    await act(async () => {
      setNativeValue(ta, '按我的条件停止')
    })
    await act(async () => {
      document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    })
    expect(dialogEl()).toBeNull()
    expect(sessionStore.getSession(sid)?.autoContinue?.stopPrompt).toBe('按我的条件停止')
  })

  it('状态标记 + 文案精简：标题胶囊显示已开启；弹窗不再展示介绍 / 披露 / 留空提示', async () => {
    const sid = seedSession({ autoContinue: acPrefs({ enabled: true }) })
    await renderMenu(sid)
    await openDialog()
    expect(dialogEl()!.querySelector('.auto-continue-state')?.textContent).toBe('已开启')
    // 文案精简（2026-12-25）：只留控件与标签
    expect(dialogEl()!.querySelector('.auto-continue-warn')).toBeNull()
    expect(dialogEl()!.querySelector('.auto-continue-hint')).toBeNull()
    expect(dialogEl()!.querySelector('.auto-continue-desc')).toBeNull()
  })

  it('会话隔离：每个会话各看自己的开关与次数，切换会话弹窗收起', async () => {
    const sidA = seedSession({ autoContinue: acPrefs({ enabled: false, maxRounds: 30 }) })
    const sidB = seedSession({ autoContinue: acPrefs({ enabled: true, maxRounds: 50 }) })
    await renderMenu(sidA)
    expect(boxEl().classList.contains('is-on')).toBe(false)
    await openDialog()
    expect((dialogEl()!.querySelector('.auto-continue-row .unit-input input') as HTMLInputElement).value).toBe('30')

    // 切到 B：弹窗收起；按钮显示 B 的开启状态；再打开看到 B 的次数
    await renderMenu(sidB)
    expect(dialogEl()).toBeNull()
    expect(boxEl().classList.contains('is-on')).toBe(true)
    await openDialog()
    expect((dialogEl()!.querySelector('.auto-continue-row .unit-input input') as HTMLInputElement).value).toBe('50')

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

    await openDialog()
    const ta = dialogEl()!.querySelector('.auto-continue-textarea') as HTMLTextAreaElement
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
    await openDialog()
    const num = dialogEl()!.querySelector('.auto-continue-row .unit-input input') as HTMLInputElement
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
