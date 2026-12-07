// 应答载荷的规范化与动作合法性 —— 拷贝自 `virlen-remote` 0.8.0 的 `protocol/answer.ts`。
//
// ⚠️ 这两条是**跨实现镜像**（桌面端 `virlen-app/src/bridge/` 用的是同一套判据）：
// 各写一份必然漂移，而漂移的表现是「AI 收到了内容，但消息渲染不出来」这种看不出错在谁的故障。
// 改这里之前先核桌面端同一条判据。

import type { AnswerAction, AnswerRejectReason, InteractionDTO } from './host-dto'

export interface ChoiceAnswer {
  content: string
  uiData: { selected: string[]; customReply: string }
}

/** 分隔符：与桌面 UI 的「；」一致。 */
export const CHOICE_JOINER = '；'

/**
 * 宽容解析三种输入（字符串 / 字符串数组 / `{selected, customReply}`）→ `{content, uiData}`。
 *
 * `content` = `[selected.join(', '), customReply].filter(Boolean).join('；')`（与桌面 `tool-ui` 同形）。
 * 空结果返回 `null`：给引擎发空回执会让 AI 无从判断用户选了什么。
 */
export function normalizeChoiceAnswer(value: unknown): ChoiceAnswer | null {
  let selected: string[] = []
  let customReply = ''

  if (typeof value === 'string') {
    customReply = value.trim()
  } else if (Array.isArray(value)) {
    selected = value
      .filter((v): v is string => typeof v === 'string')
      .map((v) => v.trim())
      .filter(Boolean)
  } else if (value && typeof value === 'object') {
    const v = value as { selected?: unknown; customReply?: unknown }
    if (Array.isArray(v.selected)) {
      selected = v.selected
        .filter((x): x is string => typeof x === 'string')
        .map((x) => x.trim())
        .filter(Boolean)
    }
    if (typeof v.customReply === 'string') customReply = v.customReply.trim()
  } else {
    return null
  }

  if (!selected.length && !customReply) return null
  const parts: string[] = []
  if (selected.length) parts.push(selected.join(', '))
  if (customReply) parts.push(customReply)
  return { content: parts.join(CHOICE_JOINER), uiData: { selected, customReply } }
}

/**
 * 动作对某类交互是否合法；不合法时返回拒绝原因（固定 `unsupported-by-host`）。
 *
 * 判据与桌面按钮一一对应：`choice` 没有 `allow`；授权没有 `choose`；
 * 终端内确认没有 `shelve`（命令已就绪，没有可暂存的对象）。
 */
export function answerActionError(
  interaction: Pick<InteractionDTO, 'kind' | 'presentation'>,
  action: AnswerAction,
): AnswerRejectReason | null {
  if (interaction.kind === 'choice') {
    return action === 'allow' ? 'unsupported-by-host' : null
  }
  if (action === 'choose') return 'unsupported-by-host'
  if (action === 'shelve' && interaction.presentation === 'terminal') {
    return 'unsupported-by-host'
  }
  return null
}
