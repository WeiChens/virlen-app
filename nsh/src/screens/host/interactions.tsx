// 本机模式的待应答交互区：命令 / 脚本审批、MCP 审批、AI 提问三类 + 高风险二次确认 + 暂存。
//
// 卡片的**外观与安全规则不在这里**：`screens/interactions/*` 是唯一一份（客端也在用）。
// 这里只做两件适配：引擎载荷 → 卡片 DTO、卡片动作 → 引擎回执 —— 两个方向都是纯函数，
// 在 `domain/host-interaction.ts` 里被逐条钉过。
//
// 为什么这块要常驻在「面板之外」（挂在主区工具栏之下，切到检索 / 模型 / 设置面板也不消失）：
// AI 就卡在它上面等 —— 用户去翻了一眼模型清单，回来还得能接着答。

import { Text, View, signal } from 'nsh'
import {
  answerNotice,
  type AnswerOptions,
  type InteractionAnswerer,
  type InteractionCardEntry,
} from '../../domain/interaction-view'
import { copy } from '../../domain/copy'
import { hostAnswerPlan, hostInteractionDTO } from '../../domain/host-interaction'
import type { AnswerAction } from '../../shared/remote/index'
import type { HostStore } from '../../state/host'
import { font } from '../../ui/tokens'
import { InteractionCards } from '../interactions'

export interface HostInteractionCardsProps {
  store: HostStore
}

export function HostInteractionCards(props: HostInteractionCardsProps) {
  const store = props.store
  /** 正在提交的动作（按 `requestId`）：同一张卡串行，按下的那颗按钮才转圈。 */
  const answering = signal<ReadonlyMap<string, AnswerAction>>(new Map())

  /**
   * 卡片唯一的出口。
   *
   * 三道本地闸（都是「不发注定被拒的请求」）：串行（同一 id 在途时忽略后续点击）、
   * 动作合法性 + 高风险确认 + 空回执（判定与文案都在纯函数 / 共享包里，不在这里重写）。
   */
  const answerer: InteractionAnswerer = {
    async answer(
      requestId: string,
      action: AnswerAction,
      options: AnswerOptions = {},
    ): Promise<boolean> {
      if (answering().has(requestId)) return false
      const item = store.interactions().find((entry) => entry.requestId === requestId)
      // 卡片已经不在了（引擎撤销 / 会话被删）：不发请求，也不报错
      if (!item) return false
      const plan = hostAnswerPlan(hostInteractionDTO(item), action, options)
      if ('blocked' in plan) {
        store.notice.set(answerNotice(plan.blocked))
        return false
      }
      const pending = new Map(answering())
      pending.set(requestId, action)
      answering.set(pending)
      try {
        return await store.answer(requestId, plan.payload)
      } finally {
        const cleared = new Map(answering())
        cleared.delete(requestId)
        answering.set(cleared)
      }
    },
  }

  const entries = (): readonly InteractionCardEntry[] =>
    store.interactions().map((item) => ({
      dto: hostInteractionDTO(item),
      answering: answering().get(item.requestId),
    }))

  return (
    <View>
      {/* 「N 个待你回答」：≥2 张才出现（一张不必报数字，桌面端也这么分） */}
      {entries().length > 1 ? (
        <Text
          class="text-muted-foreground"
          style={{ fontSize: font('xs'), paddingLeft: 20, paddingTop: 4 }}
        >
          {copy.interactionCount(entries().length)}
        </Text>
      ) : null}
      <InteractionCards store={answerer} entries={entries} />
    </View>
  )
}
