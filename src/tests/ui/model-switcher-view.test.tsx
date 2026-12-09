/**
 * 聊天输入框「模型下拉」—— 列表 / 标签两种视图。
 *
 * 真机痛点：模型一多，竖排列表一行一个模型，同一屏只能扫到十几条；短模型名（`o3`、`gpt-4o`）
 * 各占一整行更是浪费。标签视图把每个模型做成 chip 横向铺开、超出换行，面板同时放宽加高。
 *
 * 这里钉住视图开关的**行为契约**：
 *  1. 默认列表视图，切换按钮在检索框右侧（不是另起一行）；
 *  2. 切过去：条目变成 chip、分组头还在、当前模型仍高亮，焦点回到检索框（切完能接着打字）；
 *  3. 标签视图里检索 / 无匹配提示 / ↑↓ Enter 全部照旧（两种视图共用一维序列与光标）；
 *  4. 切得回来，选择落盘（下次打开还是这一档）；
 *  5. 新增文案都在 `en-US.json` 里（铁律 7）。
 *
 * 环境：happy-dom 不做布局，居中滚动 effect 读到全 0 会自己跳过（滚动语义另见
 * model-switcher-scroll.test.tsx），本文件只断言结构与选择结果。
 */
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { act } from 'react'
import { runInAction } from 'mobx'
import { createRoot } from 'react-dom/client'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import ModelSwitcher from '@/ui/pages/chat/components/modals/model-switcher'
import { settingsState } from '@/ui/store/settingStore'
import { chatState } from '@/ui/store/chatState'
import type { ProviderConfig } from '@/types'

;(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true

/** 与组件同名的存储键（偏好在面板关闭后仍要保留） */
const VIEW_KEY = '_model_switcher_view'

function provider(id: string, name: string, models: string[]): ProviderConfig {
  return {
    id,
    name,
    templateName: 'custom',
    type: 'openai',
    apiKey: '',
    baseUrl: '',
    models,
    enabled: true,
    createdAt: 0,
    updatedAt: 0,
  }
}

const PROVIDERS = () => [
  provider('p1', 'OpenAI 官方', ['gpt-4o', 'gpt-4o-mini', 'o3-mini']),
  provider('p2', 'Anthropic', ['claude-3-7-sonnet', 'claude-3-5-haiku']),
  provider('p3', '本地 Ollama', []),
]

const ALL_MODELS = [
  'gpt-4o',
  'gpt-4o-mini',
  'o3-mini',
  'claude-3-7-sonnet',
  'claude-3-5-haiku',
]

describe('模型下拉 —— 列表 / 标签视图', () => {
  let container: HTMLDivElement
  let root: ReturnType<typeof createRoot>

  beforeEach(() => {
    localStorage.clear()
    container = document.createElement('div')
    document.body.appendChild(container)
    root = createRoot(container)
  })

  afterEach(() => {
    act(() => root.unmount())
    container.remove()
    localStorage.clear()
    runInAction(() => {
      settingsState.value.providers = []
      chatState.setValue('selectModel', null)
      chatState.setValue('currentSessionId', null)
    })
  })

  function mount(selected: { providerConfigId: string; modelId: string } | null) {
    runInAction(() => {
      settingsState.value.providers = PROVIDERS()
      chatState.setValue('currentSessionId', null)
      chatState.setValue('selectModel', selected)
    })
    act(() => root.render(<ModelSwitcher />))
  }

  function open(selected = { providerConfigId: 'p1', modelId: 'gpt-4o' }) {
    mount(selected)
    act(() => container.querySelector<HTMLButtonElement>('.model-switcher-trigger')!.click())
  }

  const panel = () => container.querySelector('.model-dropdown')
  const searchInput = () =>
    container.querySelector<HTMLInputElement>('.dropdown-search input')!
  const toggleBtn = () =>
    container.querySelector<HTMLButtonElement>('.dropdown-search .dropdown-view-toggle')!
  const headers = () =>
    Array.from(container.querySelectorAll('.provider-group-name')).map((el) => el.textContent)
  const rowNames = () =>
    Array.from(container.querySelectorAll('.dropdown-model-item .model-name')).map(
      (el) => el.textContent,
    )
  const chipNames = () =>
    Array.from(container.querySelectorAll('.dropdown-model-chip .model-name')).map(
      (el) => el.textContent,
    )
  const isChipView = () => panel()!.classList.contains('is-chip-view')

  function clickToggle() {
    act(() => toggleBtn().click())
  }

  function type(value: string) {
    const input = searchInput()
    act(() => {
      const setter = Object.getOwnPropertyDescriptor(
        HTMLInputElement.prototype,
        'value',
      )?.set
      setter?.call(input, value)
      input.dispatchEvent(new Event('input', { bubbles: true }))
    })
  }

  function press(key: string) {
    act(() => {
      searchInput().dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }))
    })
  }

  it('默认列表视图：切换按钮就在检索框右侧，不另起一行', () => {
    open()

    expect(isChipView()).toBe(false)
    // 检索行只有两格：输入框那一格 + 右侧的切换按钮
    const row = container.querySelector('.dropdown-search')!
    expect(Array.from(row.children).map((el) => el.className)).toEqual([
      'dropdown-search-field',
      'dropdown-view-toggle',
    ])
    expect(toggleBtn().getAttribute('title')).toBe('切换为标签视图')
    expect(toggleBtn().getAttribute('aria-pressed')).toBe('false')
    expect(rowNames()).toEqual(ALL_MODELS)
  })

  it('切到标签视图：条目变成 chip、分组头保留、当前模型仍高亮、焦点回到检索框', () => {
    open()
    clickToggle()

    expect(isChipView()).toBe(true)
    // 同一批模型、同样的顺序，只是换了外壳
    expect(chipNames()).toEqual(ALL_MODELS)
    expect(rowNames()).toEqual([])
    expect(headers()).toEqual(['OpenAI 官方', 'Anthropic', '本地 Ollama'])
    // 有模型的供应商才铺 chip（空的那家仍只有一行提示，不出现一个空 grid）
    expect(container.querySelectorAll('.dropdown-model-chips')).toHaveLength(2)
    // 当前模型（gpt-4o）仍然是 active；光标跟着视图一起保留
    expect(
      container.querySelector('.dropdown-model-chip.active .model-name')?.textContent,
    ).toBe('gpt-4o')
    expect(
      container.querySelector('.dropdown-model-chip.is-cursor .model-name')?.textContent,
    ).toBe('gpt-4o')
    // 切完还能接着打字：焦点不许留在按钮上
    expect(document.activeElement).toBe(searchInput())
    expect(toggleBtn().getAttribute('title')).toBe('切换为列表视图')
    expect(toggleBtn().getAttribute('aria-pressed')).toBe('true')
  })

  it('标签视图里检索照旧：按模型名 / 供应商名过滤，无匹配给提示', () => {
    open()
    clickToggle()

    type('claude')
    expect(chipNames()).toEqual(['claude-3-7-sonnet', 'claude-3-5-haiku'])
    expect(headers()).toEqual(['Anthropic'])

    type('zzz')
    expect(chipNames()).toEqual([])
    expect(container.querySelector('.dropdown-no-match')?.textContent).toBe(
      '没有匹配「zzz」的模型',
    )
  })

  it('标签视图里 ↑↓ + Enter 仍然能选（两种视图共用一维光标）', () => {
    open()
    clickToggle()

    type('claude')
    expect(
      container.querySelector('.dropdown-model-chip.is-cursor .model-name')?.textContent,
    ).toBe('claude-3-7-sonnet')

    press('ArrowDown')
    expect(
      container.querySelector('.dropdown-model-chip.is-cursor .model-name')?.textContent,
    ).toBe('claude-3-5-haiku')

    press('Enter')
    expect(chatState.value.selectModel).toEqual({
      providerConfigId: 'p2',
      modelId: 'claude-3-5-haiku',
    })
    expect(panel()).toBeNull()
  })

  it('切得回来，选择落盘', () => {
    open()
    clickToggle()
    expect(localStorage.getItem(VIEW_KEY)).toBe('chips')

    clickToggle()
    expect(isChipView()).toBe(false)
    expect(rowNames()).toEqual(ALL_MODELS)
    expect(container.querySelector('.dropdown-model-chip')).toBeNull()
    expect(localStorage.getItem(VIEW_KEY)).toBe('list')
  })

  it('打开时按上次选的视图渲染（偏好跨开关保留）', () => {
    localStorage.setItem(VIEW_KEY, 'chips')
    open()

    expect(isChipView()).toBe(true)
    expect(chipNames()).toEqual(ALL_MODELS)
  })

  it('存储里的取值不认识时回落到列表视图', () => {
    localStorage.setItem(VIEW_KEY, 'whatever')
    open()

    expect(isChipView()).toBe(false)
    expect(rowNames()).toEqual(ALL_MODELS)
  })

  it('新增文案都在 en-US.json 里（铁律 7）', () => {
    const dict = JSON.parse(
      readFileSync(resolve(process.cwd(), 'src/ui/i18n/lang/en-US.json'), 'utf8'),
    ) as Record<string, string>
    const src = readFileSync(
      resolve(process.cwd(), 'src/ui/pages/chat/components/modals/model-switcher.tsx'),
      'utf8',
    )
    const missing: string[] = []
    for (const m of src.matchAll(/\bt(?:pl)?\(\s*'([^']+)'/g)) {
      if (!(m[1] in dict)) missing.push(m[1])
    }
    expect(missing).toEqual([])
  })
})
