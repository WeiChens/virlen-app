/**
 * AutoRespondCountdown — 「AI 将在 N 秒后自动应答」倒计时条（弹窗与会话内卡片共用）。
 *
 * 时钟来源：Rust `agent:user-interaction-request` 的 `autoRespondInMs` → 工具 handles 换算成
 * `autoRespondAt`（epoch ms）随 `showChoice` / `showAuthorization` 下发（见 `pending-interactions.ts`）。
 *
 * ⚠️ 本组件只**显示**，不负责结算：倒计时到点由引擎侧自己用裁决 / 兜底作答，并发
 * `agent:user-interaction-auto-answered`（→ `toolInteractEvent.autoAnswered` 收口弹窗）。
 * 前端绝不按倒计时自己 `resolve` —— 那等于绕开引擎的权威计时（见 `docs/adjudicator-plan.md` §3.1）。
 */
import { useEffect, useState } from 'react'
import { tpl } from '@/ui/i18n'
import './auto-respond-countdown.scss'

/** 剩余秒数（向上取整，最小 0）—— 导出给单测用 */
export function remainSeconds(deadline: number, now: number = Date.now()): number {
  return Math.max(0, Math.ceil((deadline - now) / 1000))
}

export default function AutoRespondCountdown({
  deadline,
}: {
  /** 倒计时截止时刻（epoch ms）；`undefined` = 本次交互没有倒计时（开关关闭 / 不回应的类型） */
  deadline?: number
}) {
  const [now, setNow] = useState(() => Date.now())

  useEffect(() => {
    if (!deadline) return
    setNow(Date.now())
    const timer = setInterval(() => setNow(Date.now()), 1000)
    return () => clearInterval(timer)
  }, [deadline])

  if (!deadline) return null
  const seconds = remainSeconds(deadline, now)
  if (seconds <= 0) return null
  return (
    <div className="auto-respond-countdown" role="status">
      {tpl('AI 将在 $__seconds__ 秒后自动应答', { seconds })}
    </div>
  )
}
