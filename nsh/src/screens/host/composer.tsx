// 本机模式的输入区：与桌面端同形 —— 一条带边框的圆角容器，里面是多行输入 + 发送/停止。
//
// 草稿按**会话**存在 store 里（`HostStore.drafts`，与桌面端 `getSessionInput(sessionId)` 同口径）：
// 切换会话不丢自己那格字，也不会把上一个会话没发出去的字带到下一个会话里去。
// 发送失败要把原文放回输入框 —— 用户敲的字不能因为一次失败就没了。

import { Text, View, effect, keymap, signal, untracked } from 'nsh'
import type { InputRef } from 'nsh'
import { copy } from '../../domain/copy'
import { WELCOME_DRAFT_KEY, type HostStore } from '../../state/host'
import { Button, TextField } from '../../ui'
import { RADIUS, color } from '../../ui/tokens'

/** 一行的高度与六行的上限（再多就内部滚动，不把消息区挤没）。 */
const MIN_HEIGHT = 40
const MAX_HEIGHT = 168

export interface HostComposerProps {
  store: HostStore
  /**
   * 切到另一格草稿后要不要把焦点送回输入区（主区在对话面板时才要）。
   * 检索 / Provider 面板自己要用键盘，别抢。
   */
  focusOnSwitch?: boolean
}

export function HostComposer(props: HostComposerProps) {
  const composing = signal(false)
  const height = signal(MIN_HEIGHT)
  /** 输入框 ref（普通变量：不参与渲染）：切草稿时用它下发光标。 */
  let input: InputRef | null = null
  /** 已经对哪一格草稿做过「聚焦 + 放回光标」：同一格只做一次，之后归原生。 */
  let restoredFor: string | null = null

  /** 草稿键：当前会话 id；欢迎页（还没建会话）用 `WELCOME_DRAFT_KEY` 那一格。 */
  const draftKey = (): string => props.store.current()?.id ?? WELCOME_DRAFT_KEY
  const draft = (): string => props.store.draftFor(draftKey())

  /**
   * 换到另一格草稿（换会话 / 欢迎页 ↔ 会话）时：把焦点送回输入区，并把上次的光标放回去。
   *
   * ⚠️ 用命令式 `setSelection` 而**不是**受控选区（`selectedRange`）一直喂：
   * 真窗口实测（08 §8.18）每帧把选区回灌给输入框会跟打字抢光标 —— 连打 10 个字被排成
   * `acjihgfedb`。只下发一次没有这个回路。
   *
   * 焦点也得送回来：点侧栏换会话之后键盘焦点在会话行上，不送回来的话「切回来接着改」
   * 根本不成立（用户还得再点一下输入框，而一点就把光标放到了点击处）。
   */
  effect(() => {
    const key = draftKey()
    if (key === restoredFor) return
    restoredFor = key
    // 只在这一轮取值：往后这格草稿怎么变（打字）都不重算、不抢光标
    untracked(() => {
      if (props.focusOnSwitch === false) return
      const text = props.store.draftFor(key)
      const cursor = Math.max(0, Math.min(props.store.draftCursorFor(key), text.length))
      input?.focus()
      if (cursor > 0) input?.setSelection(cursor)
    })
  })

  const send = (): void => {
    // 输入法组合期的 Enter 是选字，不是发送
    if (composing()) return
    const key = draftKey()
    const text = draft()
    if (!text.trim()) return
    const before = { text, cursor: props.store.draftCursorFor(key), height: height() }
    props.store.setDraft(key, '')
    height.set(MIN_HEIGHT)
    void props.store.send(text).then((ok) => {
      if (ok) return
      // 失败才还原；还原到**当前**那一格（发送可能顺手建了新会话），
      // 且只在用户没接着敲新字时（否则会把他刚敲的覆盖掉）
      const now = draftKey()
      if (props.store.draftFor(now).trim()) return
      props.store.setDraft(now, before.text)
      props.store.setDraftCursor(now, before.cursor)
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
              inputRef={(node) => {
                input = node
              }}
              onChange={(value) => props.store.setDraft(draftKey(), value)}
              onSelectionChange={(start) => props.store.setDraftCursor(draftKey(), start)}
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
