// 授权（`kind:'authorization'`）：允许 / 拒绝 / 暂存。
//
// 高风险（`tier:'high'`）的三件事，缺一不可（docs/nsh-client/06 §6.2）：
// 1. 卡片默认**折叠**，原文必须由用户点开才显示（避免「一眼扫过就点允许」）；
// 2. 勾选确认前，「确认放行」不是一个可点的按钮；
// 3. 应答带 `confirmed: true` —— 电脑侧**独立校验**，本端漏改不算数。
//
// 终端内确认（`presentation:'terminal'`）：只有「原样执行 / 拒绝」，没有暂存、也不提供编辑
// （那类授权的价值就在于「当面核对命令」，能改就等于换了命令）。
//
// 形状照桌面端的行内卡（16 篇 §3.4）：头行（徽标 / 摘要 / 权限 key / 展开键）+ 体
// （说明 → 警示条 → 待执行内容 → 动作）。高危时外框描边转红，动作按钮走 `xs` 档。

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
  type InteractionAnswerer,
  type InteractionCardEntry,
} from '../../domain/interaction-view'
import { Badge, Button, Icon } from '../../ui'
import { RADIUS_INNER, font, color } from '../../ui/tokens'
import { InteractionBody, InteractionFrame, InteractionHead } from './frame'
import type { CardUi } from './index'

/** 展开后的原文最多占多高（再长就内部滚，别把消息窗口挤没）。 */
const BODY_MAX_HEIGHT = 240

export interface AuthorizationCardProps {
  store: InteractionAnswerer
  entry: () => InteractionCardEntry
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
  const dangerous = (): boolean => dto().risk === 'dangerous'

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
          size="xs"
          variant="primary"
          onPress={() => props.patch({ confirming: true, expanded: true })}
        />
      )
    }
    if (high() && !props.ui().ack) {
      // 没勾选就不给出可点的动作（不是「点了报错」）
      return (
        <Text class="text-muted-foreground" style={{ fontSize: font('sm') }}>
          {copy.confirmRun}
        </Text>
      )
    }
    return high() ? (
      <Button
        testID={`${id}-confirm`}
        label={copy.confirmRun}
        size="xs"
        variant="danger"
        onPress={() => answer('allow', true)}
      />
    ) : (
      <Button
        testID={`${id}-allow`}
        label={primaryLabel(dto())}
        size="xs"
        variant="primary"
        onPress={() => answer('allow')}
      />
    )
  }

  /** 元信息一行：不使用沙盒 · 终端内确认的编辑限制。 */
  const meta = (): string => {
    const parts: string[] = []
    if (dto().sandboxBypass) parts.push(copy.interactionSandboxBypass)
    if (terminal()) parts.push(copy.interactionEditOnDesktop)
    return parts.join(' · ')
  }

  return (
    <InteractionFrame testID={`${dto().interactionId}-card`} dangerous={high() && dangerous()}>
      <InteractionHead
        label={terminal() ? copy.interactionTerminal : copy.interactionAuth}
        auth={true}
        summary={dto().title?.trim() || dto().subTitle?.trim() || copy.interactionAuth}
        perm={dto().permName?.trim() || undefined}
        badges={
          <View style={{ flexDirection: 'row', gap: 4 }}>
            {high() ? <Badge label={copy.interactionHighRisk} variant="warn" /> : null}
            {headline().global ? <Badge label={copy.interactionGlobal} /> : null}
            {dto().risk ? <Badge label={riskLabel(dto().risk) ?? ''} variant="danger" /> : null}
          </View>
        }
        onToggle={high() ? () => props.patch({ expanded: !expanded() }) : undefined}
        toggleTestID={`${dto().interactionId}-expand`}
        expanded={expanded()}
      />
      <InteractionBody>
        {/* 1. 说明：AI 为什么这么做（12pt / 行高 1.5） */}
        {dto().subTitle?.trim() ? (
          <Text
            class="text-muted-foreground"
            style={{ fontSize: font('sm'), lineHeight: 18 }}
          >
            {dto().subTitle}
          </Text>
        ) : null}

        {/* 2. 警示：风险 / 脱壳提示（左边 3pt 竖条 + 软底，桌面端 `.inline-auth-hint`） */}
        {dto().hint?.trim() ? (
          <View
            class={dangerous() ? 'bg-destructive-soft' : 'bg-warning-soft'}
            style={{
              flexDirection: 'row',
              gap: 5,
              paddingHorizontal: 8,
              paddingVertical: 4,
              borderLeftWidth: 3,
              borderLeftColor: color(dangerous() ? 'destructive' : 'warning'),
              borderTopRightRadius: 6,
              borderBottomRightRadius: 6,
            }}
          >
            <Icon name="alert" size={13} color={color(dangerous() ? 'danger' : 'warning-strong')} />
            <Text
              class={dangerous() ? 'text-danger' : 'text-warning-strong'}
              style={{ fontSize: font('xs'), lineHeight: 16, flex: 1 }}
            >
              {dto().hint}
            </Text>
          </View>
        ) : null}

        {/* 3. 待执行内容：深底代码块（原文折叠由安全规则决定，与外观无关） */}
        {expanded() ? (
          <Scroll style={{ maxHeight: BODY_MAX_HEIGHT }}>
            <TextView markdown={fenced(body())} selectable={true} codeBlockLanguageLabel={false} />
          </Scroll>
        ) : (
          <Text class="text-muted-foreground" style={{ fontSize: font('xs') }}>
            {copy.highRiskFoldedHint}
          </Text>
        )}

        {meta() ? (
          <Text class="text-muted-foreground" style={{ fontSize: font('xs') }}>
            {meta()}
          </Text>
        ) : null}

        {/* 高风险二次确认面板：勾选之前「确认放行」不是按钮 */}
        {props.ui().confirming && high() ? (
          <View
            class="bg-destructive-soft"
            style={{ padding: 8, gap: 8, borderRadius: RADIUS_INNER }}
          >
            <Text class="text-danger" style={{ fontSize: font('xs') }}>
              {copy.highRiskTitle}
            </Text>
            <Scroll style={{ maxHeight: 160 }}>
              <TextView markdown={fenced(body())} selectable={true} codeBlockLanguageLabel={false} />
            </Scroll>
            <View
              style={{ padding: 8 }}
              testID={`${dto().interactionId}-ack`}
              onPress={() => props.patch({ ack: !props.ui().ack })}
            >
              <Text
                class={props.ui().ack ? 'text-primary' : 'text-muted-foreground'}
                style={{ fontSize: font('sm') }}
              >
                {`${props.ui().ack ? '☑' : '☐'} ${copy.ackHighRisk}`}
              </Text>
            </View>
          </View>
        ) : null}

        {/* 4. 动作：拒绝 / 暂存（幽灵，靠左）/ 主按钮（靠右） */}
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
              onPress={() => answer('deny')}
            />
          )}
          {submitting() || !canShelve(dto()) ? null : (
            <Button
              testID={`${dto().interactionId}-shelve`}
              label={copy.shelve}
              size="xs"
              variant="ghost"
              onPress={() => answer('shelve')}
            />
          )}
          <View style={{ flex: 1 }} />
          {submitting() ? null : primary()}
        </View>
      </InteractionBody>
    </InteractionFrame>
  )
}
