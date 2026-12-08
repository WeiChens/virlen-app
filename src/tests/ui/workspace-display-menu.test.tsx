/**
 * 工作目录按钮的**右键菜单**（`components/workspace-display`）。
 *
 * 用户要的两项，语义完全不同，不能混：
 * 1. 「切换工作目录」→ 目录选择器 → 有会话交给父层（`onSwitchWorkspace`：确认草稿 / 关旧标签 /
 *    走 core 落库）；无会话只改「下一条新建会话」的目录（`setValue`）。
 * 2. 「编辑器打开」→ `editorService.openDirectory`（**不是** `openFile`：那套模板带 `:${line}`，
 *    会把目录当成「第 0 行的文件」）。
 * 另外：左键行为一个字没变（有会话 = 打开文件夹），右键菜单是**追加**的入口。
 */
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot } from 'react-dom/client'

const { openMock, openPathMock, openDirectoryMock, storeState } = vi.hoisted(() => ({
  openMock: vi.fn(),
  openPathMock: vi.fn(),
  openDirectoryMock: vi.fn(async () => ({ ok: true })),
  storeState: { currentSessionId: null as string | null },
}))

vi.mock('@tauri-apps/plugin-dialog', () => ({ open: openMock }))
vi.mock('@tauri-apps/plugin-opener', () => ({ openPath: openPathMock }))
vi.mock('@/ui/store', () => ({
  chatState: {
    get value() {
      return { currentSessionId: storeState.currentSessionId }
    },
  },
}))
vi.mock('@/ui/components/shared/Toast', () => ({ showToast: vi.fn() }))
vi.mock('@/services/editor-service', () => ({
  editorService: {
    openDirectory: openDirectoryMock,
    isEnabled: () => true,
  },
}))

import { WorkspaceDisplay } from '@/ui/pages/chat/components/workspace-display'

;(globalThis as never as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT =
  true

let root: ReturnType<typeof createRoot> | null = null

async function mount(props: {
  value?: string
  setValue?: (v: string) => void
  onSwitchWorkspace?: (dir: string) => void | Promise<void>
}) {
  const host = document.createElement('div')
  document.body.appendChild(host)
  root = createRoot(host)
  await act(async () => {
    root!.render(
      <WorkspaceDisplay
        value={props.value ?? 'E:/ws'}
        setValue={props.setValue ?? (() => {})}
        workspaces={[]}
        onSwitchWorkspace={props.onSwitchWorkspace}
      />,
    )
  })
  return host
}

/** 在按钮上右键 → 等菜单上屏 */
async function rightClick(host: HTMLElement) {
  const btn = host.querySelector('.workspace-btn') as HTMLElement
  await act(async () => {
    btn.dispatchEvent(
      new MouseEvent('contextmenu', { bubbles: true, clientX: 20, clientY: 20 }),
    )
  })
  return Array.from(document.querySelectorAll('[role="menuitem"]')).map(
    (el) => el as HTMLButtonElement,
  )
}

async function clickItem(label: string) {
  const item = Array.from(
    document.querySelectorAll<HTMLButtonElement>('[role="menuitem"]'),
  ).find((el) => el.textContent === label)
  if (!item) throw new Error(`菜单里没有「${label}」`)
  await act(async () => {
    item.click()
  })
  // onClick 是 async：等它跑完再断言
  await act(async () => {})
}

beforeEach(() => {
  openMock.mockReset()
  openPathMock.mockReset()
  openDirectoryMock.mockClear()
  storeState.currentSessionId = null
})

afterEach(() => {
  act(() => root?.unmount())
  root = null
  document.body.innerHTML = ''
})

it('右键出两项：切换工作目录 / 编辑器打开', async () => {
  const host = await mount({})
  const items = await rightClick(host)
  expect(items.map((el) => el.textContent)).toEqual([
    '切换工作目录',
    '编辑器打开',
  ])
})

it('有会话：选完目录交给父层（确认草稿 / 关标签 / 落库都在那边），不直接改 selectedWorkspace', async () => {
  storeState.currentSessionId = 's1'
  openMock.mockResolvedValue('E:\\next')
  const setValue = vi.fn()
  const onSwitch = vi.fn()
  const host = await mount({ setValue, onSwitchWorkspace: onSwitch })

  await rightClick(host)
  await clickItem('切换工作目录')

  expect(openMock).toHaveBeenCalledWith(
    expect.objectContaining({ directory: true, defaultPath: 'E:/ws' }),
  )
  expect(onSwitch).toHaveBeenCalledWith('E:/next')
  expect(setValue).not.toHaveBeenCalled()
})

it('无会话：只写「下一条新建会话」的目录', async () => {
  openMock.mockResolvedValue('E:/next')
  const setValue = vi.fn()
  const onSwitch = vi.fn()
  const host = await mount({ setValue, onSwitchWorkspace: onSwitch })

  await rightClick(host)
  await clickItem('切换工作目录')

  expect(setValue).toHaveBeenCalledWith('E:/next')
  expect(onSwitch).not.toHaveBeenCalled()
})

it('取消目录选择 → 什么都不改', async () => {
  openMock.mockResolvedValue(null)
  const setValue = vi.fn()
  const host = await mount({ setValue })

  await rightClick(host)
  await clickItem('切换工作目录')

  expect(setValue).not.toHaveBeenCalled()
})

it('编辑器打开：走 openDirectory（目录不能套「定位到某行」的模板）', async () => {
  const host = await mount({ value: 'E:/ws' })
  await rightClick(host)
  await clickItem('编辑器打开')

  expect(openDirectoryMock).toHaveBeenCalledWith('E:/ws')
})

it('没有工作目录时「编辑器打开」是禁用的（点了也没反应）', async () => {
  const host = await mount({ value: '' })
  const items = await rightClick(host)
  const editorItem = items.find((el) => el.textContent === '编辑器打开')!
  expect(editorItem.disabled).toBe(true)
})
