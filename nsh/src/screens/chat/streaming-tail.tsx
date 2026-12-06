// 流尾：正在长的正文 + 运行态一行/几行 + 还没落到窗口的发送行。
//
// 放在 `List` 的 footer 槽里：跟着滚动，但不进单元格回收区（流式行不该被回收）。
//
// 排版顺序刻意是「正文在上、状态在下」：状态行说的是「正文之外还在发生什么」，
// 摆在上方会把读者从正文上挤开。

import { Text, View } from 'nsh'
import { TextView } from 'nsh/base'
import type { RuntimeDTO } from '../../shared/remote/index'
import { copy } from '../../domain/copy'
import { tailView } from '../../domain/runtime-view'
import type { ChatStore, PendingMessage } from '../../state/chat'
import { Badge, Card } from '../../ui'

export interface StreamingTailProps {
  store: ChatStore
  /** 已把「没收到过运行态事件」的兜底算进来（见 `screens/chat/index.tsx`）。 */
  runtime: () => RuntimeDTO
}

export function StreamingTail(props: StreamingTailProps) {
  const text = (): string => props.store.streaming()?.text ?? ''
  const view = () => tailView(props.runtime())

  return (
    <View style={{ paddingHorizontal: 16, paddingVertical: 6, gap: 4 }}>
      {text() ? (
        <Card variant="flat">
          <TextView markdown={text()} options={{ streaming: true }} selectable={true} />
        </Card>
      ) : null}

      {props.store.pendingVisible().map((row) => (
        <PendingRow store={props.store} row={row} />
      ))}

      {view().kind === 'running-tools' ? (
        <View style={{ gap: 4 }}>
          {view().rows.map((row) => (
            <Text style={{ color: 'var(--muted-foreground)', fontSize: 12, numberOfLines: 1 }}>
              {row.label}
            </Text>
          ))}
          {view().more > 0 ? (
            <Text style={{ color: 'var(--muted-foreground)', fontSize: 12 }}>
              {copy.runningMore(view().more)}
            </Text>
          ) : null}
        </View>
      ) : null}
      {view().text ? (
        <Text style={{ color: 'var(--muted-foreground)', fontSize: 12 }}>{view().text}</Text>
      ) : null}
    </View>
  )
}

/**
 * 一条「已经发出去、还没等到 `message.added`」的用户消息。
 *
 * 失败行**可点重发**：点它再发一次同一段文字，`send` 会复用这一行（不新建），
 * 于是连点几次也不会在流尾堆出三行一模一样的字。
 */
function PendingRow(props: { store: ChatStore; row: PendingMessage }) {
  const failed = (): boolean => props.row.status === 'failed'
  return (
    <Card
      variant="bubble"
      onPress={failed() ? () => void props.store.retry(props.row.localId) : undefined}
    >
      <View style={{ gap: 4 }}>
        <Text style={{ color: 'var(--muted-foreground)', fontSize: 12 }}>{copy.roleUser}</Text>
        <Text style={{ color: 'var(--foreground)', fontSize: 14 }}>{props.row.text}</Text>
        {failed() ? (
          <Badge label={copy.sendFailedRow} variant="danger" />
        ) : props.row.status === 'sending' ? (
          <Text style={{ color: 'var(--muted-foreground)', fontSize: 12 }}>{copy.sending}</Text>
        ) : null}
      </View>
    </Card>
  )
}
