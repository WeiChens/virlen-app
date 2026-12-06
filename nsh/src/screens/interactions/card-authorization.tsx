// 授权（`kind:'authorization'`）：允许 / 拒绝 / 暂存（M7 换成控件层）。
//
// 高风险（`tier:'high'`）的三件事，缺一不可（docs/nsh-client/06 §6.2）：
// 1. 卡片默认**折叠**，原文必须由用户点开才显示（避免「一眼扫过就点允许」）；
// 2. 勾选确认前，「确认放行」不是一个可点的按钮；
// 3. 应答带 `confirmed: true` —— 电脑侧**独立校验**，本端漏改不算数。
//
// 终端内确认（`presentation:'terminal'`）：只有「原样执行 / 拒绝」，没有暂存、也不提供编辑
// （那类授权的价值就在于「当面核对命令」，能改就等于换了命令）。

import { Scroll, Text, View } from 'nsh'
import { TextView } from 'nsh/base'
import type { AnswerAction, InteractionDTO } from '../../shared/remote/index'
import { copy } from '../../domain/copy'
import { fenced } from '../../domain/markdown'
import {
  canShelve,
  denyLabel,
  interactionBody,
  interactionHeadline,
  primaryLabel,
  riskLabel,
} from '../../domain/interaction-view'
import type { InteractionEntry, InteractionsStore } from '../../state/interactions'
import { Badge, Button, Card, RADIUS_INNER } from '../../ui'
import type { CardUi } from './index'

/** 展开后的原文最多占多高（再长就内部滚，别把消息窗口挤没）。 */
const BODY_MAX_HEIGHT = 240

export interface AuthorizationCardProps {
  store: InteractionsStore
  entry: () => InteractionEntry
  ui: () => CardUi
  patch: (next: Partial<CardUi>) => void
}

export function AuthorizationCard(props: AuthorizationCardProps) {
  const dto = (): InteractionDTO => props.entry().dto
  const headline = () => interactionHeadline(dto())
  const high = (): boolean => headline().high
  const terminal = (): boolean => dto().presentation === 'terminal'
  /** 高风险默认折叠；其它类型没有「藏起来」的理由，直接给全文。 */
  const expanded = (): boolean => (high() ? props.ui().expanded : true)
  const body = (): string => interactionBody(dto())
  const answering = (): AnswerAction | undefined => props.entry().answering
  const submitting = (): boolean => answering() !== undefined

  const answer = (action: AnswerAction, confirmed?: boolean): void => {
    if (submitting()) return
    void props.store.answer(dto().interactionId, action, confirmed ? { confirmed: true } : {})
  }

  /**
   * 主按钮：高风险要分两步（先展开确认面板，勾选后才真的可点）。
   *
   * 抽成函数而不是一串嵌套三元：这条链子写错一格就会变成「没勾选也能点」，
   * 而那不会报任何错。
   */
  const primary = () => {
    const id = dto().interactionId
    if (high() && !props.ui().confirming) {
      return (
        <Button
          testID={`${id}-allow`}
          label={primaryLabel(dto())}
          size="sm"
          variant="primary"
          onPress={() => props.patch({ confirming: true, expanded: true })}
        />
      )
    }
    if (high() && !props.ui().ack) {
      // 没勾选就不给出可点的动作（不是「点了报错」）
      return <Text class="text-xs text-muted-foreground">{copy.confirmRun}</Text>
    }
    return high() ? (
      <Button
        testID={`${id}-confirm`}
        label={copy.confirmRun}
        size="sm"
        variant="danger"
        onPress={() => answer('allow', true)}
      />
    ) : (
      <Button
        testID={`${id}-allow`}
        label={primaryLabel(dto())}
        size="sm"
        variant="primary"
        onPress={() => answer('allow')}
      />
    )
  }

  /** 元信息一行：权限 key · 不使用沙盒 · 终端内确认的编辑限制。 */
  const meta = (): string => {
    const parts: string[] = []
    const permName = dto().permName?.trim()
    if (permName) parts.push(permName)
    if (dto().sandboxBypass) parts.push(copy.interactionSandboxBypass)
    if (terminal()) parts.push(copy.interactionEditOnDesktop)
    return parts.join(' · ')
  }

  return (
    <View style={{ margin: 12 }}>
      <Card variant="flat" animateIn={true}>
        <View style={{ gap: 8 }}>
          <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
            <Text class="text-xs text-muted-foreground">{headline().label}</Text>
            {high() ? <Badge label={copy.interactionHighRisk} variant="danger" /> : null}
            {headline().global ? <Badge label={copy.interactionGlobal} /> : null}
            {dto().risk ? <Badge label={riskLabel(dto().risk) ?? ''} variant="warn" /> : null}
          </View>

          {dto().subTitle?.trim() ? <Text class="text-foreground">{dto().subTitle}</Text> : null}

          {expanded() ? (
            <Scroll style={{ maxHeight: BODY_MAX_HEIGHT }}>
              <TextView markdown={fenced(body())} selectable={true} codeBlockLanguageLabel={false} />
            </Scroll>
          ) : (
            <Text class="text-xs text-muted-foreground">{copy.highRiskFoldedHint}</Text>
          )}

          {high() ? (
            <View style={{ flexDirection: 'row' }}>
              <Button
                testID={`${dto().interactionId}-expand`}
                label={expanded() ? copy.collapseBody : copy.expandBody}
                size="sm"
                variant="ghost"
                onPress={() => props.patch({ expanded: !expanded() })}
              />
            </View>
          ) : null}

          {dto().hint?.trim() ? <Text class="text-xs text-muted-foreground">{dto().hint}</Text> : null}
          {meta() ? <Text class="text-xs text-muted-foreground">{meta()}</Text> : null}

          {props.ui().confirming && high() ? (
            <View
              style={{
                padding: 8,
                gap: 8,
                borderRadius: RADIUS_INNER,
                backgroundColor: 'var(--destructive-soft)',
              }}
            >
              <Text class="text-xs text-destructive">{copy.highRiskTitle}</Text>
              <Scroll style={{ maxHeight: 160 }}>
                <TextView markdown={fenced(body())} selectable={true} codeBlockLanguageLabel={false} />
              </Scroll>
              <View
                style={{ padding: 8 }}
                testID={`${dto().interactionId}-ack`}
                onPress={() => props.patch({ ack: !props.ui().ack })}
              >
                <Text class={props.ui().ack ? 'text-primary' : 'text-muted-foreground'}>
                  {`${props.ui().ack ? '☑' : '☐'} ${copy.ackHighRisk}`}
                </Text>
              </View>
            </View>
          ) : null}

          <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
            {submitting() ? (
              <Text class="text-xs text-muted-foreground">{copy.submitting}</Text>
            ) : (
              <Button
                testID={`${dto().interactionId}-deny`}
                label={denyLabel(dto())}
                size="sm"
                variant="secondary"
                onPress={() => answer('deny')}
              />
            )}
            {submitting() || !canShelve(dto()) ? null : (
              <Button
                testID={`${dto().interactionId}-shelve`}
                label={copy.shelve}
                size="sm"
                variant="ghost"
                onPress={() => answer('shelve')}
              />
            )}
            {submitting() ? null : primary()}
          </View>
        </View>
      </Card>
    </View>
  )
}
