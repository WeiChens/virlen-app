/**
 * filterModelOptions —— 模型下拉的过滤 + 拍平。
 *
 * 面板渲染按供应商分组，键盘 ↑↓ 走的是一维序列，两者必须来自同一次过滤
 * （`start` 是唯一的桥），所以这里的口径钉死：
 *  - 关键词同时命中**供应商名**与**模型名**；
 *  - 供应商名命中 → 该家模型全保留（等于「只看这家」）；
 *  - 过滤态下丢掉空分组，空关键词时保留（那种分组要显示「暂无模型」）；
 *  - 顺序永远保持入参顺序（设置页里用户刚拖过序）。
 */
import { describe, expect, it } from 'vitest'
import { filterModelOptions } from '@/ui/pages/chat/components/modals/model-options'

const p = (id: string, name: string, models: string[]) => ({ id, name, models })

describe('filterModelOptions', () => {
  it('空关键词：分组与模型原样保留，没有模型的供应商也在', () => {
    const r = filterModelOptions(
      [p('p1', 'OpenAI', ['gpt-4o', 'o3-mini']), p('p2', 'Ollama', [])],
      '   ',
    )
    expect(r.groups.map((g) => g.providerId)).toEqual(['p1', 'p2'])
    expect(r.groups[1].models).toEqual([])
    expect(r.flat).toEqual([
      { providerId: 'p1', model: 'gpt-4o' },
      { providerId: 'p1', model: 'o3-mini' },
    ])
  })

  it('按模型名过滤：大小写不敏感，关键词前后空白忽略', () => {
    const r = filterModelOptions(
      [p('p1', 'OpenAI', ['gpt-4o', 'o3-mini']), p('p2', 'Anthropic', ['CLAUDE-3-7'])],
      '  claude ',
    )
    expect(r.flat).toEqual([{ providerId: 'p2', model: 'CLAUDE-3-7' }])
  })

  it('供应商名命中时，该家模型全部保留', () => {
    const r = filterModelOptions(
      [p('p1', 'Anthropic', ['a1', 'a2', 'a3']), p('p2', 'OpenAI', ['gpt-4o'])],
      'anthro',
    )
    expect(r.groups).toHaveLength(1)
    expect(r.groups[0].models).toEqual(['a1', 'a2', 'a3'])
    expect(r.flat.map((o) => o.model)).toEqual(['a1', 'a2', 'a3'])
  })

  it('过滤态下丢掉空分组（供应商名命中但它没有模型，也不留一行「暂无模型」）', () => {
    const r = filterModelOptions(
      [p('p1', 'OpenAI', []), p('p2', 'Anthropic', ['claude-3'])],
      'openai',
    )
    expect(r.groups).toEqual([])
    expect(r.flat).toEqual([])
  })

  it('start 与本组首个模型在 flat 里的下标一致', () => {
    const r = filterModelOptions(
      [p('p1', 'A', ['1', '2']), p('p2', 'B', ['3']), p('p3', 'C', ['4', '5'])],
      '',
    )
    expect(r.groups.map((g) => g.start)).toEqual([0, 2, 3])
    r.groups.forEach((g) => {
      expect(r.flat[g.start].model).toBe(g.models[0])
      expect(g.providerId).toBe(r.flat[g.start].providerId)
    })
  })

  it('不重排：输出顺序始终跟着入参顺序', () => {
    const r = filterModelOptions(
      [p('p2', 'Zeta', ['z1']), p('p1', 'Alpha', ['a1'])],
      '',
    )
    expect(r.flat.map((o) => o.providerId)).toEqual(['p2', 'p1'])
  })
})
