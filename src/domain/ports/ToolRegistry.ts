import { ResolvedToolDefinition } from '../tools/types'

/**
 * 工具注册中心端口。
 *
 * **定义不在前端编写**：来自权威源 `agent/tool_defs/definitions.json`（经 `ToolDefinitionsLoader` 注入）；
 * 执行全在 Rust 原生实现（`agent/native_tools/*`）。前端只剩一件事要注册：**UI 文案（i18n）** ——
 * 契约里不含 `label`（Rust 不翻译）。所有读取接口都是异步的（首次读取时才载入定义）。
 */
export interface ToolRegistry {
  /** 载入权威定义（幂等）。启动时预热可让失败早暴露；不调用则首次读取时懒加载 */
  init(): Promise<void>

  /**
   * 注册工具名 → UI 文案（i18n）。惰性函数：切换界面语言后卡片标题跟着变
   * （存字符串会把注册那一刻的语言固化下来）。
   */
  registerLabel(name: string, label: () => string): void

  /** 列出可用工具定义（= 契约 + 已注册的 label，顺序以契约为准）。即发给 LLM 的工具列表，也是设置页数据源 */
  listDefinitions(): Promise<ResolvedToolDefinition[]>
}
