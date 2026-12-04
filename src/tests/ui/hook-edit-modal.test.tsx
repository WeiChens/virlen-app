/**
 * hook-edit-modal · 编辑器的组成与几条硬约定。
 *
 * 守五件事：
 *  ① 脚本区是**真的代码编辑器**（且带补全），不是 textarea；
 *  ② 出错策略用公共 `Select`（原生 `<select>` 在深色主题下只有系统配色、宽度也不受控）；
 *  ③ 本页自带按钮样式（`btn-primary` / `btn-secondary` / `icon-btn` 是**分页作用域**的类，
 *     仓库里没有全局定义 —— 早先直接用类名没带样式，按钮就退化成无边框的原生 button）；
 *  ④ 插入示例模板会同时覆盖 `onError`（屏蔽词模板必须 `block`，否则脚本写坏＝静默放行）；
 *  ⑤ **一个插件一个脚本**：文件名只由 id 推导（没有「脚本文件」输入框），挂载点是复选列表，
 *     入口函数名由后端下发（`knownHooks`），界面不自己写死映射。
 *
 * Monaco 整个换成桩：本用例只看组件接线，编辑器内部行为由 `hook-completions.test.ts` 守。
 */
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'

vi.mock('@/ui/components/code-editor/CodeEditor', () => ({
  default: ({
    value,
    suggest,
    readOnly,
    fullscreen,
    typeCheck,
    onMarkers,
    onFullscreenChange,
    onSave,
  }: any) => (
    <div
      className="stub-code-editor"
      data-suggest={String(!!suggest)}
      data-readonly={String(!!readOnly)}
      data-fullscreen={String(!!fullscreen)}
      data-typecheck={String(!!typeCheck)}>
      {value}
      {/* 全屏工具条上的两个按钮：本用例只看组件接线，真正的工具条在 code-editor-fullscreen 里守 */}
      <button
        type="button"
        className="stub-exit-fullscreen"
        onClick={() => onFullscreenChange?.(false)}
      />
      <button type="button" className="stub-save" onClick={() => onSave?.()} />
      {/* 诊断回传：真实编辑器由 TS 语言服务驱动，这里手推一批标记 */}
      <button type="button" className="stub-markers" onClick={() => onMarkers?.([{ severity: 8 }])} />
    </div>
  ),
}))
// 该模块在加载时注册补全 provider（会拉起 monaco）：这里只要语言 id
vi.mock('@/ui/pages/Settings/hook-completions', () => ({
  HOOK_SCRIPT_LANGUAGE: 'typescript',
}))
// TS 语言服务在 jsdom 里没有 worker：只要它导出的那个计数函数
vi.mock('@/monaco/tsService', () => ({
  countErrorMarkers: (markers: { severity: number }[] | null) =>
    (markers ?? []).filter((marker) => marker.severity === 8).length,
  isTsTypeCheckReady: () => false,
}))
vi.mock('@/ui/components/shared/Toast', () => ({ showToast: vi.fn() }))
// 保存链路要断言「介绍字段真的进了清单」：repo 换成桩（不桩就落到 noop 实现，什么也看不到）
const { repo } = vi.hoisted(() => ({
  repo: {
    isAvailable: () => true,
    list: vi.fn(),
    upsert: vi.fn(),
    remove: vi.fn(),
    setEnabled: vi.fn(),
    readScript: vi.fn(),
    writeScript: vi.fn(),
    checkScript: vi.fn(),
  },
}))
vi.mock('@/infrastructure/hooks/repo', () => ({ hooksRepo: repo }))

import HookEditModal from '@/ui/pages/Settings/hook-edit-modal'
import { showToast } from '@/ui/components/shared/Toast'
import type { HookLimits, HookPointInfo } from '@/domain/hooks'

;(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true

const LIMITS: HookLimits = { minTimeoutMs: 10, maxTimeoutMs: 2000, defaultTimeoutMs: 200 }
const KNOWN_HOOKS: HookPointInfo[] = [{ hook: 'request.before', entry: 'onRequest' }]

let host: HTMLDivElement
let root: ReturnType<typeof createRoot>

/** 渲染「新建」态弹窗（编辑态要多给 readScript 桩，本用例不涉及） */
function render() {
  host = document.createElement('div')
  document.body.appendChild(host)
  root = createRoot(host)
  act(() =>
    root.render(
      <HookEditModal
        visible
        entry={null}
        limits={LIMITS}
        knownHooks={KNOWN_HOOKS}
        dir="/data/hooks"
        onClose={() => {}}
        onSaved={() => {}}
      />,
    ),
  )
}

/** 按文案找按钮（模板按钮与段头动作都是普通 button） */
function button(label: string) {
  return Array.from(document.querySelectorAll<HTMLButtonElement>('.hook-editor button')).find(
    (node) => node.textContent?.trim() === label,
  )
}

/** 受控 input 要用原生 setter 才能触发 React 的 onChange */
function typeInto(input: HTMLInputElement, value: string) {
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!
  setter.call(input, value)
  act(() => {
    input.dispatchEvent(new Event('input', { bubbles: true }))
  })
}

const editorText = () =>
  document.querySelector('.stub-code-editor')?.textContent ?? ''

/** textarea 用的是它自己的 value setter（HTMLInputElement 的不管用） */
function typeIntoArea(area: HTMLTextAreaElement, value: string) {
  const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!
  setter.call(area, value)
  act(() => {
    area.dispatchEvent(new Event('input', { bubbles: true }))
  })
}

beforeEach(() => {
  document.body.innerHTML = ''
  vi.mocked(showToast).mockClear()
  repo.upsert.mockReset().mockResolvedValue({ ok: true, id: '' })
  repo.checkScript
    .mockReset()
    .mockResolvedValue({ ok: true, diagnostics: [], jsBytes: 0 })
  repo.writeScript
    .mockReset()
    .mockResolvedValue({ ok: true, saved: true, path: '', diagnostics: [] })
  render()
})

afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

it('脚本区用代码编辑器，并打开补全 + TS 类型检查', () => {
  expect(document.querySelector('.stub-code-editor')).not.toBeNull()
  // 弹窗里不再有承载脚本的 textarea
  expect(document.querySelector('#hook-id')).not.toBeNull()
  expect(document.querySelector('.stub-code-editor')!.getAttribute('data-suggest')).toBe('true')
  // 类型检查是这次改造的核心：编辑器得拿到 typeCheck 才会去加载 TS 语言服务
  expect(document.querySelector('.stub-code-editor')!.getAttribute('data-typecheck')).toBe('true')
})

it('出错策略走公共 Select（没有原生 select）', () => {
  expect(document.querySelector('select')).toBeNull()
  const select = document.querySelector('.hook-editor .custom-select')
  expect(select).not.toBeNull()
  expect(select!.textContent).toContain('继续（放行本次请求）')
})

it('启用开关走公共 Toggle 组件', () => {
  const toggle = document.querySelector('.hook-switches .virlen-toggle')
  expect(toggle).not.toBeNull()
  expect(toggle!.querySelector('input')!.getAttribute('role')).toBe('switch')
})

it('弹窗按钮用的是 Modal 自己的取消 / 确认样式', () => {
  expect(document.querySelector('.modal-footer .btn-cancel')?.textContent).toBe('取消')
  expect(document.querySelector('.modal-footer .btn-confirm')?.textContent).toBe('保存')
})

it('挂载点是复选列表，并显示该点的入口函数名', () => {
  const points = document.querySelectorAll('.hook-point')
  expect(points.length).toBe(KNOWN_HOOKS.length)
  const point = points[0]
  expect(point.textContent).toContain('request.before')
  // 入口函数名来自后端下发的 knownHooks（不是前端写死的第二份映射）
  expect(point.textContent).toContain('onRequest')
  const box = point.querySelector<HTMLInputElement>('input[type="checkbox"]')
  expect(box).not.toBeNull()
  // 新插件默认勾上 request.before
  expect(box!.checked).toBe(true)
  expect(point.className).toContain('is-checked')
})

it('脚本文件名只由 id 推导：没有脚本文件输入框，也不再有试跑面板', () => {
  expect(document.querySelector('#hook-entry')).toBeNull()
  expect(document.querySelector('.hook-editor-test')).toBeNull()
  expect(document.querySelector('.hook-probe-report')).toBeNull()
  // id 一改，挂载点段头的文件名提示跟着变（脚本是 .ts，后端要剥类型）
  typeInto(document.querySelector('#hook-id') as HTMLInputElement, 'add-org')
  expect(document.querySelector('.hook-section-head .hook-editor-muted')!.textContent).toContain(
    'add-org.ts',
  )
})

it('插入「屏蔽关键字」模板：脚本被替换，同时把 onError 切到拦截', () => {
  act(() => button('屏蔽关键字')!.click())

  expect(editorText()).toContain('block: true')
  // onError 必须跟着模板变成「拦截本次请求并报错」
  expect(document.querySelector('.hook-editor .custom-select')!.textContent).toContain(
    '拦截本次请求并报错',
  )
})

it('本页自带按钮样式：btn-primary / btn-secondary / icon-btn 都在 hooks-settings.scss 里', () => {
  const scss = readFileSync(
    resolve(process.cwd(), 'src/ui/pages/Settings/hooks-settings.scss'),
    'utf8',
  )
  // 这些类在仓库里没有全局定义（见 mcp-settings.scss 顶部同一句注释）
  for (const cls of ['.btn-primary', '.btn-secondary', '.icon-btn', '.link-btn']) {
    expect(scss).toContain(cls)
  }
})

it('介绍字段：文本框、限 120 字，保存时随清单一并提交', async () => {
  const area = document.querySelector<HTMLTextAreaElement>('#hook-description')
  expect(area).not.toBeNull()
  // 120 字：一行卡片放得下两行字，再长列表就变成段落了
  expect(area!.getAttribute('maxlength')).toBe('120')

  typeInto(document.querySelector('#hook-id') as HTMLInputElement, 'add-org-header')
  typeIntoArea(area!, '  给组织内网的请求带上 X-Org-Id 请求头  ')
  await act(async () => {
    document.querySelector<HTMLButtonElement>('.modal-footer .btn-confirm')!.click()
  })

  expect(repo.upsert).toHaveBeenCalledTimes(1)
  // 两端空白要去掉（否则列表里会出现一个空一格的名字下的空白行）
  expect(repo.upsert.mock.calls[0][0]).toMatchObject({
    id: 'add-org-header',
    description: '给组织内网的请求带上 X-Org-Id 请求头',
  })
})

it('脚本可以全屏：段头按钮切换 fullscreen（全屏只是放大，不另开编辑器实例）', () => {
  const editor = () => document.querySelector('.stub-code-editor')!
  expect(editor().getAttribute('data-fullscreen')).toBe('false')
  // 普通态只有「全屏」
  expect(button('全屏')).toBeTruthy()
  expect(button('退出全屏')).toBeUndefined()

  act(() => button('全屏')!.click())
  expect(editor().getAttribute('data-fullscreen')).toBe('true')
  // 段头按钮跟着回显当前状态（与全屏工具条上的「退出全屏」是两个入口）
  expect(button('退出全屏')).toBeTruthy()

  act(() => button('退出全屏')!.click())
  expect(editor().getAttribute('data-fullscreen')).toBe('false')
})

it('全屏工具条上的保存 = 页脚的保存：校验 → 清单 → 正文', async () => {
  typeInto(document.querySelector('#hook-id') as HTMLInputElement, 'add-org-header')

  await act(async () => {
    document.querySelector<HTMLButtonElement>('.stub-save')!.click()
  })

  expect(repo.upsert).toHaveBeenCalledTimes(1)
  expect(repo.writeScript).toHaveBeenCalledTimes(1)
})

it('全屏工具条的「退出全屏」会写回状态（Esc 走同一条回调）', () => {
  act(() => button('全屏')!.click())
  expect(document.querySelector('.stub-code-editor')!.getAttribute('data-fullscreen')).toBe(
    'true',
  )

  act(() => document.querySelector<HTMLButtonElement>('.stub-exit-fullscreen')!.click())

  expect(document.querySelector('.stub-code-editor')!.getAttribute('data-fullscreen')).toBe(
    'false',
  )
})

it('编译不过就不保存：不调 onSaved，诊断带行列显示在编辑器下方', async () => {
  const onSaved = vi.fn()
  // 重新渲染一份带 onSaved 的（beforeEach 里那份拿不到它）
  act(() => root.unmount())
  host = document.createElement('div')
  document.body.appendChild(host)
  root = createRoot(host)
  act(() =>
    root.render(
      <HookEditModal
        visible
        entry={null}
        limits={LIMITS}
        knownHooks={KNOWN_HOOKS}
        dir="/data/hooks"
        onClose={() => {}}
        onSaved={onSaved}
      />,
    ),
  )

  repo.writeScript.mockResolvedValueOnce({
    ok: false,
    saved: false,
    path: '/data/hooks/x.ts',
    error: '脚本编译失败：第 2 行第 18 列：Unexpected token',
    diagnostics: [{ line: 2, column: 18, message: 'Unexpected token' }],
  })
  typeInto(document.querySelector('#hook-id') as HTMLInputElement, 'add-org')

  await act(async () => {
    document.querySelector<HTMLButtonElement>('.modal-footer .btn-confirm')!.click()
  })

  expect(onSaved).not.toHaveBeenCalled()
  // 行列必须原样展示：用户靠它去编辑器里跳
  const diags = document.querySelector('.hook-script-diags')
  expect(diags?.textContent).toContain('第 2 行第 18 列')
  expect(diags?.textContent).toContain('Unexpected token')
  // 一次性提示也要说清楚没保存
  expect(vi.mocked(showToast).mock.calls.map((c) => String(c[0])).join(' ')).toContain(
    'Unexpected token',
  )
})

it('编译校验不通过时连清单都不落（避免「已启用 + 跑旧脚本」）', async () => {
  // ⚠️ 顺序不变量：先校验、再落清单。反过来时界面说「未保存」，清单其实已经生效了，
  //    而磁盘上还是旧脚本 —— 那个新加的挂载点就是「配置好好的、一次也不跑」。
  repo.checkScript.mockResolvedValueOnce({
    ok: false,
    diagnostics: [{ line: 3, column: 5, message: 'Unexpected token' }],
    jsBytes: 0,
  })
  typeInto(document.querySelector('#hook-id') as HTMLInputElement, 'guard')

  await act(async () => {
    document.querySelector<HTMLButtonElement>('.modal-footer .btn-confirm')!.click()
  })

  expect(repo.upsert).not.toHaveBeenCalled()
  expect(repo.writeScript).not.toHaveBeenCalled()
  expect(document.querySelector('.hook-script-diags')?.textContent).toContain(
    '第 3 行第 5 列',
  )
})

it('状态条显示类型错误数（TS 语言服务算的，与能不能保存无关）', () => {
  expect(document.querySelector('.hook-script-status')?.textContent).toContain('没有问题')

  act(() => document.querySelector<HTMLButtonElement>('.stub-markers')!.click())

  expect(document.querySelector('.hook-script-status')?.textContent).toContain('1 处类型错误')
})
