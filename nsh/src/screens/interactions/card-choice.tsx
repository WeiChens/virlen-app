// AI 提问（`kind:'choice'`）：选项 + 自定义回复。
//
// 与授权卡的区别：提问**不是安全边界**（答错只是走错分支），所以没有二次确认，
// 只有「取消 / 提交」两颗按钮；但空回执不能发 —— 给引擎发一条空回执会让 AI 无从判断
// 用户到底选了什么（共享包 `normalizeChoiceAnswer` 对此返回 null）。
//
// 形状照桌面端的行内卡（16 篇 §3.2 / §3.3）：外框圆角 6、头行 8、体 `0 10 8`，
// 选项是**真圆点 / 方框**（不是 `✓ ` 字符前缀），按钮走 `xs` 档（高 22）。

import { Text, View } from 'nsh'
import type { InteractionDTO } from '../../shared/remote/index'
import { choiceValue } from '../../domain/answer-value'
import { copy } from '../../domain/copy'
import {
  canSubmitChoice,
  denyLabel,
  interactionHeadline,
  toggleChoice,
  type InteractionAnswerer,
  type InteractionCardEntry,
} from '../../domain/interaction-view'
import { Badge, Button, Icon, TextField } from '../../ui'
import { font, color } from '../../ui/tokens'
import { InteractionBody, InteractionFrame, InteractionHead } from './frame'
import type { CardUi } from './index'

/** 选项的勾选标记边长（桌面端 `1.3em` @ 10pt 字号 = 13）。 */
const MARK = 13

export interface ChoiceCardProps {
  store: InteractionAnswerer
  entry: () => InteractionCardEntry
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
  const isOn = (option: string): boolean => selected().indexOf(option) >= 0
  const multi = (): boolean => dto().multi === true

  const toggle = (option: string): void => {
    if (submitting()) return
    props.patch({ selected: toggleChoice(selected(), option, multi()) })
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
    <InteractionFrame testID={`${dto().interactionId}-card`}>
      <InteractionHead
        label={copy.interactionChoice}
        summary={dto().title?.trim() || question()}
        badges={
          <View style={{ flexDirection: 'row', gap: 4 }}>
            {multi() ? <Badge label={copy.multiHint} variant="neutral" /> : null}
            {headline().global ? <Badge label={copy.interactionGlobal} /> : null}
          </View>
        }
      />
      <InteractionBody>
        {/* 问题全文：12pt / 行高 1.45（桌面端 `.inline-interaction-question`） */}
        <Text
          class="text-foreground"
          style={{ fontSize: font('sm'), lineHeight: 17, numberOfLines: 4 }}
        >
          {question()}
        </Text>

        {options().length > 0 ? (
          <View style={{ gap: 3 }}>
            {options().map((option, index) => (
              <View
                testID={`${dto().interactionId}-option-${index}`}
                role={multi() ? 'checkbox' : 'radio'}
                accessibilityLabel={option}
                accessibilityState={{ checked: isOn(option) }}
                onPress={() => toggle(option)}
                class={isOn(option) ? 'bg-primary-soft' : 'bg-transparent'}
                hoverStyle={{ backgroundColor: color(isOn(option) ? 'primary-soft' : 'accent') }}
                style={{
                  flexDirection: 'row',
                  alignItems: 'center',
                  gap: 6,
                  paddingHorizontal: 6,
                  paddingVertical: 3,
                  borderWidth: 1,
                  borderColor: isOn(option) ? color('primary') : 'transparent',
                  borderRadius: 6,
                }}
              >
                {/* 真圆点 / 方框（桌面端 `.inline-interaction-mark`）：选中填主色 + 白勾 */}
                <View
                  style={{
                    width: MARK,
                    height: MARK,
                    borderWidth: 1.5,
                    borderColor: color(isOn(option) ? 'primary' : 'border'),
                    // 单选是圆、多选是方（桌面端 `border-radius: 50%` / `3px`）
                    borderRadius: multi() ? 3 : MARK / 2,
                    backgroundColor: isOn(option) ? color('primary') : 'transparent',
                    alignItems: 'center',
                    justifyContent: 'center',
                  }}
                >
                  {isOn(option) ? (
                    <Icon name="check" size={9} color={color('primary-foreground')} />
                  ) : null}
                </View>
                <Text style={{ fontSize: font('sm'), flexShrink: 1 }}>{option}</Text>
              </View>
            ))}
          </View>
        ) : null}

        {/* 自定义回复：12pt / 内距 `3 8` / 圆角 6（桌面端 `.inline-interaction-input`） */}
        <TextField
          multiline={true}
          variant="plain"
          value={props.ui().reply}
          placeholder={options().length > 0 ? copy.choiceExtraPlaceholder : copy.choiceReplyPlaceholder}
          minHeight={26}
          maxHeight={96}
          onChange={(value) => props.patch({ reply: value })}
        />

        <View style={{ flexDirection: 'row', alignItems: 'center', gap: 6, marginTop: 6 }}>
          {submitting() ? (
            <Text class="text-muted-foreground" style={{ fontSize: font('sm') }}>
              {copy.submitting}
            </Text>
          ) : (
            <Button
              testID={`${dto().interactionId}-deny`}
              label={denyLabel(dto())}
              size="xs"
              variant="secondary"
              onPress={deny}
            />
          )}
          {/* 幽灵的「暂存」类动作靠左，主按钮靠右（桌面端 `margin-right: auto`） */}
          <View style={{ flex: 1 }} />
          {submitting() ? null : canSubmit() ? (
            <Button
              testID={`${dto().interactionId}-choose`}
              label={copy.submitChoice}
              size="xs"
              variant="primary"
              onPress={submit}
            />
          ) : (
            // 空回执时不给可点的按钮（点了也只会被电脑侧拒）
            <Text class="text-muted-foreground" style={{ fontSize: font('sm') }}>
              {copy.submitChoice}
            </Text>
          )}
        </View>
      </InteractionBody>
    </InteractionFrame>
  )
}
