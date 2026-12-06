// 输入区 + 发送/停止按钮（M7 换成控件层）。
//
// 四道闸的口径全在 `domain/composer.ts`（纯函数、有单测），这里只做三件事：
// 把 TextField 的事件翻译成那四个输入、按结果清不清草稿、把「没连上」写在输入框上方。
//
// `submitBehavior="submit"` 是这里唯一正确的选择：多行 + `submit` 时 Enter 提交、
// Shift+Enter 换行（`newline` 会让 Enter 只换行，用户敲完永远发不出去）。
// 中文输入法组合期间按 Enter 是**选字**：靠 `onCompositionChange` 挡住。

import { signal, Text, View } from 'nsh'
import type { RuntimeDTO } from '../../shared/remote/index'
import { copy } from '../../domain/copy'
import { decideSubmit } from '../../domain/composer'
import { canStop } from '../../domain/runtime-view'
import type { ChatStore } from '../../state/chat'
import { Button, TextField } from '../../ui'
import { color } from '../../ui/tokens'

/** 输入框高度：一行的高度与六行的上限（再多就内部滚动，不把消息窗口挤没）。 */
const MIN_HEIGHT = 36
const MAX_HEIGHT = 132

export interface ComposerProps {
  store: ChatStore
  /** 已把「没收到过运行态事件」的兜底算进来（见 `screens/chat/index.tsx`）。 */
  runtime: () => RuntimeDTO
  /** 链路是否可用（`store.state().link === 'open'`）。离线只挡发送、不动草稿。 */
  online: () => boolean
}

export function Composer(props: ComposerProps) {
  const draft = signal('')
  const composing = signal(false)
  const inFlight = signal(false)
  const height = signal(MIN_HEIGHT)

  const submit = async (text: string): Promise<void> => {
    const decision = decideSubmit({
      draft: text,
      composing: composing(),
      online: props.online(),
      inFlight: inFlight(),
    })
    if (decision.kind === 'ignore') return
    inFlight.set(true)
    try {
      const outcome = await props.store.send(decision.text)
      // 只有「发出去了」才清空：失败 / 离线都把原文留在输入框里（那是用户敲的）
      if (outcome.kind === 'sent') {
        draft.set('')
        height.set(MIN_HEIGHT)
      }
    } finally {
      inFlight.set(false)
    }
  }

  const stopping = (): boolean => props.store.cancelling()

  return (
    <View
      class="bg-card"
      style={{
        paddingHorizontal: 12,
        paddingVertical: 10,
        gap: 6,
        borderTopWidth: 1,
        borderColor: color('border'),
      }}
    >
      {props.store.notice() ? (
        <Text class="text-destructive" style={{ fontSize: 12 }}>{props.store.notice()}</Text>
      ) : null}
      {/* 离线是持续状态，不是一次性提示：只要链路不通，这句话就该一直挂在这儿 */}
      {props.online() ? null : (
        <Text class="text-muted-foreground" style={{ fontSize: 12 }}>{copy.offlineCannotSend}</Text>
      )}

      <View style={{ flexDirection: 'row', alignItems: 'flex-end', gap: 8 }}>
        <View style={{ flex: 1 }}>
          <TextField
            testID="composer-input"
            multiline={true}
            submitBehavior="submit"
            value={draft()}
            placeholder={copy.draftPlaceholder}
            height={height()}
            minHeight={MIN_HEIGHT}
            maxHeight={MAX_HEIGHT}
            onChange={(value) => draft.set(value)}
            onSubmit={(text) => void submit(text)}
            onComposition={(active) => composing.set(active)}
            onContentHeight={(next) => height.set(Math.min(Math.max(next, MIN_HEIGHT), MAX_HEIGHT))}
          />
        </View>
        {canStop(props.runtime()) ? (
          <Button
            label={stopping() ? copy.stopping : copy.stop}
            icon="stop"
            variant="secondary"
            onPress={() => void props.store.cancel()}
          />
        ) : (
          <Button label={copy.send} icon="send" variant="primary" onPress={() => void submit(draft())} />
        )}
      </View>
    </View>
  )
}
