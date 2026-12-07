// `choose` 的应答载荷组装 —— 用 `domain/answer.ts` 的 `normalizeChoiceAnswer`，**不自己拼**。
//
// 为什么不自己拼：电脑侧最终要把它变成给引擎的 `ToolResult`（含 `uiData`），
// 两端各拼一份必然漂移；漂移的表现是「AI 收到了内容，但桌面消息渲染不出来」这种
// 看不出错在谁的故障。那份实现是唯一一份，这里只做「给 UI 用的一层壳」。

import { normalizeChoiceAnswer } from './answer'

export interface ChoiceValue {
  selected: string[]
  customReply: string
}

/**
 * 组一次 `AnswerParams.value`。返回 `null` = 空回执（调用方据此报 `invalid-value`，
 * 且**不要发 RPC** —— 给引擎发空回执会让 AI 无从判断用户选了什么）。
 *
 * 顺带的规范化：两端空白被去掉、非字符串被丢弃（共享包的宽容解析）。
 */
export function choiceValue(selected: readonly string[], customReply: string): ChoiceValue | null {
  const normalized = normalizeChoiceAnswer({ selected: [...selected], customReply })
  return normalized ? normalized.uiData : null
}
