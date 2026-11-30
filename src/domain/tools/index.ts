/**
 * Tool 注册中心 —— 「工具定义」与「UI 文案」的汇合点。
 *
 * - 定义不在前端编写：来自权威源（Rust `agent/tool_defs/definitions.json`），经
 *   `ToolDefinitionsLoader` 注入；本注册中心只说存 **UI 文案**；
 * - `listDefinitions()` 返回「契约 + label」，顺序以契约为准；
 * - **执行器不在前端**：39 个工具全部是 Rust 原生实现（`agent/native_tools/*`），
 *   `agent:tool-request` 桥已于 2026-10 移除。这里不再有「契约 ∩ 执行器」这一步 ——
 *   以前那份交集只会遮住「契约新增了工具但没实现」的问题，现在这条守卫在 Rust 侧
 *   （`native_tools::is_native_tool` 与 `tool_defs` 的契约测试）；
 * - 所有读取接口都是异步的（首次读取时才载入定义）。
 */
import { ToolRegistry } from '../ports/ToolRegistry'
import type { ResolvedToolDefinition } from './types'
import type { ToolDefinitionsLoader } from './definitions'

export { filterAllowedToolDefs } from './allowed'

// ==================== 定义加载器（组合根注入） ====================

let definitionsLoader: ToolDefinitionsLoader | null = null

/** 注入定义加载器（组合根启动时接上；测试可注入假数据）。换加载器会清掉定义缓存。 */
export function setToolDefinitionsLoader(
  loader: ToolDefinitionsLoader | null,
): void {
  definitionsLoader = loader
  toolRegistry.invalidateDefinitions()
}

// ==================== 注册中心 ====================

export class ToolRegistryImpl implements ToolRegistry {
  /** UI 文案表：定义里没有 label（Rust 不翻译），只有这里能补 */
  private labels: Map<string, () => string> = new Map()
  /** 权威定义缓存（已按平台选好） */
  private definitions: ResolvedToolDefinition[] | null = null
  /** 进行中的载入（并发去重，避免同时发起多次 IPC / 解析） */
  private loading: Promise<void> | null = null

  /** 载入权威定义（幂等）。启动时预热可让失败早暴露 */
  async init(): Promise<void> {
    await this.ensureDefinitions()
  }

  /** 丢弃定义缓存（下次读取会重新载入） */
  invalidateDefinitions(): void {
    this.definitions = null
    this.loading = null
  }

  private async ensureDefinitions(): Promise<ResolvedToolDefinition[]> {
    if (this.definitions) return this.definitions
    if (!this.loading) {
      if (!definitionsLoader) {
        throw new Error(
          '工具定义加载器未注入：启动时请调用 setToolDefinitionsLoader(loadToolDefinitions)',
        )
      }
      this.loading = definitionsLoader()
        .then((defs) => {
          this.definitions = defs
        })
        .finally(() => {
          this.loading = null
        })
    }
    await this.loading
    return this.definitions ?? []
  }

  /** 注册 UI 文案（惰性：切语言后卡片标题跟着变） */
  registerLabel(name: string, label: () => string): void {
    this.labels.set(name, label)
  }

  /** 注销 UI 文案（分类目录整体下线时用；未注册也无事发生） */
  unregisterLabel(name: string): boolean {
    return this.labels.delete(name)
  }

  /** 清空所有 label（含定义缓存） */
  async clear(): Promise<void> {
    this.labels.clear()
    this.invalidateDefinitions()
  }

  /** 契约全量（顺序以契约为准），label 用注册的 i18n 文案补齐 */
  async listDefinitions(): Promise<ResolvedToolDefinition[]> {
    const defs = await this.ensureDefinitions()
    return defs.map((def) => this.withLabel(def))
  }

  /** 只补 UI 文案，其余字段原样使用契约（契约里没有 label） */
  private withLabel(def: ResolvedToolDefinition): ResolvedToolDefinition {
    const label = this.labels.get(def.name)
    return label ? { ...def, label: label() } : def
  }
}

/** 全局 tool 注册中心 */
export const toolRegistry = new ToolRegistryImpl()
