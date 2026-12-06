// 本机模式的输入区：与桌面端同形 —— 一条带边框的圆角容器，里面是多行输入 + 发送/停止。
//
// 草稿按**会话**存在 store 里（`HostStore.drafts`，与桌面端 `getSessionInput(sessionId)` 同口径）：
// 切换会话不丢自己那格字，也不会把上一个会话没发出去的字带到下一个会话里去。
// 发送失败要把原文放回输入框 —— 用户敲的字不能因为一次失败就没了。

import { Text, View, keymap, signal } from 'nsh'
import { copy } from '../../domain/copy'
import { WELCOME_DRAFT_KEY, type HostStore } from '../../state/host'
import { Button, TextField } from '../../ui'
import { RADIUS, color } from '../../ui/tokens'

/** 一行的高度与六行的上限（再多就内部滚动，不把消息区挤没）。 */
const MIN_HEIGHT = 40
const MAX_HEIGHT = 168

export interface HostComposerProps {
  store: HostStore
}

export function HostComposer(props: HostComposerProps) {
  const composing = signal(false)
  const height = signal(MIN_HEIGHT)

  /** 草稿键：当前会话 id；欢迎页（还没建会话）用 `WELCOME_DRAFT_KEY` 那一格。 */
  const draftKey = (): string => props.store.current()?.id ?? WELCOME_DRAFT_KEY
  const draft = (): string => props.store.draftFor(draftKey())

  const send = (): void => {
    // 输入法组合期的 Enter 是选字，不是发送
    if (composing()) return
    const key = draftKey()
    const text = draft()
    if (!text.trim()) return
    const before = { text, height: height() }
    props.store.setDraft(key, '')
    height.set(MIN_HEIGHT)
    void props.store.send(text).then((ok) => {
      if (ok) return
      // 失败才还原；还原到**当前**那一格（发送可能顺手建了新会话），
      // 且只在用户没接着敲新字时（否则会把他刚敲的覆盖掉）
      const now = draftKey()
      if (props.store.draftFor(now).trim()) return
      props.store.setDraft(now, before.text)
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
              onChange={(value) => props.store.setDraft(draftKey(), value)}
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
          {copy.hostComposerHint(keymap.label('mod+p'), keymap.label('mod+n'))}
        </Text>
      </View>
    </View>
  )
}
