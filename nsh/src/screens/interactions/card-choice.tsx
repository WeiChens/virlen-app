// AI 提问（`kind:'choice'`）：选项 + 自定义回复（M7 换成控件层）。
//
// 与授权卡的区别：提问**不是安全边界**（答错只是走错分支），所以没有二次确认，
// 只有「取消 / 提交」两颗按钮；但空回执不能发 —— 给引擎发一条空回执会让 AI 无从判断
// 用户到底选了什么（共享包 `normalizeChoiceAnswer` 对此返回 null）。

import { Text, View } from 'nsh'
import type { InteractionDTO } from '../../shared/remote/index'
import { choiceValue } from '../../domain/answer-value'
import { copy } from '../../domain/copy'
import {
  canSubmitChoice,
  denyLabel,
  interactionHeadline,
  toggleChoice,
} from '../../domain/interaction-view'
import type { InteractionEntry, InteractionsStore } from '../../state/interactions'
import { Badge, Button, Card, TextField } from '../../ui'
import type { CardUi } from './index'

export interface ChoiceCardProps {
  store: InteractionsStore
  entry: () => InteractionEntry
  ui: () => CardUi
  patch: (next: Partial<CardUi>) => void
}

export function ChoiceCard(props: ChoiceCardProps) {
  const dto = (): InteractionDTO => props.entry().dto
  const question = (): string => dto().question?.trim() || copy.interactionNoQuestion
  const options = (): readonly string[] => dto().options ?? []
  const selected = (): readonly string[] => props.ui().selected
  const submitting = (): boolean => props.entry().answering !== undefined
  const canSubmit = (): boolean => !submitting() && canSubmitChoice(selected(), props.ui().reply)
  const headline = () => interactionHeadline(dto())

  const toggle = (option: string): void => {
    if (submitting()) return
    props.patch({ selected: toggleChoice(selected(), option, dto().multi === true) })
  }

  const submit = (): void => {
    if (!canSubmit()) return
    const value = choiceValue(selected(), props.ui().reply)
    // 走不到（`canSubmit` 已经挡了空回执），但这是「不发明空载荷」的最后一道
    if (!value) return
    void props.store.answer(dto().interactionId, 'choose', { value })
  }

  const deny = (): void => {
    if (submitting()) return
    void props.store.answer(dto().interactionId, 'deny')
  }

  return (
    <View style={{ margin: 12 }}>
      {/* 卡片入场：从输入框上方浮出来的感觉（`motion.enter`），不进 `List` 回收区，不会被重播 */}
      <Card variant="flat" animateIn={true}>
        <View style={{ gap: 8 }}>
          <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
            <Text class="text-xs text-muted-foreground">{headline().label}</Text>
            {headline().global ? <Badge label={copy.interactionGlobal} /> : null}
            {dto().multi ? <Badge label={copy.multiHint} variant="neutral" /> : null}
          </View>

          <Text class="text-foreground">{question()}</Text>

          {options().map((option, index) => (
            <Card
              variant={selected().indexOf(option) >= 0 ? 'selected' : 'option'}
              padding="sm"
              testID={`${dto().interactionId}-option-${index}`}
              onPress={() => toggle(option)}
            >
              <Text class={selected().indexOf(option) >= 0 ? 'text-foreground' : 'text-muted-foreground'}>
                {selected().indexOf(option) >= 0 ? `✓ ${option}` : option}
              </Text>
            </Card>
          ))}

          <TextField
            multiline={true}
            value={props.ui().reply}
            placeholder={options().length > 0 ? copy.choiceExtraPlaceholder : copy.choiceReplyPlaceholder}
            minHeight={36}
            maxHeight={96}
            onChange={(value) => props.patch({ reply: value })}
          />

          <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
            {submitting() ? (
              <Text class="text-xs text-muted-foreground">{copy.submitting}</Text>
            ) : (
              <Button
                testID={`${dto().interactionId}-deny`}
                label={denyLabel(dto())}
                size="sm"
                variant="secondary"
                onPress={deny}
              />
            )}
            {submitting() ? null : canSubmit() ? (
              <Button
                testID={`${dto().interactionId}-choose`}
                label={copy.submitChoice}
                size="sm"
                variant="primary"
                onPress={submit}
              />
            ) : (
              // 空回执时不给可点的按钮（点了也只会被电脑侧拒）
              <Text class="text-xs text-muted-foreground">{copy.submitChoice}</Text>
            )}
          </View>
        </View>
      </Card>
    </View>
  )
}
