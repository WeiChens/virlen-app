// 模型面板（本机模式的第二屏）：按家分组的模型清单 + 这家能选的推理强度。
//
// 口径与桌面端一致：模型与强度都是**会话级**的 —— 换完只影响当前会话；没有会话（欢迎态）
// 时选中的是**新会话的默认**（`setSessionModel` 在没有会话时就退化成 `useModel`）。
// 清单来自引擎（`models()`），**不含密钥**（只报有没有）。当前值取引擎解析出来的实效值，
// 不是设置里的 `defaultSelectModel`：选中的 Provider 被停用时两者会不同。
//
// 为什么铺在主区而不是浮层：nsh 一期没有通用的弹出层控件（`Overlay` 要自己管锚点与
// 关闭时机），而这块的交互就是「看一眼清单，点一个」—— 占满主区最省事，也不遮挡侧栏。

import { Scroll, Text, View } from 'nsh'
import { font } from '../../ui/tokens'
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
  // 有会话时按会话自己那一对高亮（端级 `selected` 是「新会话的默认」，两者会不同）
  const isCurrent = (providerId: string, modelId: string): boolean => {
    const session = store.current()
    if (session?.providerId) {
      return session.providerId === providerId && session.model === modelId
    }
    const selected = store.selected()
    return selected !== null && selected.providerId === providerId && selected.modelId === modelId
  }
  // 组件体只跑一次 → 画面上的这些都写成函数，让绑定重算时现读 signal
  const scope = (): string => {
    const session = store.current()
    if (!session?.model) return ''
    return session.providerName ? `${session.providerName} · ${session.model}` : session.model
  }
  const effortOptions = (): string[] => store.current()?.effortOptions ?? []
  const effort = (): string => store.current()?.effort ?? ''
  const effortEffective = (): string => store.current()?.effortEffective ?? ''
  const hasSession = (): boolean => store.current() !== null

  return (
    <Scroll class="flex-1" testID="host-model-panel">
      <View style={{ width: '100%', maxWidth: 900, alignSelf: 'center', padding: 20, gap: 12 }}>
        <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
          <Text class="text-foreground" style={{ flex: 1, fontSize: font('xl'), fontWeight: 600 }}>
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
        <Text
          testID="host-model-scope"
          class="text-muted-foreground"
          style={{ fontSize: font('sm') }}
        >
          {copy.hostModelScope(scope())}
        </Text>
        {store.catalog().length === 0 ? (
          <EmptyState title={copy.hostModelsEmpty} hint={copy.hostModelsEmptyHint} />
        ) : null}
        {store.catalog().map((provider) => (
          <Card variant="flat" padding="sm">
            <View style={{ gap: 8 }}>
              <View style={{ flexDirection: 'row', alignItems: 'center', gap: 6 }}>
                <Text
                  class="text-foreground"
                  style={{ flex: 1, fontSize: font('base'), fontWeight: 600, numberOfLines: 1 }}
                >
                  {provider.name}
                </Text>
                {provider.enabled ? null : <Badge label={copy.hostProviderDisabled} variant="danger" />}
                {provider.hasKey ? null : <Badge label={copy.hostProviderNoKey} variant="danger" />}
              </View>
              {provider.models.length === 0 ? (
                <Text class="text-muted-foreground" style={{ fontSize: font('sm') }}>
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
                    onPress={() => void store.setSessionModel(provider.id, model)}
                  />
                ))}
              </View>
            </View>
          </Card>
        ))}

        {/* 推理强度与模型同一屏：换完模型紧接着就是「要多想」；没有这个控件的协议不画 */}
        {effortOptions().length > 0 ? (
          <Card variant="flat" padding="sm">
            <View style={{ gap: 6 }}>
              <Text class="text-foreground" style={{ fontSize: font('base'), fontWeight: 600 }}>
                {copy.hostEffort}
              </Text>
              <View style={{ flexDirection: 'row', flexWrap: 'wrap', gap: 6 }}>
                <Button
                  label={copy.hostEffortDefault}
                  size="sm"
                  testID="host-effort-default"
                  variant={effort() ? 'secondary' : 'primary'}
                  disabled={!hasSession()}
                  onPress={() => void store.setSessionEffort('')}
                />
                {effortOptions().map((level) => (
                  <Button
                    label={level}
                    size="sm"
                    testID={`host-effort-${level}`}
                    variant={effort() === level ? 'primary' : 'secondary'}
                    disabled={!hasSession()}
                    onPress={() => void store.setSessionEffort(level)}
                  />
                ))}
              </View>
              {/* 「默认」不是一个具体档位：把实际会下发的那个值说出来，否则用户以为没生效 */}
              {!effort() && effortEffective() ? (
                <Text class="text-muted-foreground" style={{ fontSize: font('xs') }}>
                  {copy.hostEffortEffective(effortEffective())}
                </Text>
              ) : null}
            </View>
          </Card>
        ) : null}
      </View>
    </Scroll>
  )
}
