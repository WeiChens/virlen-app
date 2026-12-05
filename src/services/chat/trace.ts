/** 埋点链路上下文（§5.4 / §5.5）：flow 开启/回收，event-handler 读取/更新，共享同一张表。 */

/** 当前活跃请求的链路上下文 */
const activeTraces = new Map<
  string,
  {
    traceId: string
    startTime: number
    firstTokenSeen: boolean
    /** 本轮是否发生过错误（供 engine.finish / chat.stream.end 推导 status） */
    errored: boolean
    /**
     * 本轮是否被用户手动停止。
     *
     * ⚠️ 与 `errored` 分开记：取消**不是失败**（不写错误条、托盘不报 error），但也不算
     * 「正常跑完」—— 自动压缩必须能把它和「跑完了」区分开。
     */
    cancelled: boolean
    /** 本轮 LLM 轮次计数（assistant_message_created 次数，供 engine.finish.rounds） */
    rounds: number
    /** 本轮去重后的工具调用 ID 集合（供 engine.finish.tool_calls_total） */
    toolCallIds: Set<string>
  }
>()

/** 标记本轮链路发生过错误 */
function markErrored(sessionId: string): void {
  const tr = activeTraces.get(sessionId)
  if (tr) tr.errored = true
}

/** 标记本轮被用户手动停止 */
function markCancelled(sessionId: string): void {
  const tr = activeTraces.get(sessionId)
  if (tr) tr.cancelled = true
}

export { activeTraces, markErrored, markCancelled }
