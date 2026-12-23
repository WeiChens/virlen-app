/**
 * AI 自动回应倒计时条（`AutoRespondCountdown`）—— 弹窗与会话内卡片共用。
 *
 * 守三条：
 *  1. 有 `deadline`（Rust 下发 `autoRespondInMs`）→ 显示「AI 将在 N 秒后自动应答」；
 *  2. 没有 `deadline` → 什么都不渲染（开关关 / 交互不受支持）；
 *  3. `remainSeconds` 向上取整且不为负。
 */
import { afterEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(() => Promise.resolve()) }))

import AutoRespondCountdown, {
  remainSeconds,
} from '@/ui/pages/chat/components/modals/auto-respond-countdown'

;(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true

let host: HTMLElement | null = null
let root: Root | null = null

async function render(node: React.ReactNode): Promise<void> {
  host = document.createElement('div')
  document.body.appendChild(host)
  root = createRoot(host)
  await act(async () => {
    root!.render(node)
  })
}

afterEach(async () => {
  if (root) {
    await act(async () => root!.unmount())
    root = null
  }
  host?.remove()
  host = null
})

describe('remainSeconds', () => {
  it('向上取整，过期夹到 0', () => {
    expect(remainSeconds(1_000 + 8_000, 1_000)).toBe(8)
    expect(remainSeconds(1_000 + 7_500, 1_000)).toBe(8)
    expect(remainSeconds(1_000, 5_000)).toBe(0)
  })
})

describe('AutoRespondCountdown', () => {
  it('有 deadline → 显示秒数倒计时', async () => {
    await render(<AutoRespondCountdown deadline={Date.now() + 8_000} />)
    expect(host!.querySelector('.auto-respond-countdown')).toBeTruthy()
    expect(host!.textContent).toContain('AI 将在')
    expect(host!.textContent).toContain('8 秒后自动应答')
  })

  it('无 deadline → 不渲染（未启用自动回应 / 不可接管的交互）', async () => {
    await render(<AutoRespondCountdown deadline={undefined} />)
    expect(host!.querySelector('.auto-respond-countdown')).toBeNull()
    expect(host!.textContent).toBe('')
  })
})
