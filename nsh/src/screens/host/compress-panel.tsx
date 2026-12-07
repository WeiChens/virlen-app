// 压缩面板（主区第五屏）：当前占用 + 两种方式 + 不可逆说明 + 停止 + 结果。
//
// 为什么铺在主区而不是浮层：与模型 / Provider 面板同一个理由（nsh 一期没有通用浮层控件，
// `Overlay` 要自己管锚点与关闭时机）。这块的交互就是「看一眼占了多少，选一种，按下」。
//
// 面板只**展示**判据：能不能压（`canCompress` / `reason`）、占了多少、格式化后的 token 数
// 都是 Rust 算好的 —— 本端不拿 0.4 去比（两处口径分叉时，面板会说「可以压」而引擎回
// 「无需压缩」，用户只会觉得按钮坏了）。

import { Scroll, Text, View } from 'nsh'
import { font } from '../../ui/tokens'
import { copy } from '../../domain/copy'
import type { HostCompressMode, HostStore } from '../../state/host'
import { Badge, Banner, Button, Card, EmptyState } from '../../ui'

export interface HostCompressPanelProps {
  store: HostStore
  /** 回对话区（压缩中也可以走：结果由回包统一收尾，面板关了也不会丢）。 */
  onClose: () => void
}

export function HostCompressPanel(props: HostCompressPanelProps) {
  const store = props.store

  /** 当前占用那一行。三种事实分开说：读不到 / 没有用量数据 / 有数。 */
  const usage = (): string => {
    const context = store.context()
    if (!context) return copy.hostCompressUnreadable
    if (context.percent === null || context.tokensText === null) return copy.hostCompressNoUsage
    return copy.hostCompressUsage(context.percent, context.tokensText, context.windowText)
  }
  /** 引擎说不能压时把它的原句放出来（充裕 / 还没有用量数据）。 */
  const blocked = (): string | null => {
    const context = store.context()
    return context && !context.canCompress ? context.reason : null
  }
  const labelOf = (mode: HostCompressMode): string =>
    mode === 'ai' ? copy.hostCompressModeAi : copy.hostCompressModeRaw
  const hintOf = (mode: HostCompressMode): string =>
    mode === 'ai' ? copy.hostCompressModeAiHint : copy.hostCompressModeRawHint
  const isDefault = (mode: HostCompressMode): boolean => store.context()?.mode === mode
  // 占用读不到时**照常允许**：闸在引擎侧，本端读不到占用不该把功能一起关掉
  const canStart = (): boolean => !store.compressing() && store.context()?.canCompress !== false

  return (
    <Scroll class="flex-1" testID="host-compress-panel">
      <View style={{ width: '100%', maxWidth: 900, alignSelf: 'center', padding: 20, gap: 12 }}>
        <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
          <Text class="text-foreground" style={{ flex: 1, fontSize: font('xl'), fontWeight: 600 }}>
            {copy.hostCompressTitle}
          </Text>
          <Button
            testID="host-compress-back"
            label={copy.hostCompressBack}
            size="sm"
            variant="ghost"
            onPress={props.onClose}
          />
        </View>

        <Text class="text-muted-foreground" style={{ fontSize: font('sm') }}>
          {copy.hostCompressIntro}
        </Text>

        <Card variant="flat" padding="sm">
          <View style={{ gap: 4 }}>
            <Text testID="host-compress-usage" class="text-foreground" style={{ fontSize: font('md') }}>
              {usage()}
            </Text>
            {blocked() ? (
              <Text
                testID="host-compress-blocked"
                class="text-muted-foreground"
                style={{ fontSize: font('sm') }}
              >
                {blocked() ?? ''}
              </Text>
            ) : null}
          </View>
        </Card>

        {/* 上一次的结果留在这里：面板里选完方式就能看到数字，不必回对话区找 */}
        {store.compressReport() ? (
          <Banner
            testID="host-compress-report"
            text={store.compressReport() ?? ''}
            variant="info"
            animateIn={false}
          />
        ) : null}

        {store.current() ? null : <EmptyState title={copy.hostCompressNeedSession} />}

        {(['ai', 'raw'] as const).map((mode) => (
          <Card variant="option" padding="sm">
            <View style={{ gap: 6 }}>
              <View style={{ flexDirection: 'row', alignItems: 'center', gap: 6 }}>
                <Text class="text-foreground" style={{ flex: 1, fontSize: font('base'), fontWeight: 600 }}>
                  {labelOf(mode)}
                </Text>
                {isDefault(mode) ? <Badge label={copy.hostCompressDefault} /> : null}
              </View>
              <Text class="text-muted-foreground" style={{ fontSize: font('sm') }}>
                {hintOf(mode)}
              </Text>
              <View style={{ flexDirection: 'row', gap: 8 }}>
                <Button
                  testID={`host-compress-${mode}`}
                  label={store.compressing() ? copy.hostCompressRunning : copy.hostCompressStart}
                  size="sm"
                  variant={mode === 'ai' ? 'primary' : 'secondary'}
                  disabled={!canStart()}
                  onPress={() => void store.compress(mode)}
                />
              </View>
            </View>
          </Card>
        ))}

        {store.compressing() ? (
          <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
            <Text class="text-muted-foreground" style={{ flex: 1, fontSize: font('sm') }}>
              {copy.hostCompressCancelHint}
            </Text>
            <Button
              testID="host-compress-stop"
              label={copy.hostCompressStop}
              size="sm"
              variant="danger"
              onPress={() => store.cancelCompress()}
            />
          </View>
        ) : null}
      </View>
    </Scroll>
  )
}
