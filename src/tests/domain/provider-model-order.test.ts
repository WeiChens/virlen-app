// @vitest-environment node
/**
 * 模型排序的两条换算 + 去重（纯函数）。
 *
 * 这是「过滤 + 拖动」叠在一起时最容易写错的一步：下标算错会静默丢模型 / 重复模型，
 * 而 jsdom 里拖不出真实手势，所以把它抽成纯函数、在这里钉死。
 *
 * 四条口径：
 *  ⓪ 模型 id 唯一（入口过 `dedupeModels`）：重复 id 会撞 React key / dnd-kit id；
 *  ① 可见子集重排**只改它们原本占的下标**，其余模型一个不动；
 *  ② 集合不一致（拖动途中列表被「自动获取」整批替换）→ 原样返回，不按错位数据改表；
 *  ③ 「拖到自己身上」不产生新数组（调用方据此跳过 setState）。
 */
import { describe, expect, it } from 'vitest'
import {
  applyVisibleOrder,
  dedupeModels,
  moveVisibleItem,
} from '@/domain/provider/model-order'

const ALL = ['a', 'b', 'c', 'd', 'e', 'f']

describe('applyVisibleOrder：只重排可见项占用的位置', () => {
  it('未过滤（visible === models）时就是整体重排', () => {
    expect(applyVisibleOrder(ALL, ALL, ['c', 'a', 'b', 'd', 'e', 'f'])).toEqual([
      'c',
      'a',
      'b',
      'd',
      'e',
      'f',
    ])
  })

  it('过滤后重排：非可见项原地不动', () => {
    // 可见 = 奇数位上的 b / d（过滤掉 a / c / e / f 的心智模型）
    const visible = ['b', 'd']
    expect(applyVisibleOrder(ALL, visible, ['d', 'b'])).toEqual([
      'a',
      'd',
      'c',
      'b',
      'e',
      'f',
    ])
  })

  it('可见项集合与拖动结果不一致 → 原表返回（不能按错位数据改表）', () => {
    const visible = ['b', 'd']
    // 混进了不在可见集合里的模型
    expect(applyVisibleOrder(ALL, visible, ['d', 'x'])).toEqual(ALL)
    // 数量对但集合不同
    expect(applyVisibleOrder(ALL, visible, ['x', 'y'])).toEqual(ALL)
    // 数量不一致
    expect(applyVisibleOrder(ALL, visible, ['d'])).toEqual(ALL)
  })

  it('空可见集 / 重名项都安全返回原表', () => {
    expect(applyVisibleOrder(ALL, [], [])).toEqual(ALL)
    expect(applyVisibleOrder(['a', 'a'], ['a', 'a'], ['a', 'a'])).toEqual(['a', 'a'])
  })
})

describe('dedupeModels：模型 id 必须唯一（保序）', () => {
  it('重复 id 只留首次出现的那一条（网关 /models 真回过 `cn:hy4flash` 两次）', () => {
    expect(dedupeModels(['cn:hy4flash', 'x', 'cn:hy4flash', 'y', 'x'])).toEqual([
      'cn:hy4flash',
      'x',
      'y',
    ])
  })

  it('无重复时内容不变，且不修改入参', () => {
    const input = ['a', 'b']
    expect(dedupeModels(input)).toEqual(['a', 'b'])
    expect(input).toEqual(['a', 'b'])
  })

  it('空表原样返回', () => {
    expect(dedupeModels([])).toEqual([])
  })
})

describe('moveVisibleItem：一次拖动 → 写回全表', () => {
  it('把 a 拖到 c 的位置', () => {
    expect(moveVisibleItem(ALL, ALL, 'a', 'c')).toEqual(['b', 'c', 'a', 'd', 'e', 'f'])
  })

  it('往后拖与往前拖对称', () => {
    expect(moveVisibleItem(ALL, ALL, 'd', 'b')).toEqual(['a', 'd', 'b', 'c', 'e', 'f'])
  })

  it('拖到自己身上 → null（调用方跳过 setState，避免无意义重渲染）', () => {
    expect(moveVisibleItem(ALL, ALL, 'b', 'b')).toBeNull()
  })

  it('id 不在可见集合里 → null', () => {
    expect(moveVisibleItem(ALL, ['a', 'b'], 'z', 'a')).toBeNull()
    expect(moveVisibleItem(ALL, ['a', 'b'], 'a', 'z')).toBeNull()
  })

  it('过滤状态下拖动：只在这几个模型原有的槽位之间互换', () => {
    // 只有 b / d / f 可见，把 f 拖到 b 的位置
    const visible = ['b', 'd', 'f']
    expect(moveVisibleItem(ALL, visible, 'f', 'b')).toEqual([
      'a',
      'f',
      'c',
      'b',
      'e',
      'd',
    ])
  })
})
