/**
 * 跨会话输入状态保存 / 恢复（含迭代目标）
 *
 * 用 ref 镜像「当前值」，在 sessionId 变化时先把上一个会话存起来、
 * 再恢复新会话；组件卸载时也保存一次（例如关闭标签页）。
 *
 * 该 hook 只做副作用（不持有 state）；goal 等 state 仍由组件持有，通过参数传入/回写。
 */
import { useEffect, useRef } from 'react'
import { getSessionInput, saveSessionInput } from './session-input-store'
import type {
  FileAttachment,
  ImageAttachment,
  QuoteAttachment,
  SkillAttachment,
} from './hooks'

interface Params {
  sessionId?: string
  value: string
  cursorPos: number
  images: ImageAttachment[]
  files: FileAttachment[]
  quotes: QuoteAttachment[]
  skills: SkillAttachment[]
  goal: string
  goalExpanded: boolean
  setValue: (v: string) => void
  setCursorPos: (v: number) => void
  setImages: (v: ImageAttachment[]) => void
  clearImages: () => void
  setFiles: (v: FileAttachment[]) => void
  clearFiles: () => void
  setQuotes: (v: QuoteAttachment[]) => void
  clearQuotes: () => void
  setSkills: (v: SkillAttachment[]) => void
  clearSkills: () => void
  setGoal: (v: string) => void
  setGoalExpanded: (v: boolean) => void
}

export function useInputSessionState(p: Params) {
  const prevSessionRef = useRef(p.sessionId)
  const valueRef = useRef(p.value)
  valueRef.current = p.value
  const cursorPosRef = useRef(p.cursorPos)
  cursorPosRef.current = p.cursorPos
  const imagesRef = useRef(p.images)
  imagesRef.current = p.images
  const filesRef = useRef(p.files)
  filesRef.current = p.files
  const quotesRef = useRef(p.quotes)
  quotesRef.current = p.quotes
  const skillsRef = useRef(p.skills)
  skillsRef.current = p.skills
  const goalRef = useRef(p.goal)
  goalRef.current = p.goal
  const goalExpandedRef = useRef(p.goalExpanded)
  goalExpandedRef.current = p.goalExpanded

  useEffect(() => {
    const prevId = prevSessionRef.current
    const changed = prevId !== p.sessionId

    // 保存上一个 session 的输入状态
    if (changed && prevId != null) {
      saveSessionInput(prevId, {
        value: valueRef.current,
        cursorPos: cursorPosRef.current,
        images: imagesRef.current,
        files: filesRef.current,
        quotes: quotesRef.current,
        skills: skillsRef.current,
        goal: goalRef.current,
        goalExpanded: goalExpandedRef.current,
      })
    }
    prevSessionRef.current = p.sessionId

    // 恢复当前 session 的输入状态（如有）。
    // 挂载时也走这一趟：切到「后台服务」tab 会把输入框卸载，回来是全新实例 ——
    // 文本 / 目标有 useState 初值兜底，附件（图片 / 文件 / 引用 / 技能）只有这里能恢复。
    const saved = getSessionInput(p.sessionId)
    p.setValue(saved?.value ?? '')
    p.setCursorPos(saved?.cursorPos ?? 0)
    p.setGoal(saved?.goal ?? '')
    p.setGoalExpanded(saved?.goalExpanded ?? false)
    if (saved?.images?.length) {
      p.setImages(saved.images)
    } else {
      p.clearImages()
    }
    if (saved?.files?.length) {
      p.setFiles(saved.files)
    } else {
      p.clearFiles()
    }
    if (saved?.quotes?.length) {
      p.setQuotes(saved.quotes)
    } else {
      p.clearQuotes()
    }
    if (saved?.skills?.length) {
      p.setSkills(saved.skills)
    } else {
      p.clearSkills()
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [p.sessionId])

  // 组件卸载时保存（关闭标签页 / 切换到「后台服务」tab 把输入框换走）。
  // ⚠️ 新对话页（sessionId === undefined）也要存：store 用 `__null__` 当 key，不存的话
  // 切到后台服务 tab 再切回来，未发送的草稿就没了。
  useEffect(() => {
    return () => {
      saveSessionInput(p.sessionId, {
        value: valueRef.current,
        cursorPos: cursorPosRef.current,
        images: imagesRef.current,
        files: filesRef.current,
        quotes: quotesRef.current,
        skills: skillsRef.current,
        goal: goalRef.current,
        goalExpanded: goalExpandedRef.current,
      })
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [p.sessionId])
}
