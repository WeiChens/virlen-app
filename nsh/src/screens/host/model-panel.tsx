// 模型面板（本机模式的第二屏）：按家分组的模型清单，点一下即切换默认模型。
//
// 清单来自引擎（`models()`），**不含密钥**（只报有没有）。当前值取引擎解析出来的实效值，
// 不是设置里的 `defaultSelectModel`：选中的 Provider 被停用时两者会不同。
//
// 为什么铺在主区而不是浮层：nsh 一期没有通用的弹出层控件（`Overlay` 要自己管锚点与
// 关闭时机），而这块的交互就是「看一眼清单，点一个」—— 占满主区最省事，也不遮挡侧栏。

import { Scroll, Text, View } from 'nsh'
import { copy } from '../../domain/copy'
import type { HostStore } from '../../state/host'
import { Badge, Button, Card, EmptyState } from '../../ui'

export interface HostModelPanelProps {
  store: HostStore
  /** 跨到 Provider 设置（没有配置 / 想改 key 时，这里是最近的入口）。 */
  onOpenProviders: () => void
}

export function HostModelPanel(props: HostModelPanelProps) {
  const store = props.store
  const isCurrent = (providerId: string, modelId: string): boolean => {
    const current = store.selected()
    return current !== null && current.providerId === providerId && current.modelId === modelId
  }

  return (
    <Scroll class="flex-1" testID="host-model-panel">
      <View style={{ width: '100%', maxWidth: 900, alignSelf: 'center', padding: 20, gap: 12 }}>
        <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
          <Text class="text-foreground" style={{ flex: 1, fontSize: 16, fontWeight: 600 }}>
            {copy.hostModels}
          </Text>
          <Button
            testID="host-models-open-providers"
            label={copy.hostConfigureProvider}
            size="sm"
            variant="ghost"
            onPress={props.onOpenProviders}
          />
        </View>
        {store.catalog().length === 0 ? (
          <EmptyState title={copy.hostModelsEmpty} hint={copy.hostModelsEmptyHint} />
        ) : null}
        {store.catalog().map((provider) => (
          <Card variant="flat" padding="sm">
            <View style={{ gap: 8 }}>
              <View style={{ flexDirection: 'row', alignItems: 'center', gap: 6 }}>
                <Text
                  class="text-foreground"
                  style={{ flex: 1, fontSize: 14, fontWeight: 600, numberOfLines: 1 }}
                >
                  {provider.name}
                </Text>
                {provider.enabled ? null : <Badge label={copy.hostProviderDisabled} variant="danger" />}
                {provider.hasKey ? null : <Badge label={copy.hostProviderNoKey} variant="danger" />}
              </View>
              {provider.models.length === 0 ? (
                <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
                  {copy.hostModelsEmpty}
                </Text>
              ) : null}
              {/* 一家可能几十个模型：横排换行，点一下即切换（面板留着，能看到高亮跟过去） */}
              <View style={{ flexDirection: 'row', flexWrap: 'wrap', gap: 6 }}>
                {provider.models.map((model) => (
                  <Button
                    label={model}
                    size="sm"
                    testID={`host-model-${provider.id}-${model}`}
                    variant={isCurrent(provider.id, model) ? 'primary' : 'secondary'}
                    disabled={!provider.enabled || !provider.hasKey}
                    onPress={() => void store.useModel(provider.id, model)}
                  />
                ))}
              </View>
            </View>
          </Card>
        ))}
      </View>
    </Scroll>
  )
}
