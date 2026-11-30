/**
 * 可惰性求值的文本：静态字符串，或「序列化给 LLM 前才调用」的函数。
 * 注册用 ToolDefinition 允许惰性函数；对外的 ResolvedToolDefinition 已求值为纯字符串。
 */
export type ResolvableString = string | (() => string)

/** 泛型工具定义：D 为描述字段类型（静态字符串或惰性字符串）。 */
export interface ToolDefinitionLike<D> {
  name: string
  /** UI 文案（i18n）。机制 C 下不进契约，由注册时的 label 提供 */
  label?: string
  /**
   * 定义来源：`mcp` = 运行期动态定义（由 Rust 执行，前端**没有**执行器）。
   *
   * ⚠️ 判断「是不是 MCP 工具」只能看这里：工具名已不带 `mcp__` 前缀（名字就是服务器自己的工具名），
   * 前缀那套只剩旧数据识别。
   */
  origin?: 'mcp'
  /** 所属 MCP 服务器名（仅 `origin === 'mcp'`；编辑器分组 / 说明书折算用） */
  mcpServer?: string
  description: D
  parameters: {
    type: 'object'
    properties: Record<string, ToolParameterPropertyLike<D>>
    required: string[]
    oneOf?: Array<{ required: string[] }>
  }
}
/** 泛型参数属性：description 可为静态或惰性字符串。 */
export interface ToolParameterPropertyLike<D> {
  type: string
  description?: D
  enum?: string[]
  default?: any
  [key: string]: any
}

/** 注册用定义（toolRegistry.register 入参）：description 可为惰性函数。 */
export type ToolDefinition = ToolDefinitionLike<ResolvableString>
/** 对外定义（get/listDefinitions/listAll 返回值）：description 保证已解析为纯字符串。 */
export type ResolvedToolDefinition = ToolDefinitionLike<string>

/** 注册用参数属性。 */
export type ToolParameterProperty = ToolParameterPropertyLike<ResolvableString>
/** 对外参数属性：description 保证为字符串。 */
export type ResolvedToolParameterProperty = ToolParameterPropertyLike<string>

/**
 * 一次工具调用的应答（引擎 ↔ 工具层）。三种归宿：纯文本、需要用户交互、结构化结果。
 *
 * 执行全部在 Rust 侧（`agent/native_tools/*`），前端只有「用户交互」这一条回路 —— 用户的回答
 * （`user_choice` / 授权）也是以这个形状回到引擎。故 `ToolResult.content` 的消费方是引擎与消息流，
 * 不是某个执行器。
 */
export type ToolExecutorResponse = string | UserInteractionRequired | ToolResult
export interface ToolResult {
  /** 模型侧文本（固定英文，与 Rust 同形） */
  content: string
  /** 界面侧结构化数据（语言无关；成功与失败同一套语义） */
  uiData?: Record<string, any>
}

export class UserInteractionRequired {
  interactionType: string
  interactionData: Record<string, any>

  constructor(type: string, data: Record<string, any>) {
    this.interactionType = type
    this.interactionData = data
  }
}

/**
 * 工具级失败（模型侧 `message` 固定英文，与 Rust 同形）。
 *
 * `uiData` 是与成功结果同一套语义的结构化字段：模型看英文 `message`，UI 按界面语言重建文案。
 * 单独一个类型是因为引擎/桥靠「是不是 `Error` 实例」判定失败，裸 `Error` 带不了结构化字段。
 */
export class ToolError extends Error {
  uiData?: Record<string, any>

  constructor(message: string, uiData?: Record<string, any>) {
    super(message)
    this.name = 'ToolError'
    this.uiData = uiData
  }
}
