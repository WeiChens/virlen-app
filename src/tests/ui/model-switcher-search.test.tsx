/**
 * 聊天输入框「模型下拉」—— 检索 + 键盘选择。
 *
 * 真机痛点：provider / 模型一多（「自动获取」一次几十上百个），靠滚动找模型不可用。
 * 这里钉住面板的检索行为与键盘路径：
 *  1. 打开即聚焦检索框（省一次点击）；
 *  2. 关键词同时匹配模型名与供应商名，分组标题跟着收敛，空分组不留；
 *  3. 无匹配给出提示而不是空白面板；
 *  4. ↑↓ 移动高亮、Enter 选中并关闭（光标默认落在当前模型上）；
 *  5. Esc 第一下只清关键词，清空后再按才关闭。
 *
 * 环境：happy-dom 不做布局，组件的「居中滚动」effect 读到全 0 会自己跳过，
 * 所以本文件只断言渲染与选择结果（滚动语义另见 model-switcher-scroll.test.tsx）。
 */
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { act } from 'react'
import { runInAction } from 'mobx'
import { createRoot } from 'react-dom/client'
import ModelSwitcher from '@/ui/pages/chat/components/modals/model-switcher'
import { settingsState } from '@/ui/store/settingStore'
import { chatState } from '@/ui/store/chatState'
import type { ProviderConfig } from '@/types'

;(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true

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

describe('模型下拉 —— 检索与键盘选择', () => {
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

  const clickTrigger = () =>
    act(() =>
      container.querySelector<HTMLButtonElement>('.model-switcher-trigger')!.click(),
    )

  function open(selected = { providerConfigId: 'p1', modelId: 'gpt-4o' }) {
    mount(selected)
    clickTrigger()
  }

  const panel = () => container.querySelector('.model-dropdown')
  const searchInput = () =>
    container.querySelector<HTMLInputElement>('.dropdown-search input')!
  const rowNames = () =>
    Array.from(container.querySelectorAll('.dropdown-model-item .model-name')).map(
      (el) => el.textContent,
    )
  const headers = () =>
    Array.from(container.querySelectorAll('.provider-group-name')).map(
      (el) => el.textContent,
    )
  const cursorName = () =>
    container.querySelector('.dropdown-model-item.is-cursor .model-name')?.textContent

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
      searchInput().dispatchEvent(
        new KeyboardEvent('keydown', { key, bubbles: true }),
      )
    })
  }

  it('打开即聚焦检索框，列表按供应商分组', () => {
    open()
    expect(document.activeElement).toBe(searchInput())
    expect(headers()).toEqual(['OpenAI 官方', 'Anthropic', '本地 Ollama'])
    expect(rowNames()).toEqual(ALL_MODELS)
    // 没有模型的供应商仍给出提示，而不是整组消失
    expect(container.querySelector('.dropdown-no-models')?.textContent).toContain(
      '暂无模型',
    )
  })

  it('按模型名过滤：只剩匹配行，供应商标题跟着收敛', () => {
    open()
    type('claude')
    expect(rowNames()).toEqual(['claude-3-7-sonnet', 'claude-3-5-haiku'])
    expect(headers()).toEqual(['Anthropic'])
  })

  it('按供应商名过滤：该家模型全部出现', () => {
    open()
    type('openai')
    expect(rowNames()).toEqual(['gpt-4o', 'gpt-4o-mini', 'o3-mini'])
    expect(headers()).toEqual(['OpenAI 官方'])
  })

  it('没有匹配时给出提示', () => {
    open()
    type('zzz')
    expect(rowNames()).toEqual([])
    expect(container.querySelector('.dropdown-no-match')?.textContent).toBe(
      '没有匹配「zzz」的模型',
    )
  })

  it('光标默认落在当前模型上，↑↓ 移动、Enter 选中并关闭', () => {
    open({ providerConfigId: 'p1', modelId: 'gpt-4o-mini' })
    // 打开时光标 = 当前模型
    expect(cursorName()).toBe('gpt-4o-mini')

    type('claude')
    // 关键词一变，光标回到第一条匹配项
    expect(cursorName()).toBe('claude-3-7-sonnet')

    press('ArrowDown')
    expect(cursorName()).toBe('claude-3-5-haiku')

    press('Enter')
    expect(chatState.value.selectModel).toEqual({
      providerConfigId: 'p2',
      modelId: 'claude-3-5-haiku',
    })
    expect(panel()).toBeNull()
    expect(
      container.querySelector('.trigger-model')?.textContent,
    ).toBe('claude-3-5-haiku')
  })

  it('没动过方向键时 Enter 选第一条匹配项', () => {
    open()
    type('o3')
    press('Enter')
    expect(chatState.value.selectModel).toEqual({
      providerConfigId: 'p1',
      modelId: 'o3-mini',
    })
  })

  it('方向键到头不越界', () => {
    open()
    type('claude')
    press('ArrowUp') // 已在第一条
    expect(cursorName()).toBe('claude-3-7-sonnet')
    press('ArrowDown')
    press('ArrowDown')
    expect(cursorName()).toBe('claude-3-5-haiku')
  })

  it('Esc 第一下只清关键词，清空后再按才关闭', () => {
    open()
    type('claude')
    press('Escape')
    expect(panel()).toBeTruthy()
    expect(searchInput().value).toBe('')
    expect(rowNames()).toEqual(ALL_MODELS)

    press('Escape')
    expect(panel()).toBeNull()
  })

  it('清空按钮恢复全量列表', () => {
    open()
    type('claude')
    act(() =>
      container
        .querySelector<HTMLButtonElement>('.dropdown-search-clear')!
        .click(),
    )
    expect(searchInput().value).toBe('')
    expect(rowNames()).toEqual(ALL_MODELS)
  })
})
