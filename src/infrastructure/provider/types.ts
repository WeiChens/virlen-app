import { ToolDefinition } from '@/domain/tools/types'
import { Message, ProviderConfig, StreamCallback, ProviderType } from '@/types'

/** Provider 接口 — 所有 LLM Provider 需要实现此接口 */
export interface IProvider {
  /** Provider 名称（当前实现传入的是 provider 配置 id） */
  readonly name: string

  /**
   * Provider 协议类型（openai / anthropic / gemini / responses）。
   *
   * 仅用于用量统计（usage_ledger.provider_type）—— name 存的是配置 id，协议类型才是「这笔钱花在哪种计费口径上」
   * 的必要信息（如 Anthropic 的 cache 计价）。可选：测试里的 mock provider 不需实现。
   */
  readonly providerType?: ProviderType

  /** 获取可用模型列表 */
  listModels(): Promise<string[]>

  /** 发送聊天请求（非流式） */
  chat(request: ChatRequest, signal?: AbortSignal): Promise<Message>

  /** 发送聊天请求（流式，回调方式） */
  chatStream(
    request: ChatRequest,
    callback: StreamCallback,
    signal?: AbortSignal,
  ): Promise<void>

  /** 将内部消息格式转为 provider 专属请求 */
  buildRequest(request: ChatRequest): ChatCompletionRequest | any

  /** 验证 API key */
  validateApiKey(config: ProviderConfig): Promise<boolean>
}
/** 聊天请求 */
export interface ChatRequest {
  model: string
  messages: Message[]
  systemPrompt?: string
  tools?: ToolDefinition[]
  temperature: number
  topP: number
  maxTokens?: number
  stream: boolean
  tool_choice: 'none' | 'auto'
  /** 推理努力程度（如 OpenAI o 系列模型的 reasoning_effort） */
  reasoningEffort?: string
  /**
   * 是否启用思考 / 推理模式（DeepSeek reasoner / OpenAI o / Anthropic extended thinking / Gemini thinking）。
   * 默认 true；false 时在请求中显式禁用，避免 maxTokens 被思考内容消耗殆尽、正文无输出。
   */
  thinking?: boolean
  /** 链路 ID（透传自会话 trace，用于 provider.* / provider.sse.interrupt 埋点关联） */
  traceId?: string
  /**
   * hook 插件（Rust 侧 `request.before`）注入的额外请求头。
   *
   * ⚠️ 合并时**必须**过滤保留头（authorization / x-api-key / cookie / content-type / host /
   * content-length 等），与 Rust 侧 `provider::apply_extra_headers` 同口径 —— 否则插件就能把
   * 用户的 API key 劫持到第三方端点。
   */
  extraHeaders?: Record<string, string>
}
/** Chat 完成请求参数（原始格式） */
export interface ChatCompletionRequest {
  model: string
  messages: {
    role: string
    content: any
    tool_calls?: any[]
    tool_call_id?: string
  }[]
  tools?: any[]
  temperature: number
  top_p: number
  max_tokens: number
  stream: boolean
}
