/**
 * TodoStatusIcon — 任务行的状态图标（三个状态三套图形）。
 *
 * 为什么不用 `○ ▶ ✓` 这类文字字形：不同平台的字体对它们的**字重、基线、实际字宽**都不同，
 * 23px 的圆里会出现「○ 偏细、▶ 偏右、✓ 溢出」的错位，而且颜色只能靠 `color` 一股脑染。
 * 改成内联 SVG 后：几何由自己画，颜色走 `currentColor`，三个状态的识别靠**形状**而非字形。
 *
 * 图形语义（顺序即点击切换顺序）：
 * - `pending`     空心细环 —— 还没开始；
 * - `in_progress` 3/4 弧 + 底环（弧缓慢旋转）—— 正在做，也会动；
 * - `completed`   实心圆 + 白色对勾 —— 做完了。
 *
 * 旋转只作用在那段弧上（`todo-status-arc`），`prefers-reduced-motion` 由 App.css 全局降级，
 * 降级后留下的是静态 3/4 弧，形状本身仍与另两个状态可区分。
 */
import type { TodoStatus } from '@/domain/todo/types'

export default function TodoStatusIcon({ status }: { status: TodoStatus }) {
  if (status === 'completed') {
    return (
      <svg viewBox="0 0 24 24" className="todo-status-svg" aria-hidden="true">
        <circle cx="12" cy="12" r="9" fill="currentColor" />
        <path
          d="M7.6 12.4l3 3 5.8-6.2"
          fill="none"
          stroke="var(--todo-status-check, #fff)"
          strokeWidth="2.2"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      </svg>
    )
  }

  if (status === 'in_progress') {
    return (
      <svg viewBox="0 0 24 24" className="todo-status-svg" aria-hidden="true">
        {/* 底环：给「还差一截」一个可见的参照，否则 3/4 弧看起来像画歪了 */}
        <circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" strokeWidth="2" opacity="0.25" />
        {/* 3/4 弧：pathLength 归一成 100，dasharray 直接写百分比式的「75 25」 */}
        <circle
          className="todo-status-arc"
          cx="12"
          cy="12"
          r="9"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          pathLength={100}
          strokeDasharray="75 25"
          transform="rotate(-90 12 12)"
        />
      </svg>
    )
  }

  return (
    <svg viewBox="0 0 24 24" className="todo-status-svg" aria-hidden="true">
      <circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" strokeWidth="2" />
    </svg>
  )
}
