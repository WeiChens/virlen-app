/**
 * 任务清单浮层 —— 状态图标 / 进度条 / 跑马灯口径。
 *
 * 三件事一起钉住（都是「看着不对」类缺陷，靠 DOM 断言而不是截图）：
 *  1. **状态图标按状态分明**：三个状态各有自己的 SVG 图形，不再靠 `○ ▶ ✓` 文字字形
 *     （字形在不同平台字重 / 基线都不同，23px 圆里会错位）；
 *  2. **进度条走主题色**：fill 用 `--primary-color`，不再是「没定义过的 --success-color」兜底绿；
 *  3. **任务名带 title**：跑马灯只滚一段，全文靠原生 title 悬停查看；滚动时长按距离换算（约 40px/s）。
 *
 * 环境：happy-dom 不做布局，`measure()` 量不到溢出 → 不会生成 `--todo-marquee-*`，
 * 所以跑马灯只断言纯函数的换算口径。
 */
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { TodoEditor } from '@/ui/pages/chat/components/todo/TodoEditor'
import { marqueeDuration } from '@/ui/pages/chat/components/todo/marquee'
import type { TodoItem } from '@/domain/todo/types'

;(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true

const items: TodoItem[] = [
  { id: 'a', content: '整理需求', status: 'completed' },
  { id: 'b', content: '实现接口', status: 'in_progress' },
  { id: 'c', content: '补测试', status: 'pending' },
]

describe('任务清单浮层 · 状态图标与进度条', () => {
  let container: HTMLDivElement
  let root: ReturnType<typeof createRoot>

  beforeEach(() => {
    container = document.createElement('div')
    document.body.appendChild(container)
    root = createRoot(container)
  })

  afterEach(() => {
    act(() => root.unmount())
    container.remove()
  })

  const mount = () =>
    act(() =>
      root.render(
        <TodoEditor sessionId="s1" effective={items} working={false} />,
      ),
    )

  const statusOf = (i: number) =>
    container.querySelectorAll<HTMLElement>('.todo-row .todo-status')[i]

  it('三个状态各有一套 SVG 图形', () => {
    mount()

    // pending：空心环（一个 circle，无 dasharray、无填充）
    const pending = statusOf(2)
    expect(pending.classList.contains('pending')).toBe(true)
    const pCircle = pending.querySelector('circle')!
    expect(pCircle.getAttribute('stroke-dasharray')).toBeNull()
    expect(pCircle.getAttribute('fill')).toBe('none')

    // in_progress：3/4 弧（dasharray 75/25 + 底环）
    const running = statusOf(1)
    expect(running.classList.contains('in_progress')).toBe(true)
    const arc = running.querySelector('.todo-status-arc')!
    expect(arc.getAttribute('stroke-dasharray')).toBe('75 25')
    expect(running.querySelectorAll('circle')).toHaveLength(2)

    // completed：实心圆 + 对勾（两个子元素，圆是填满的）
    const done = statusOf(0)
    expect(done.classList.contains('completed')).toBe(true)
    expect(done.querySelector('circle')!.getAttribute('fill')).toBe('currentColor')
    expect(done.querySelector('path')!.getAttribute('stroke')).toContain(
      '--todo-status-check',
    )

    // 不再用文字字形
    expect(container.textContent).not.toContain('○')
    expect(container.textContent).not.toContain('▶')
  })

  it('进度条宽度按完成比例，颜色走主题色（样式源）', () => {
    mount()
    const fill = container.querySelector<HTMLElement>('.todo-progress-fill')!
    // 3 项里 1 项完成
    expect(fill.style.width).toBe('33%')

    const scss = readFileSync(
      resolve('src/ui/pages/chat/components/todo/style.scss'),
      'utf8',
    )
    const block = /\.todo-progress-fill\s*\{([^}]*)\}/.exec(scss)?.[1] ?? ''
    expect(block).toContain('background: var(--primary-color')
    // 不再回退到那个从未定义的令牌
    expect(block).not.toMatch(/background:\s*var\(--success-color/)
  })

  it('状态类名与 item.status 对齐（历史 .progress / .done 选择器是死代码）', () => {
    mount()
    const scss = readFileSync(
      resolve('src/ui/pages/chat/components/todo/style.scss'),
      'utf8',
    )
    expect(scss).toContain('&.in_progress')
    expect(scss).toContain('&.completed')
    expect(scss).not.toMatch(/&\.progress\s*\{/)
    expect(scss).not.toMatch(/&\.done\s*\{/)
  })

  it('任务名带原生 title（悬停看全文）', () => {
    mount()
    const titles = Array.from(
      container.querySelectorAll<HTMLElement>('.todo-title'),
    ).map((el) => el.getAttribute('title'))
    expect(titles).toEqual(['整理需求', '实现接口', '补测试'])
  })

  it('滚动时长按距离换算，夹在 1.6s–8s', () => {
    // 40px/s：160px → 4s
    expect(marqueeDuration(-160)).toBe(4)
    // 短溢出保底 1.6s（太快看不清结尾）
    expect(marqueeDuration(-8)).toBe(1.6)
    // 长溢出封顶 8s（再长就像没动）
    expect(marqueeDuration(-800)).toBe(8)
    // 比原先的 16px/s 快 2.5 倍：同一距离时长更短
    expect(marqueeDuration(-160)).toBeLessThan(160 / 16)
  })
})
