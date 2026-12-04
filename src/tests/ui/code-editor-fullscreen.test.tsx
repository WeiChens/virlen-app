/**
 * CodeEditor 的全屏编辑（受控）。
 *
 * 守四件事：
 *  ① 默认不铺满、不渲染工具条（别的调用方传不传 `fullscreen` 都一样）；
 *  ② 全屏时容器进入 `is-fullscreen`、编辑器高度改成 100%、工具条上有「退出全屏」；
 *  ③ `onSave` 传了才出现「保存」（全屏盖住了弹窗页脚，这是唯一的保存入口）；
 *  ④ **Esc 的归属**：全屏时 Esc 先退全屏、且不冒泡到 document（否则 Modal 的
 *     `document.addEventListener('keydown')` 会把整个弹窗关掉，脚本一起没）；
 *     但补全面板 / 查找框开着时，这一次 Esc 让给 Monaco。
 *
 * jsdom 里没有真 Monaco：`@monaco-editor/react` 换成只记录 props 的桩（见其余 code-editor 用例）。
 */
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot } from 'react-dom/client'

vi.mock('@/utils/clipboard', () => ({
  copyText: vi.fn(async () => true),
  readClipboardText: vi.fn(async () => ''),
}))
vi.mock('@/ui/components/shared/Toast', () => ({
  showToast: vi.fn(),
  useToast: (): unknown => ({ Toast: (): null => null, showToast: vi.fn() }),
}))
/** monaco 在 jsdom 里导入即崩（缺 CSS.escape）：编辑器本体整个换掉 */
vi.mock('@/monaco/setupMonaco', () => ({
  monaco: { KeyMod: { CtrlCmd: 2048 }, KeyCode: { KeyS: 49 } },
  virlenDarkTheme: {},
}))
/** 模块顶层直接引的那份 contrib 也要挡（它不经过 setupMonaco） */
vi.mock('monaco-editor/editor/contrib/find/browser/findController.js', () => ({}))

const editorProps = vi.hoisted(() => ({ current: null as Record<string, unknown> | null }))

vi.mock('@monaco-editor/react', async () => {
  const React = await import('react')
  /** 编辑器替身：记录 props 供断言，挂载时回调 onMount（组件在那里接右键 / Ctrl+S） */
  const Editor = (props: Record<string, unknown>) => {
    editorProps.current = props
    const onMount = props.onMount as ((editor: unknown) => void) | undefined
    const editor = {
      updateOptions: vi.fn(),
      addCommand: vi.fn(),
      onDidDispose: vi.fn(),
      getDomNode: (): null => null,
      getModel: (): null => null,
      getSelections: (): never[] => [],
      getPosition: (): null => null,
      focus: vi.fn(),
    }
    React.useEffect(() => {
      onMount?.(editor)
      // 只在挂载时回调一次（真组件也是 onMount 一次）
      // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [])
    return React.createElement('div', { className: 'mono-dom' })
  }
  return { default: Editor, Editor, loader: { config: (): void => {} } }
})

import CodeEditor from '@/ui/components/code-editor/CodeEditor'

;(globalThis as never as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT =
  true

let host: HTMLDivElement
let root: ReturnType<typeof createRoot>

type Props = {
  fullscreen?: boolean
  onFullscreenChange?: (next: boolean) => void
  onSave?: () => void
}

async function render(props: Props = {}) {
  host = document.createElement('div')
  document.body.appendChild(host)
  root = createRoot(host)
  await act(async () => {
    root.render(<CodeEditor value="abc" onChange={() => {}} {...props} />)
  })
}

/** 重新渲染同一个根（受控状态变化走这里，不重建编辑器） */
async function rerender(props: Props) {
  await act(async () => {
    root.render(<CodeEditor value="abc" onChange={() => {}} {...props} />)
  })
}

const container = () => document.querySelector<HTMLDivElement>('.code-editor')!
const bar = () => document.querySelector('.code-editor-fs-bar')
const barButton = (label: string) =>
  [...document.querySelectorAll<HTMLButtonElement>('.code-editor-fs-btn')].find(
    (node) => node.textContent?.trim() === label,
  )

/** 在编辑器内部按 Esc（组件的监听挂在 .code-editor 上、捕获阶段） */
async function pressEscape(target: Element = document.querySelector('.mono-dom')!) {
  const event = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })
  await act(async () => {
    target.dispatchEvent(event)
  })
  return event
}

beforeEach(() => {
  document.body.innerHTML = ''
  editorProps.current = null
})

afterEach(() => {
  act(() => root?.unmount())
  host?.remove()
  document.body.innerHTML = ''
})

it('默认：不铺满、没有工具条，高度走 height 属性', async () => {
  await render()

  expect(container().className).not.toContain('is-fullscreen')
  expect(bar()).toBeNull()
  expect(editorProps.current?.height).toBe(180)
})

it('全屏：容器铺满 / 编辑器 100% / 有「退出全屏」但没有「保存」（没传 onSave）', async () => {
  await render({ fullscreen: true })

  expect(container().className).toContain('is-fullscreen')
  expect(bar()).not.toBeNull()
  // 工具条标题取 ariaLabel（这里没传，退回「全屏编辑」）
  expect(bar()!.textContent).toContain('全屏编辑')
  expect(editorProps.current?.height).toBe('100%')
  expect(barButton('退出全屏')).toBeTruthy()
  expect(barButton('保存')).toBeUndefined()
})

it('点「退出全屏」回调 onFullscreenChange(false)', async () => {
  const onFullscreenChange = vi.fn()
  await render({ fullscreen: true, onFullscreenChange })

  await act(async () => {
    barButton('退出全屏')!.click()
  })

  expect(onFullscreenChange).toHaveBeenCalledWith(false)
})

it('传了 onSave：工具条上多一个「保存」（全屏盖住了弹窗页脚，这是唯一的保存入口）', async () => {
  const onSave = vi.fn()
  await render({ fullscreen: true, onSave })

  const save = barButton('保存')
  expect(save).toBeTruthy()
  await act(async () => {
    save!.click()
  })
  expect(onSave).toHaveBeenCalledTimes(1)
})

it('Esc：先退全屏，且不冒泡出去（Modal 的 Esc 关闭监听在 document 上）', async () => {
  const onFullscreenChange = vi.fn()
  const documentKeydown = vi.fn()
  document.addEventListener('keydown', documentKeydown)
  await render({ fullscreen: true, onFullscreenChange })

  const event = await pressEscape()

  expect(onFullscreenChange).toHaveBeenCalledWith(false)
  // 捕获阶段就 stopPropagation 了：document 上那条「Esc 关弹窗」收不到
  expect(documentKeydown).not.toHaveBeenCalled()
  expect(event.defaultPrevented).toBe(true)
  document.removeEventListener('keydown', documentKeydown)
})

it('补全面板开着时 Esc 让给 Monaco（先关面板，不退出全屏）', async () => {
  const onFullscreenChange = vi.fn()
  await render({ fullscreen: true, onFullscreenChange })

  const suggest = document.createElement('div')
  suggest.className = 'suggest-widget visible'
  container().appendChild(suggest)

  await pressEscape()
  expect(onFullscreenChange).not.toHaveBeenCalled()

  // 面板关掉后再按一次，才退全屏
  suggest.remove()
  await pressEscape()
  expect(onFullscreenChange).toHaveBeenCalledWith(false)
})

it('不在全屏时 Esc 不管（留给弹窗自己）', async () => {
  const onFullscreenChange = vi.fn()
  await render({ onFullscreenChange })

  await pressEscape()

  expect(onFullscreenChange).not.toHaveBeenCalled()
})

it('从全屏切回普通态：工具条消失、高度还原', async () => {
  await render({ fullscreen: true })
  await rerender({ fullscreen: false })

  expect(bar()).toBeNull()
  expect(container().className).not.toContain('is-fullscreen')
  expect(editorProps.current?.height).toBe(180)
})
