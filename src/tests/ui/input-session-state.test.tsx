/**
 * 输入框状态保存 / 恢复（`useInputSessionState` + `session-input-store`）。
 *
 * 2026-12-15 起「后台服务」是与对话 / 轨迹同层级的视图 tab：切过去时 `ChatInput` 卸载、
 * 切回来重新挂载。文本 / 目标靠 `useState` 初值从 store 读，**附件只能靠挂载时那次恢复** ——
 * 少了它，带附件的草稿切去后台服务再切回来就只剩文字。
 *
 * 钉四件事：
 * 1. 挂载时恢复已保存的文本 / 目标 / 四类附件（切走再切回）；
 * 2. 卸载时保存（含新对话页 `sessionId === undefined` 那一桶）；
 * 3. 切换会话：保存旧会话 + 恢复新会话（原有行为）；
 * 4. 没有存过 / 存的是空附件 → 恢复成空（不残留上一个会话的附件）。
 */
import { afterEach, beforeEach, expect, it } from 'vitest'
import { act, useEffect, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { useInputSessionState } from '@/ui/pages/chat/components/input/use-input-session-state'
import {
  clearSessionInput,
  getSessionInput,
  saveSessionInput,
} from '@/ui/pages/chat/components/input/session-input-store'
import type {
  FileAttachment,
  ImageAttachment,
  QuoteAttachment,
  SkillAttachment,
} from '@/ui/pages/chat/components/input/hooks'

;(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT =
  true

const IMAGE: ImageAttachment = { id: 'img1', url: 'data:image/png;base64,AAA' }
const FILE: FileAttachment = { id: 'f1', path: 'E:/repo/a.ts', name: 'a.ts', size: 10 }
const QUOTE: QuoteAttachment = { messageId: 'm1', role: 'user', text: '原文' }
const SKILL: SkillAttachment = {
  id: 'sk1',
  name: 'demo',
  path: 'E:/skills/demo',
  content: '# demo',
}

/**
 * 最小宿主：文本 / 目标的初值就像 ChatInput 那样从 store 读，附件从空开始（只能靠 hook 恢复）。
 * `typeValue` 模拟用户改正文（落进 state 后卸载，才看得出卸载保存有没有生效）。
 */
function Harness({
  sessionId,
  typeValue,
}: {
  sessionId?: string
  typeValue?: string
}) {
  const [value, setValue] = useState(() => getSessionInput(sessionId)?.value ?? '')
  const [cursorPos, setCursorPos] = useState(
    () => getSessionInput(sessionId)?.cursorPos ?? 0,
  )
  const [images, setImages] = useState<ImageAttachment[]>([])
  const [files, setFiles] = useState<FileAttachment[]>([])
  const [quotes, setQuotes] = useState<QuoteAttachment[]>([])
  const [skills, setSkills] = useState<SkillAttachment[]>([])
  const [goal, setGoal] = useState(() => getSessionInput(sessionId)?.goal ?? '')
  const [goalExpanded, setGoalExpanded] = useState(
    () => getSessionInput(sessionId)?.goalExpanded ?? false,
  )
  useInputSessionState({
    sessionId,
    value,
    cursorPos,
    images,
    files,
    quotes,
    skills,
    goal,
    goalExpanded,
    setValue,
    setCursorPos,
    setImages,
    clearImages: () => setImages([]),
    setFiles,
    clearFiles: () => setFiles([]),
    setQuotes,
    clearQuotes: () => setQuotes([]),
    setSkills,
    clearSkills: () => setSkills([]),
    setGoal,
    setGoalExpanded,
  })
  // 模拟用户敲字（放在 hook 之后：state 已经由 hook 恢复到位再覆盖）
  useEffect(() => {
    if (typeValue !== undefined) setValue(typeValue)
  }, [typeValue])
  return (
    <div
      data-testid="state"
      data-value={value}
      data-cursor={String(cursorPos)}
      data-images={images.map((i) => i.id).join(',')}
      data-files={files.map((f) => f.name).join(',')}
      data-quotes={quotes.map((q) => q.messageId).join(',')}
      data-skills={skills.map((s) => s.name).join(',')}
      data-goal={goal}
      data-goal-open={String(goalExpanded)}
    />
  )
}

let root: ReturnType<typeof createRoot> | null = null
let host: HTMLElement | null = null

function mount(sessionId?: string, typeValue?: string) {
  if (!root) {
    host = document.createElement('div')
    document.body.appendChild(host)
    root = createRoot(host)
  }
  act(() => {
    root!.render(<Harness sessionId={sessionId} typeValue={typeValue} />)
  })
}

function state() {
  const el = document.querySelector<HTMLElement>('[data-testid="state"]')!
  return {
    value: el.dataset.value,
    cursor: el.dataset.cursor,
    images: el.dataset.images,
    files: el.dataset.files,
    quotes: el.dataset.quotes,
    skills: el.dataset.skills,
    goal: el.dataset.goal,
    goalOpen: el.dataset.goalOpen,
  }
}

function unmount() {
  if (root) act(() => root!.unmount())
  root = null
  host?.remove()
  host = null
}

beforeEach(() => {
  document.body.innerHTML = ''
  clearSessionInput('s-in')
  clearSessionInput('s-out')
  clearSessionInput(undefined)
})

afterEach(() => {
  unmount()
})

it('挂载时恢复已保存的文本 / 目标 / 四类附件（切去后台服务再切回来）', () => {
  saveSessionInput('s-in', {
    value: '还没发完',
    cursorPos: 3,
    images: [IMAGE],
    files: [FILE],
    quotes: [QUOTE],
    skills: [SKILL],
    goal: '全部通过',
    goalExpanded: true,
  })

  mount('s-in')

  expect(state()).toEqual({
    value: '还没发完',
    cursor: '3',
    images: 'img1',
    files: 'a.ts',
    quotes: 'm1',
    skills: 'demo',
    goal: '全部通过',
    goalOpen: 'true',
  })
})

it('卸载时把当前草稿写回 store（文本 + 附件 / 目标一并保留）', () => {
  saveSessionInput('s-in', {
    value: '旧文本',
    cursorPos: 0,
    images: [IMAGE],
    files: [FILE],
    quotes: [QUOTE],
    skills: [SKILL],
    goal: 'g',
    goalExpanded: true,
  })
  mount('s-in', '新输入')
  expect(state().value).toBe('新输入')
  unmount()

  expect(getSessionInput('s-in')).toMatchObject({
    value: '新输入',
    images: [IMAGE],
    files: [FILE],
    quotes: [QUOTE],
    skills: [SKILL],
    goal: 'g',
    goalExpanded: true,
  })
})

it('新对话页（sessionId === undefined）卸载也要存：切去后台服务再回来草稿还在', () => {
  mount(undefined, '新对话草稿')
  unmount()
  expect(getSessionInput(undefined)?.value).toBe('新对话草稿')

  // 重挂（切回对话）：文本 + 附件都回来
  saveSessionInput(undefined, {
    value: '新对话草稿',
    cursorPos: 5,
    images: [IMAGE],
    files: [],
    quotes: [],
    skills: [],
    goal: '',
    goalExpanded: false,
  })
  mount(undefined)
  expect(state().value).toBe('新对话草稿')
  expect(state().images).toBe('img1')
})

it('切换会话：恢复新会话自己的那份（不串桶，附件也不残留）', () => {
  saveSessionInput('s-out', {
    value: '另一个会话的话',
    cursorPos: 1,
    images: [],
    files: [],
    quotes: [],
    skills: [],
    goal: '',
    goalExpanded: false,
  })

  mount('s-in')
  mount('s-out')
  expect(state().value).toBe('另一个会话的话')
  expect(state().images).toBe('')
  expect(state().files).toBe('')
})
