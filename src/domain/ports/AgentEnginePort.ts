import type { CompressMode, RunSnapshot, SendMessageOptions } from './engine'
import type { Message, Session } from '@/types'

export interface AgentEnginePort {
  /**
   * 发送消息并获取回复
   */
  sendMessage(options: SendMessageOptions): Promise<void>
  /**
   * 从停止点重新裁决（自动继续设置改动后的自动续跑，见 `AgentEngine::retry_from_stop_point`）。
   *
   * 准入（「上一轮停在停止点」+ 开关 + 不忙）全在引擎侧现判：返回 `false` = 没重判（没花钱），
   * 调用方应静默摆下（不走正常轮次收尾 —— 那会弹「AI 回复完成」通知）。
   */
  retryFromStopPoint(options: SendMessageOptions): Promise<boolean>
  /**
   * 获取当前会话的运行快照
   * @param sessionId
   * @returns 无快照时为 null（快照只存引擎内存，完成/取消/刷新后即失效）
   */
  getRunSnapshot(sessionId: string): Promise<RunSnapshot | null>
  clearRunSnapshot(sessionId: string): Promise<void>
  cancel(sessionId: string): Promise<void>
  /**
   * 取消正在进行的上下文压缩（没有则 no-op）。
   *
   * 压缩是旁路能力、没有 run，故不与 `cancel` 共用：`cancel` 摘的是 run 的令牌，
   * 对压缩无效（Rust 侧两张表，见 `AgentEngine::begin_compress`）。
   */
  cancelCompress(sessionId: string): Promise<void>
  compressContext(
    session: Session,
    allMessages: Message[],
    mode?: CompressMode,
    /** 自动压缩的阈值线（token）；不传 = 手动压缩，不做「值不值得压」预判 */
    thresholdTokens?: number,
  ): Promise<{ summary?: string; messages: Message[] }>
  /**
   * 生成会话标题（基于对话内容，供 AI 自动命名）
   * @param session 会话
   * @param messages 当前消息列表
   * @returns 标题文本（已清洗/截断，最长 30 字符）
   */
  generateTitle(session: Session, messages: Message[]): Promise<string>
}
