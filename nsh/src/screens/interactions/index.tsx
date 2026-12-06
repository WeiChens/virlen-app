// 交互卡片区（M6）：本会话的 + 全局的（`sessionId === ''`）。
//
// 两张卡片的**局部状态**（选中项 / 自定义回复 / 是否展开 / 是否勾选）放在这个父组件的
// `signal<Map>` 里，按 `interactionId` 记账 —— 与消息列表「展开态放行 key 的集合」同一条纪律：
// 卡片被移除后如果还有状态留在组件里，下一条数据会继承上一条的勾选（于是「我没勾它就允许了」）。

import { Scroll, Text, View, signal } from 'nsh'
import type { InteractionAnswerer, InteractionCardEntry } from '../../domain/interaction-view'
import { AuthorizationCard } from './card-authorization'
import { ChoiceCard } from './card-choice'

/**
 * 卡片区最多占多高（再高就自己滚）。
 *
 * 为什么必须有上限：交互卡片在会话页的**消息区之上**，而它们的高度是电脑侧给的
 * （脚本正文、选项多少都不定）。不封顶时，一多就把消息列表与输入区挤到屏外 ——
 * 而用户此刻恰恰需要那两样东西（看上下文、敲下一句话）。
 */
const LIST_MAX_HEIGHT = 280

export interface CardUi {
  /** `choose`：选中的选项（顺序 = 用户点击顺序）。 */
  selected: string[]
  /** `choose`：自定义回复。 */
  reply: string
  /** 高风险授权：原文是否已展开。 */
  expanded: boolean
  /** 高风险授权：是否已勾选「我已核对」。 */
  ack: boolean
  /** 高风险授权：是否已进入二次确认面板。 */
  confirming: boolean
}

export const EMPTY_CARD_UI: CardUi = {
  selected: [],
  reply: '',
  expanded: false,
  ack: false,
  confirming: false,
}

export interface InteractionCardsProps {
  store: InteractionAnswerer
  /**
   * 这次要画的卡片：可见范围由调用方决定（客端按会话过滤，本机模式只画当前会话的）。
   *
   * 传函数而不是数组：它参与绑定重算（新卡片到达时要重新画）。
   */
  entries: () => readonly InteractionCardEntry[]
  /** 卡片区上方那行过程提示（「电脑已处理 / 已过期」这类）；没有就不画。 */
  notice?: () => string | null
}

export function InteractionCards(props: InteractionCardsProps) {
  const ui = signal<ReadonlyMap<string, CardUi>>(new Map())
  const uiFor = (id: string): CardUi => ui().get(id) ?? EMPTY_CARD_UI
  const patch = (id: string, next: Partial<CardUi>): void => {
    const map = new Map(ui())
    map.set(id, { ...uiFor(id), ...next })
    ui.set(map)
  }
  const items = (): readonly InteractionCardEntry[] => props.entries()
  const notice = (): string | null => props.notice?.() ?? null

  return (
    <View>
      {notice() ? (
        <Text class="px-4 py-1 text-xs text-muted-foreground">{notice()}</Text>
      ) : null}
      {items().length > 0 ? (
        <Scroll style={{ maxHeight: LIST_MAX_HEIGHT }}>
          {items().map((entry) =>
            entry.dto.kind === 'choice' ? (
              <ChoiceCard
                store={props.store}
                entry={() => entry}
                ui={() => uiFor(entry.dto.interactionId)}
                patch={(next) => patch(entry.dto.interactionId, next)}
              />
            ) : (
              <AuthorizationCard
                store={props.store}
                entry={() => entry}
                ui={() => uiFor(entry.dto.interactionId)}
                patch={(next) => patch(entry.dto.interactionId, next)}
              />
            ),
          )}
        </Scroll>
      ) : null}
    </View>
  )
}
