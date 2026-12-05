/**
 * 侧栏会话行的「有新回复」红点 / 「有待处理的提问」角标：必须**自己**跟着运行时状态重绘。
 *
 * 回归背景（用户报障）：AI 在别的会话跑完、窗口最小化或不在前台时，回来看到列表里**没有红点**，
 * 非要动一下界面（凑巧触发一次 React 重绘）才冒出来。
 * 根因：这些标记写在 `renderSession` 里，而 `renderSession` 由**非 observer** 的分组组件调用 ——
 * `ChatSidebar` 的 MobX 追踪在它自己 render 返回时就结束了，`hasNewReply` / `paused` 的读取
 * 没有任何订阅者，于是运行时变了没人重绘。
 *
 * 这里挂真组件（`session-runtime-marks`）验证订阅确实成立；接线是否接上由源码断言兜住
 * （挂整个侧栏要拖起目录树 / 技能列表 / RAG，口径同 `sidebar-status-flag.test.ts`）。
 */
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { act, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { existsSync, readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import {
  GroupNewReplyDot,
  SessionNewReplyDot,
  SessionPausedMark,
} from '@/ui/pages/chat/components/sidebar/session-runtime-marks'
import { chatState } from '@/ui/store/chatState'
import {
  dropSessionRuntime,
  updateSessionRuntime,
} from '@/ui/store/sessionRuntimeStore'

const SIDEBAR = 'src/ui/pages/chat/components/sidebar/index.tsx'

function readProjectFile(rel: string): string {
  const p = resolve(process.cwd(), rel)
  if (!existsSync(p)) {
    throw new Error(
      `本用例需要以 virlen-app 为工作目录运行：找不到 ${rel}（当前 cwd = ${process.cwd()}）`,
    )
  }
  return readFileSync(p, 'utf8')
}

;(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true

let host: HTMLElement | null = null
let root: Root | null = null

beforeEach(() => {
  chatState.set({ currentSessionId: null })
  host = document.createElement('div')
  document.body.appendChild(host)
})

afterEach(() => {
  act(() => root?.unmount())
  root = null
  host?.remove()
  host = null
  dropSessionRuntime(['s1', 's2'])
  chatState.set({ currentSessionId: null })
})

function mount(node: ReactNode): void {
  root = createRoot(host!)
  act(() => root!.render(node))
}

const dot = () => host!.querySelector('.new-reply-dot')

describe('会话行红点：运行时状态一变就自己亮（不依赖别的重绘）', () => {
  it('非当前会话标记 hasNewReply → 立刻出点；清除 → 立刻消失', () => {
    updateSessionRuntime('s1', { hasNewReply: false })
    mount(<SessionNewReplyDot sessionId="s1" />)
    expect(dot()).toBeNull()

    // 只改运行时状态，不碰任何别的 store —— 这是当初丢红点的路径
    act(() => updateSessionRuntime('s1', { hasNewReply: true }))
    expect(dot()).not.toBeNull()

    act(() => updateSessionRuntime('s1', { hasNewReply: false }))
    expect(dot()).toBeNull()
  })

  it('当前会话正在看着它 → 不亮；切走（currentSessionId 变）→ 亮', () => {
    updateSessionRuntime('s1', { hasNewReply: true })
    act(() => chatState.setValue('currentSessionId', 's1'))
    mount(<SessionNewReplyDot sessionId="s1" />)
    expect(dot()).toBeNull()

    act(() => chatState.setValue('currentSessionId', null))
    expect(dot()).not.toBeNull()
  })

  it('折叠分组头：组内任一会话有新回复就亮', () => {
    updateSessionRuntime('s1', { hasNewReply: false })
    updateSessionRuntime('s2', { hasNewReply: false })
    mount(<GroupNewReplyDot sessionIds={['s1', 's2']} />)
    expect(dot()).toBeNull()

    act(() => updateSessionRuntime('s2', { hasNewReply: true }))
    expect(dot()).not.toBeNull()
  })

  it('待处理提问角标同理：paused 一变就自己出现 / 消失', () => {
    updateSessionRuntime('s1', { paused: false })
    mount(<SessionPausedMark sessionId="s1" />)
    expect(host!.querySelector('.shelved-indicator')).toBeNull()

    act(() => updateSessionRuntime('s1', { paused: true }))
    expect(host!.querySelector('.shelved-indicator')).not.toBeNull()

    act(() => updateSessionRuntime('s1', { paused: false }))
    expect(host!.querySelector('.shelved-indicator')).toBeNull()
  })
})

describe('侧栏确实挂的是这几个 observer（不许再退回裸读运行时状态）', () => {
  it('会话行 / 分组头用的是组件，而不是 `rt.hasNewReply` 这类裸读', () => {
    const src = readProjectFile(SIDEBAR)
    expect(src).toContain('<SessionNewReplyDot sessionId={session.id} />')
    expect(src).toContain('<SessionPausedMark sessionId={session.id} />')
    expect(src).toMatch(/\{isCollapsed && <GroupNewReplyDot sessionIds=\{[^}]+\} \/>\}/)
    expect(src).not.toContain('rt.hasNewReply')
    expect(src).not.toContain('rt.paused')
  })
})
