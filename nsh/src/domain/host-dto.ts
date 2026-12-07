// 本机模式的数据形状 —— **协议 DTO 的本端副本**。
//
// 来源：`virlen-remote` 0.8.0 的 `protocol/api.ts` / `message-actions.ts` / `message-files.ts`
// （客端移除后那份 vendored 层不再存在，这里保留本端真正用到的字段；**拷贝即分叉**：
// 上游改了字段需要手工对一次，不要指望有同步脚本）。
//
// 为什么不直接改用 host.rs 的 Rust 类型：引擎回的 `EngineMessage`（`host-messages.ts`）
// 是**落库形态**（content 是 parts[]、没有工具名），界面要的是展示形态；投影这一步必须留在本端。
//
// ⚠️ 字段语义以桌面端 / 上游协议为准，改这里的注释前先核一次上游：这几个 DTO 是
// 「同一条消息在三个客户端的同一个名字」，含义漂移会让某端的渲染静默错位。

/** 授权分级：`high` 时先展开原文 + 勾选确认，并在应答时带 `confirmed:true`。 */
export type ApprovalTier = 'low' | 'high'

/** 侧栏一条会话（白名单投影：不含 `systemPrompt` / `params` / `allowedTools`）。 */
export interface SessionSummaryDTO {
  id: string
  title: string
  updatedAt: number
  /** 该会话是否正在跑一轮。 */
  working?: boolean
  pinned?: boolean
  agentId?: string
  agentName?: string
  /** 归一化绝对路径（`/` 分隔）。 */
  workspace?: string
  providerConfigId?: string
  providerName?: string
  modelId?: string
}

/** 一条被引用消息的快照（原消息被删 / 被压缩后引文仍然完整）。 */
export interface MessageQuote {
  messageId: string
  role: 'user' | 'assistant'
  text: string
}

/** 一条文件引用（存路径，不是快照：AI 读的那一刻磁盘上是什么就是什么）。 */
export interface MessageFileRef {
  /** 绝对路径（分隔符统一 `/`）。 */
  path: string
  name: string
  isDir?: boolean
  size?: number
}

/** 一条消息的展示投影。 */
export interface MessageDTO {
  id: string
  role: 'user' | 'assistant' | 'tool' | 'system'
  /** 纯文本投影；空串 = 无正文。 */
  text: string
  createdAt: number
  /** `omitted` = 正文按链路档位没下发（不是「没有输出」）。 */
  detail?: 'omitted'
  /** 工具名（仅 `role:'tool'`；取不到就只显示「工具」）。 */
  toolName?: string
  /** 工具入参一行摘要（折叠态）。 */
  toolArgs?: string
  /** 工具入参全文（展开态才渲染；超长走中间省略）。 */
  toolArgsFull?: string
  /** 这一步是否失败（**不用正文反推**）。 */
  isError?: boolean
  /** 详细内容被延后（立刻会补上，与 `detail:'omitted'` 不同义）。 */
  deferred?: boolean
  quotes?: MessageQuote[]
  files?: MessageFileRef[]
}

/** 运行态（电脑侧权威）。 */
export interface RuntimeDTO {
  working: boolean
  paused?: boolean
  error?: string
  compacting?: boolean
  /** 正在累积参数的工具（只有名字与已累积字符数，**不含参数内容**）。 */
  toolProgress?: { name: string; chars: number } | null
  /** 已开始执行、结果还没回来的工具调用。 */
  runningTools?: RunningToolDTO[]
}

/** `RuntimeDTO.runningTools` 的一条。 */
export interface RunningToolDTO {
  /** 与结果消息的 `toolCallId` 同一个 id（按 id 对齐，不按顺序）。 */
  toolCallId: string
  name: string
  /** 入参一行摘要（与 `MessageDTO.toolArgs` 同一口径）。 */
  args?: string
}

/** 一次待应答交互的完整投影（`interactionId` 是应答时的唯一权威标识）。 */
export interface InteractionDTO {
  interactionId: string
  /** 归属会话；空串 = 会话未知（终端内确认 → 全局卡片）。 */
  sessionId: string
  toolCallId?: string
  kind: 'choice' | 'authorization'
  createdAt: number
  tier: ApprovalTier
  // kind='choice'
  question?: string
  options?: string[]
  multi?: boolean
  // kind='authorization'
  permName?: string
  title?: string
  subTitle?: string
  desc?: string
  command?: string
  hint?: string
  risk?: string
  sandboxBypass?: boolean
  /** `terminal` = 终端内确认：只能原样放行或拒绝，没有编辑余地。 */
  presentation?: 'modal' | 'terminal'
}

/** 一次交互的终态。 */
export type InteractionOutcome = 'allow' | 'deny' | 'shelve' | 'expired'

/** 四种应答动作。 */
export type AnswerAction = 'allow' | 'deny' | 'shelve' | 'choose'

/** 应答被拒的原因（UI 据此提示，不弹错误框）。 */
export type AnswerRejectReason =
  | 'not-found'
  | 'already-settled'
  | 'confirm-required'
  | 'invalid-value'
  | 'unsupported-by-host'
