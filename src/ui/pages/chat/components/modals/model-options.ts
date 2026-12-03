/**
 * model-options — 把「供应商 → 模型」两层列表按关键词过滤，并同时拍平成一维序列。
 *
 * 为什么要拍平：键盘 ↑↓ 在一维上走，渲染却仍按供应商分组 —— 两者必须由同一份结果生成，
 * 否则高亮下标和画出来的行会错位（`start` 就是这两者的桥）。
 *
 * 过滤规则：
 * - 关键词同时匹配**供应商名**与**模型名**（用户常常记得模型名，记不住它挂在哪家）；
 * - 供应商名命中 → 它下面的模型全保留，等于「只看这家」；
 * - 否则只留模型名命中的；过滤态下整组为空的分组直接去掉（留着只是几行「暂无模型」的噪音）。
 *
 * 顺序一律保持 providers / models 原样：设置页里用户刚拖过模型顺序，这里不能重排。
 */
import type { ModelInfo } from '@/types'

export interface ModelOption {
  providerId: string
  model: ModelInfo
}

export interface ModelOptionGroup {
  providerId: string
  providerName: string
  models: ModelInfo[]
  /** 本组第一个模型在 `flat` 里的下标（键盘光标与 DOM 的 data-model-index 都按它排） */
  start: number
}

export interface FilteredModelOptions {
  groups: ModelOptionGroup[]
  flat: ModelOption[]
}

export function filterModelOptions(
  providers: { id: string; name: string; models: ModelInfo[] }[],
  keyword: string,
): FilteredModelOptions {
  const kw = keyword.trim().toLowerCase()
  const groups: ModelOptionGroup[] = []
  const flat: ModelOption[] = []

  for (const provider of providers) {
    const nameHit = kw !== '' && provider.name.toLowerCase().includes(kw)
    const models =
      kw === '' || nameHit
        ? provider.models
        : provider.models.filter((m) => m.toLowerCase().includes(kw))
    if (kw !== '' && models.length === 0) continue

    groups.push({
      providerId: provider.id,
      providerName: provider.name,
      models,
      start: flat.length,
    })
    for (const model of models) flat.push({ providerId: provider.id, model })
  }

  return { groups, flat }
}
