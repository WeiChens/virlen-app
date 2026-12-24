/**
 * provider-edit-modal · 模型列表在「模型很多」时是否还能用。
 *
 * 线上痛点：一次「自动获取模型列表」就灌进几十上百个模型，而原来的容器只有 ~3 行高、
 * 没有检索、删除只能一个个点 ×。本用例守五条：
 *  ① 输入框一个顶两个：输入即筛选，文字与现有模型**不完全相等**时「添加」高亮（回车同效）；
 *  ② 筛选只改视图，不改 `models`（清空输入框要能全回来）；
 *  ③ 点 chip 选中 → 批量删除；「全选」只作用于**当前筛选结果**（与工具白名单同一口径）；
 *  ④ 选中态的操作与「全选」都在表头行：弹窗高度不会因为「选了东西」而跳一下；
 *  ⑤ 「自动获取」进行中要有转圈（拉取可能好几秒，按钮必须看得出还在跑）。
 */
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot } from 'react-dom/client'

vi.mock('@/ui/components/shared/Toast', () => ({ showToast: vi.fn() }))
vi.mock('@/services/provider-service', () => ({
  providerService: { getDefaultProviderList: (): unknown[] => [] },
}))
// `vi.mock` 的工厂会被提升到文件顶部：拿它引用的变量必须用 vi.hoisted 一并提升
const { fetchProviderModels } = vi.hoisted(() => ({ fetchProviderModels: vi.fn() }))
vi.mock('@/services/provider-health-service', () => ({ fetchProviderModels }))

import ProviderEditModal from '@/ui/pages/Settings/provider-edit-modal'
import { showToast } from '@/ui/components/shared/Toast'

;(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true

/** 12 个模型（够撑出滚动区） */
const MANY = [
  'gpt-4o',
  'gpt-4o-mini',
  'gpt-4.1',
  'gpt-4.1-mini',
  'claude-3-5-sonnet',
  'claude-3-7-sonnet',
  'gemini-2.0-flash',
  'gemini-2.5-pro',
  'deepseek-chat',
  'deepseek-reasoner',
  'qwen-max',
  'glm-4',
]

let host: HTMLDivElement
let root: ReturnType<typeof createRoot>

function render(models: string[]) {
  host = document.createElement('div')
  document.body.appendChild(host)
  root = createRoot(host)
  act(() =>
    root.render(
      <ProviderEditModal
        visible
        onClose={() => {}}
        onSave={() => {}}
        initialConfig={{
          name: 'p',
          templateName: 'custom',
          type: 'openai',
          apiKey: 'k',
          baseUrl: 'https://api.example.com/v1',
          models,
        }}
      />,
    ),
  )
}

const chips = () =>
  Array.from(document.querySelectorAll<HTMLElement>('.model-tag')).map(
    (node) => node.querySelector('.model-tag-name')?.textContent ?? '',
  )

const picks = () =>
  Array.from(document.querySelectorAll<HTMLButtonElement>('.model-tag-pick'))

const selected = () =>
  Array.from(document.querySelectorAll('.model-tag.is-selected')).map(
    (node) => node.querySelector('.model-tag-name')?.textContent ?? '',
  )

const input = () => document.querySelector<HTMLInputElement>('#pe-model-input')!
const addBtn = () => document.querySelector<HTMLButtonElement>('.model-add-btn')!

function button(label: string) {
  return Array.from(document.querySelectorAll<HTMLButtonElement>('button')).find(
    (node) => node.textContent?.trim() === label,
  )
}

function typeInto(el: HTMLInputElement, value: string) {
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!
  setter.call(el, value)
  act(() => {
    el.dispatchEvent(new Event('input', { bubbles: true }))
  })
}

function pressEnter(el: HTMLInputElement) {
  act(() => {
    el.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))
  })
}

beforeEach(() => {
  document.body.innerHTML = ''
  fetchProviderModels.mockReset()
  vi.mocked(showToast).mockClear()
})

afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

it('一个输入框同时是搜索框：输入就筛选列表', () => {
  render(MANY)
  typeInto(input(), 'gpt-4')
  expect(chips()).toHaveLength(4)
  // 总量计数不变：用户能分清「总量」与「匹配量」
  expect(document.querySelector('.model-count')!.textContent).toContain('12')
  typeInto(input(), '')
  expect(chips()).toHaveLength(MANY.length)
})

it('没有全等匹配时「添加」高亮；与现有模型完全相同时不高亮', () => {
  render(MANY)
  // 只是筛选、且不是现成模型 → 可添加
  typeInto(input(), 'gpt-4')
  expect(addBtn().classList.contains('is-ready')).toBe(true)
  expect(addBtn().disabled).toBe(false)

  // 与现有模型完全相等 → 没什么可加的
  typeInto(input(), 'gpt-4o')
  expect(addBtn().classList.contains('is-ready')).toBe(false)
  expect(addBtn().disabled).toBe(true)
})

it('回车等价于点「添加」：不相等才真的加进去，随后输入框清空', () => {
  render(MANY)
  // 已有：回车不应产生重复（此时视图已被筛到匹配项上，所以看总数而不是可见条数）
  typeInto(input(), 'gpt-4o')
  pressEnter(input())
  expect(document.querySelector('.model-count')!.textContent).toContain('12')

  typeInto(input(), 'my-new-model')
  pressEnter(input())
  expect(document.querySelector('.model-count')!.textContent).toContain('13')
  // 输入框同时是筛选词：添加后必须清空，否则刚加的这条会被筛掉
  expect(input().value).toBe('')
  expect(chips()).toContain('my-new-model')
})

it('没有匹配项时说的是「没有匹配」，而不是「暂未添加模型」', () => {
  render(MANY)
  typeInto(input(), 'zzz')
  expect(chips()).toHaveLength(0)
  const empty = document.querySelector('.model-empty')?.textContent ?? ''
  expect(empty).toContain('zzz')
  expect(empty).not.toContain('暂未添加模型')
  // 列表盒子高度固定：空态只靠这个修饰类把提示居中，不能靠缩盒子
  expect(document.querySelector('.model-list-tags')!.className).toContain('is-empty')
})

it('一个模型都没有时，中间放「自动获取模型列表」按钮（不是一句描述）', () => {
  render([])
  const empty = document.querySelector('.model-empty')!
  const btn = empty.querySelector<HTMLButtonElement>('.fetch-models-btn')
  expect(btn).not.toBeNull()
  expect(btn!.textContent).toContain('自动获取模型列表')
  // 空态文案不再占位描述
  expect(empty.textContent).not.toContain('暂未添加模型')
})

it('空态里那颗获取按钮真的能拉取，且跟输入行那颗共用忙碌态', async () => {
  render([])
  let resolve: (v: string[]) => void = () => {}
  fetchProviderModels.mockReturnValue(new Promise((r) => (resolve = r)))

  const emptyBtn = () => document.querySelector<HTMLButtonElement>('.model-empty .fetch-models-btn')!
  await act(async () => {
    emptyBtn().click()
  })
  expect(emptyBtn().classList.contains('is-busy')).toBe(true)
  expect(emptyBtn().textContent).toContain('获取中')

  await act(async () => {
    resolve(['x-model'])
    await Promise.resolve()
  })
  expect(chips()).toEqual(['x-model'])
})

it('列表盒子尺寸不随内容变化：有模型时没有 is-empty，空时也没有多余结构', () => {
  render(MANY)
  expect(document.querySelector('.model-list-tags')!.className).not.toContain('is-empty')
  // 列表只包一层滚动容器，不存在「随数量增减而变化」的附加行（如旧的批量操作条）
  const section = document.querySelector('.model-list-section')!
  expect(section.children).toHaveLength(1)
})

const count = () => document.querySelector('.model-count')?.textContent ?? ''
const selectionCount = () =>
  document.querySelector('.model-selection-count')?.textContent ?? ''

it('点 chip 选中 → 批量删除；删完选中态自己消失', () => {
  render(MANY)
  act(() => picks()[0].click())
  expect(selected()).toEqual(['gpt-4o'])
  expect(selectionCount()).toContain('已选 1 个')

  act(() => button('删除所选')!.click())
  expect(chips()).toHaveLength(MANY.length - 1)
  expect(chips()).not.toContain('gpt-4o')
  expect(selectionCount()).toBe('')
})

it('「已选」跟在「共」后面（同一侧两个计数），右侧只留动作', () => {
  render(MANY)
  const label = document.querySelector('.row label')!
  expect(label.textContent).toContain('共 12 个')
  expect(label.querySelector('.model-selection-count')).toBeNull()

  act(() => picks()[0].click())
  // 两个计数同在一个 label 里，且「共」在前「已选」在后
  expect(count()).toContain('共 12 个')
  expect(selectionCount()).toContain('已选 1 个')
  expect(label.textContent!.indexOf('共')).toBeLessThan(
    label.textContent!.indexOf('已选'),
  )
  // 动作区不再挂计数
  expect(document.querySelector('.model-row-actions')!.textContent).not.toContain('已选')
})

it('「全选」只作用于当前筛选结果：删掉这批，剩下的不匹配模型不动', () => {
  render(MANY)
  typeInto(input(), 'gpt-4')
  act(() => button('全选')!.click())
  expect(selected()).toHaveLength(4)
  expect(selectionCount()).toContain('已选 4 个')

  act(() => button('删除所选')!.click())
  // 筛选词还在：视图停在匹配项上，而匹配项已全部删掉
  expect(chips()).toHaveLength(0)
  typeInto(input(), '')
  const left = chips()
  expect(left).toHaveLength(MANY.length - 4)
  expect(left.some((m) => m.startsWith('gpt-4'))).toBe(false)
  // 不匹配的那批一个都没动
  expect(left).toContain('claude-3-5-sonnet')
})

it('单个 × 仍然立即移除，并把已选里的同一条一起清掉', () => {
  render(MANY)
  act(() => picks()[0].click())
  expect(selected()).toEqual(['gpt-4o'])
  const removeBtn = document.querySelectorAll<HTMLButtonElement>('.model-tag-remove')[0]
  act(() => removeBtn.click())
  expect(chips()).not.toContain('gpt-4o')
  expect(selectionCount()).toBe('')
})

it('选中态与全选都在表头行，列表里不再多出工具栏（弹窗高度不跳）', () => {
  render(MANY)
  const actions = document.querySelector('.model-row-actions')!
  expect(actions.closest('.row')).not.toBeNull()
  // 未选中时只有「全选」
  expect(actions.textContent).toBe('全选')

  act(() => picks()[0].click())
  // 出现选中态后：右侧仍是同一行（删除所选 + 全选），计数在左侧 label 里
  const actionsAfter = document.querySelector('.model-row-actions')!
  expect(actionsAfter.textContent).toContain('删除所选')
  expect(actionsAfter.textContent).toContain('全选')
  expect(actionsAfter.textContent).not.toContain('已选')
  expect(document.querySelector('.model-list-section .model-row-actions')).toBeNull()
  // 「清空」已移除（清空全表 = 全选 + 删除所选）
  expect(button('清空')).toBeUndefined()
})

it('「自动获取」进行中显示转圈，结束后恢复', async () => {
  render(['a-model'])
  let resolve: (v: string[]) => void = () => {}
  fetchProviderModels.mockReturnValue(new Promise((r) => (resolve = r)))

  await act(async () => {
    button('自动获取模型列表')!.click()
  })

  const busy = document.querySelector<HTMLButtonElement>('.fetch-models-btn')!
  expect(busy.classList.contains('is-busy')).toBe(true)
  expect(busy.getAttribute('aria-busy')).toBe('true')
  expect(busy.textContent).toContain('获取中')

  await act(async () => {
    resolve(['x-model'])
    await Promise.resolve()
  })
  const done = document.querySelector<HTMLButtonElement>('.fetch-models-btn')!
  expect(done.classList.contains('is-busy')).toBe(false)
  expect(done.textContent).toContain('自动获取模型列表')
  expect(chips()).toEqual(['x-model'])
  // 结果是异步回来的，必须有一句明确回报（而不是只靠列表默默换了内容）
  expect(showToast).toHaveBeenCalledWith(expect.stringContaining('1'), expect.any(Number))
})

it('拿到了 0 个模型时不算成功：提示去查 Key 与地址', async () => {
  render(['a-model'])
  fetchProviderModels.mockResolvedValue([])
  await act(async () => {
    button('自动获取模型列表')!.click()
    await Promise.resolve()
  })
  expect(showToast).toHaveBeenCalledWith(
    expect.stringContaining('API Key'),
    expect.any(Number),
  )
})

it('添加是文字按钮（不是「+」，那看起来像展开 / 新建盒子）', () => {
  render(['a-model'])
  expect(addBtn().textContent?.trim()).toBe('添加')
})

/* ==================== 拖动排序（dnd-kit） ====================
 * 真实拖动需要布局测量（jsdom 里所有 rect 都是 0），所以这里只钉「接线」：
 * 拖动柄存在且只剩键盘可达的控件；换算本身的正确性由 domain/provider-model-order 用纯函数守。
 * 序列见 domain/provider-model-order.test.ts。
 *
 * ⚠️ 不能用 SortableJS / HTML5 draggable：`dragDropEnabled: true` 时页面收不到 drag / drop（§11.8），
 *    所以这里也断言 chip 上没有 `draggable` 属性 —— 那是装错的信号。
 */

it('每个模型都有可聚焦的拖动柄，chip 本体不带 HTML5 拖拽', () => {
  render(['a-model', 'b-model'])
  const grips = Array.from(document.querySelectorAll<HTMLElement>('.model-tag-grip'))
  expect(grips).toHaveLength(2)
  for (const grip of grips) {
    // dnd-kit 的 attributes：role=button + tabIndex=0（键盘排序靠它，空格拿起 → 方向键）
    expect(grip.getAttribute('role')).toBe('button')
    expect(grip.getAttribute('tabindex')).toBe('0')
    expect(grip.getAttribute('aria-label')).toContain('拖动排序')
  }
  // 只有柄能起手：整块 chip 可拖会让「点一下选中」变成赌博
  expect(document.querySelector('.model-tag')!.getAttribute('draggable')).toBeNull()
  expect(document.querySelector('.model-tag-pick')!.getAttribute('role')).toBeNull()
})

it('只有一条模型时拖动什么也不做（但也别把柄去掉，否则布局会跳）', () => {
  render(['only-one'])
  expect(document.querySelectorAll('.model-tag-grip')).toHaveLength(1)
})

/* ==================== 重复模型 id（上游 /models 会回两次） ====================
 * React 报 `Encountered two children with the same key, cn:hy4flash`：key 就是模型 id，
 * 而重复 id 同时会弄崩 dnd-kit id 与选中态。入口（已存配置 / 自动获取）都得归一成唯一集合。
 */

it('已存配置里的重复模型 id：只渲染一条，不再撞 React key', () => {
  const err = vi.spyOn(console, 'error').mockImplementation(() => {})
  try {
    render(['cn:hy4flash', 'cn:hy4flash', 'x-model'])
    expect(chips()).toEqual(['cn:hy4flash', 'x-model'])
    expect(count()).toContain('共 2 个')
    expect(err.mock.calls.flat().join(' ')).not.toContain('same key')
  } finally {
    err.mockRestore()
  }
})

it('自动获取回来的重复 id：列表与提示都按去重后的数', async () => {
  render(['old-model'])
  fetchProviderModels.mockResolvedValue(['cn:hy4flash', 'cn:hy4flash'])
  await act(async () => {
    button('自动获取模型列表')!.click()
    await Promise.resolve()
  })
  expect(chips()).toEqual(['cn:hy4flash'])
  expect(count()).toContain('共 1 个')
  expect(showToast).toHaveBeenCalledWith(expect.stringContaining('1 个'), expect.any(Number))
})
