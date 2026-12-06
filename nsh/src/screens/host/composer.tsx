// 本机模式的输入区：与桌面端同形 —— 一条带边框的圆角容器，里面是多行输入 + 发送/停止。
//
// 草稿留在这里（不随消息区 / 模型面板切换而卸载）：选了模型回来还得接着写。
// 发送失败要把原文放回输入框 —— 用户敲的字不能因为一次失败就没了。

import { Text, View, signal } from 'nsh'
import { copy } from '../../domain/copy'
import type { HostStore } from '../../state/host'
import { Button, TextField } from '../../ui'
import { RADIUS, color } from '../../ui/tokens'

/** 一行的高度与六行的上限（再多就内部滚动，不把消息区挤没）。 */
const MIN_HEIGHT = 40
const MAX_HEIGHT = 168

export interface HostComposerProps {
  store: HostStore
}

export function HostComposer(props: HostComposerProps) {
  const draft = signal('')
  const composing = signal(false)
  const height = signal(MIN_HEIGHT)

  const send = (): void => {
    // 输入法组合期的 Enter 是选字，不是发送
    if (composing()) return
    const text = draft()
    if (!text.trim()) return
    const before = { text, height: height() }
    draft.set('')
    height.set(MIN_HEIGHT)
    void props.store.send(text).then((ok) => {
      // 失败才还原，且只在用户没接着打新字时（否则会把他刚敲的覆盖掉）
      if (ok || draft().trim()) return
      draft.set(before.text)
      height.set(before.height)
    })
  }

  const working = (): boolean => props.store.working()

  return (
    <View style={{ paddingHorizontal: 20, paddingTop: 6, paddingBottom: 10 }}>
      <View style={{ width: '100%', maxWidth: 900, alignSelf: 'center', gap: 4 }}>
        <View
          style={{
            flexDirection: 'row',
            alignItems: 'flex-end',
            gap: 8,
            padding: 6,
            borderWidth: 1,
            borderColor: color('border'),
            borderRadius: RADIUS + 2,
            backgroundColor: color('card'),
          }}
        >
          <View style={{ flex: 1 }}>
            <TextField
              testID="host-input"
              variant="plain"
              value={draft()}
              placeholder={copy.hostSendPlaceholder}
              multiline={true}
              // Enter 提交、Shift+Enter 换行；组合期按 Enter 是选字，靠 onComposition 挡住
              submitBehavior="submit"
              height={height()}
              minHeight={MIN_HEIGHT}
              maxHeight={MAX_HEIGHT}
              onChange={(value) => draft.set(value)}
              onSubmit={() => send()}
              onComposition={(active) => composing.set(active)}
              onContentHeight={(next) => height.set(Math.min(Math.max(next, MIN_HEIGHT), MAX_HEIGHT))}
            />
          </View>
          {working() ? (
            <Button
              testID="host-send"
              label={copy.stop}
              icon="stop"
              variant="danger"
              size="sm"
              onPress={() => props.store.cancel()}
            />
          ) : (
            <Button
              testID="host-send"
              label={copy.send}
              icon="send"
              variant="primary"
              size="sm"
              onPress={send}
            />
          )}
        </View>
        <Text class="text-muted-foreground" style={{ fontSize: 11, textAlign: 'center' }}>
          {copy.composerHint}
        </Text>
      </View>
    </View>
  )
}
