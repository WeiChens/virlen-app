// 模型清单的过滤口径（桌面端 `modals/model-options.ts` 的镜像，见该文件头注释）。
// 这里只钉「两边会漂」的几条：供应商名命中整组保留、只留模型名命中的、空组只在过滤时去掉、
// 顺序不重排、`start` 与 flat 对齐。

import { expect, test } from 'nsh/test'
import { filterModelOptions } from './model-options'

const providers = [
  { id: 'p1', name: 'DeepSeek', models: ['deepseek-chat', 'deepseek-reasoner'] },
  { id: 'p2', name: 'Moonshot', models: ['kimi-k2'] },
  { id: 'p3', name: 'Empty', models: [] as string[] },
]

test('没有关键词：全部保留（含没有模型的那家，它要显示「暂无模型」）', () => {
  const { groups, flat } = filterModelOptions(providers, '   ')
  expect(groups.map((group) => group.providerId)).toEqual(['p1', 'p2', 'p3'])
  expect(flat.length).toBe(3)
  expect(groups[2].models.length).toBe(0)
})

test('供应商名命中：这一家的模型全保留（等于「只看这家」）', () => {
  const { groups, flat } = filterModelOptions(providers, 'deep')
  expect(groups.length).toBe(1)
  expect(groups[0].models).toEqual(['deepseek-chat', 'deepseek-reasoner'])
  // 大小写不敏感
  expect(filterModelOptions(providers, 'DEEPSEEK').groups.length).toBe(1)
  expect(flat.length).toBe(2)
})

test('只命中模型名：只留命中的那些；空组在过滤态被丢掉', () => {
  const { groups, flat } = filterModelOptions(providers, 'kimi')
  expect(groups.map((group) => group.providerId)).toEqual(['p2'])
  expect(flat).toEqual([{ providerId: 'p2', model: 'kimi-k2' }])
})

test('一条都不命中：空结果（界面据此说「没有匹配」而不是「没有模型」）', () => {
  const { groups, flat } = filterModelOptions(providers, 'zzz')
  expect(groups.length).toBe(0)
  expect(flat.length).toBe(0)
})

test('start 与 flat 的下标对得上（光标靠它定位）', () => {
  const { groups, flat } = filterModelOptions(providers, '')
  expect(groups.map((group) => group.start)).toEqual([0, 2, 3])
  expect(flat[groups[1].start]).toEqual({ providerId: 'p2', model: 'kimi-k2' })
})

test('顺序一律原样：设置里拖过的模型顺序不能被这里重排', () => {
  const reversed = [{ id: 'p', name: 'P', models: ['z', 'm', 'a'] }]
  expect(filterModelOptions(reversed, '').flat.map((option) => option.model)).toEqual(['z', 'm', 'a'])
})
