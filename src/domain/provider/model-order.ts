/**
 * 模型列表的手工排序与去重（纯函数，零 I/O、零 React）。
 *
 * 为什么单独一层：列表同时支持「搜索过滤」与「拖动排序」，两者叠在一起时
 * 「拖动的结果要怎么写回全表」是最容易写错的一步（下标算错就会静默丢模型 / 重复模型），
 * 而它在 jsdom 里没法通过真实拖动验证。所以把这步抽成纯函数，由单测钉住。
 *
 * 口径：**只重排参与拖动的那几条，在它们原本占用的下标上互换**。
 * 过滤出 4 个模型再拖动时，其余模型一个都不动 —— 没被拖动的东西不该因为别人的操作换位置。
 */
import { arrayMove } from '@dnd-kit/sortable'

/**
 * 模型列表去重（保序）。
 *
 * 为什么必须有这一道：模型 id 同时是 React key（`provider-edit-modal` 的 `<ModelTag>`）、
 * dnd-kit 的 sortable id 与 `tagNodes` / 选中态的键 —— 重复 id 进列表就会撞
 * 「Encountered two children with the same key」，拖动排序也按错位数据改表（见下 `applyVisibleOrder`）。
 * 上游网关的 `/models` 会返回重复 id（真机：`cn:hy4flash` 出现两次），已存配置同样可能是脏的。
 */
export function dedupeModels(models: string[]): string[] {
  const seen = new Set<string>()
  const out: string[] = []
  for (const model of models) {
    if (seen.has(model)) continue
    seen.add(model)
    out.push(model)
  }
  return out
}

/**
 * 把「可见子集的新顺序」写回全表。
 *
 * `visible` 是当前过滤结果（拖动前），`nextVisible` 是拖动后的同一批元素（顺序不同、集合相同）。
 * 实现上先取出 `visible` 在全表里占的下标，再把这些下标按 `nextVisible` 的顺序逐个填回去。
 *
 * 若两者集合不一致（例如拖动过程中列表被「自动获取」整批替换），返回**原表**：
 * 宁可这一下不排序，也不能凭错位的数据把用户的模型列表改坏。
 */
export function applyVisibleOrder(
  models: string[],
  visible: string[],
  nextVisible: string[],
): string[] {
  if (visible.length !== nextVisible.length) return models
  if (visible.length === 0) return models

  const picked = new Set(visible)
  if (picked.size !== visible.length) return models // 重名模型（入口已去重，理论上不会发生）：放弃
  if (nextVisible.some((m) => !picked.has(m))) return models

  const slots: number[] = []
  models.forEach((m, index) => {
    if (picked.has(m)) slots.push(index)
  })
  if (slots.length !== nextVisible.length) return models

  const out = [...models]
  slots.forEach((slot, i) => {
    out[slot] = nextVisible[i]
  })
  return out
}

/**
 * 拖动结束时的一次换算：`activeId` 被拖到 `overId` 的位置。
 *
 * 返回 `null` 表示「什么都没变」——调用方据此跳过 setState（否则一次点击也会触发重渲染）。
 */
export function moveVisibleItem(
  models: string[],
  visible: string[],
  activeId: string,
  overId: string,
): string[] | null {
  if (activeId === overId) return null
  const from = visible.indexOf(activeId)
  const to = visible.indexOf(overId)
  if (from === -1 || to === -1) return null
  return applyVisibleOrder(models, visible, arrayMove(visible, from, to))
}
