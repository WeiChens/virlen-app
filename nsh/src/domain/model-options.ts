// 模型清单的过滤与拍平 —— 桌面端 `modals/model-options.ts` 的本端镜像。
//
// 为什么要拍平：键盘 ↑↓ 在**一维序列**上走，渲染仍按供应商分组 —— 两者必须由同一份结果
// 生成，否则光标下标与画出来的行会错位（`start` 就是这两者的桥）。
//
// 过滤口径（与桌面端逐条一致，改一边必须改另一边）：
// - 关键词同时匹配**供应商名**与**模型名**（用户常常记得模型名，记不住挂在哪家）；
// - 供应商名命中 → 它下面的模型全保留，等于「只看这家」；
// - 否则只留模型名命中的；过滤态下整组为空的分组直接去掉（留着只是几行噪音）；
// - **没有关键词时保留空组**：那种空是「这家还没拉模型」，要显示一句「暂无模型」；
// - 顺序一律保持 providers / models 原样（设置里刚拖过的顺序不能被这里重排）。

/** 一家能出现在清单里的 Provider（`enabled` 由调用方先过滤掉）。 */
export interface ModelProvider {
  id: string
  name: string
  models: readonly string[]
}

/** 一维序列里的一项：键盘光标就是它的下标。 */
export interface ModelOption {
  providerId: string
  model: string
}

export interface ModelOptionGroup {
  providerId: string
  providerName: string
  models: string[]
  /** 本组第一个模型在 `flat` 里的下标 */
  start: number
}

export interface FilteredModelOptions {
  groups: ModelOptionGroup[]
  flat: ModelOption[]
}

export function filterModelOptions(
  providers: readonly ModelProvider[],
  keyword: string,
): FilteredModelOptions {
  const kw = keyword.trim().toLowerCase()
  const groups: ModelOptionGroup[] = []
  const flat: ModelOption[] = []

  for (const provider of providers) {
    const nameHit = kw !== '' && provider.name.toLowerCase().includes(kw)
    const models =
      kw === '' || nameHit
        ? provider.models.slice()
        : provider.models.filter((model) => model.toLowerCase().includes(kw))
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
