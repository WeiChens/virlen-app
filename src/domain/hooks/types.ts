/**
 * Hook 插件的数据契约 —— 与 Rust `virlen_core::hooks` 逐字同形。
 *
 * ⚠️ 字段名不许改：`HookManifest` 在 Rust 侧是 `serde(rename_all = "camelCase")`，
 * 这里换一个名字（哪怕只是 `timeout` vs `timeoutMs`）就会变成「配置存进去、引擎读不出来」的静默失效。
 */

/** v1 唯一的挂载点（Rust `KNOWN_HOOKS`）。新增挂载点必须两边同时登记 */
export const HOOK_REQUEST_BEFORE = 'request.before'

/**
 * 同一个 `request.before` 会被三种调用触发，靠入参里的 `req.kind` 区分。
 *
 * 不读 `kind` 的插件照常生效（向后兼容）；要写「只在真实对话时加头」这类判断时看它。
 */
export type HookKind = 'chat' | 'compress' | 'title'

/**
 * 下发给插件的**供应商只读事实**（与 Rust `hooks::ProviderFacts` 逐字同形）。
 *
 * ⚠️ **没有 `apiKey`，也不该有**：插件拿到密钥就能把它发到任意地方。
 */
export interface HookProviderFacts {
  /** 接口协议：openai / anthropic / responses / gemini */
  providerType: string
  /** API 地址（如 https://api.deepseek.com） */
  baseUrl: string
  /** 供应商展示名（`ProviderConfig.name`） */
  name: string
  /** 配置 id（同一家供应商可能有多份配置） */
  providerId: string
}

/** 插件自身出错时的策略（与引擎语义一致） */
export type HookErrorPolicy = 'continue' | 'block'

/** 一个挂载点 + 它在脚本里的入口函数（由 `cmd_hooks_list` 下发，前端不另维护镜像） */
export interface HookPointInfo {
  /** 挂载点名，如 `request.before` */
  hook: string
  /** 该点调用的脚本入口函数名，如 `onRequest` */
  entry: string
}

/**
 * `request.before` 的返回值契约（与 Rust `hooks/outcome.rs` 逐字同形）。
 *
 * ⚠️ **没有 `messages`**：插件入参也不再带对话历史（整份历史会随上下文线性膨胀，
 * 而本挂载点的职责只是改头 / 改提示词 / 拦截）。返回值里写了 `messages` 会被静默忽略。
 *
 * - `{ block: true, reason?: string }` → 拦截本次请求
 * - `{ headers: { k: v } }`          → 合并进请求头
 * - `{ systemPrompt: string }`        → 替换本次请求的系统提示词（不写库）
 */
export interface RequestHookPatch {
  block?: boolean | string
  reason?: string
  headers?: Record<string, string>
  systemPrompt?: string
}

/** 一个插件（一份清单 + 一个脚本文件） */
export interface HookManifest {
  /** 稳定标识，**同时是脚本文件名**（`[A-Za-z0-9_-]{1,64}`） */
  id: string
  /** 展示名（空则退回 id） */
  name: string
  /** 默认关闭：新插件不会自动挂到每一次请求上 */
  enabled: boolean
  /** 挂载点（至少一个）：同一份脚本可挂在多个点上，各自实现自己的入口函数 */
  hooks: string[]
  /** 单次求值超时（ms） */
  timeoutMs: number
  onError: HookErrorPolicy
}

/** 列表行 = 清单 + 两件界面需要、但不属于配置的事实 */
export interface HookListEntry extends HookManifest {
  /** 校验失败原因（`null` = 合规）。不合法也照列，界面打警告 */
  invalidReason?: string | null
  /** 脚本文件是否已存在 */
  scriptExists: boolean
  scriptPath: string
}

export interface HookLimits {
  minTimeoutMs: number
  maxTimeoutMs: number
  defaultTimeoutMs: number
}

/** `cmd_hooks_list` 的返回 */
export interface HooksListResult {
  hooks: HookListEntry[]
  /** 插件目录绝对路径（界面上告诉用户脚本落在哪，便于纳管 / 手改） */
  dir: string
  knownHooks: HookPointInfo[]
  limits: HookLimits
}

/** `cmd_hooks_read_script` 的返回 */
export interface HookScript {
  path: string
  exists: boolean
  content: string
}

/** 新插件的空白清单 */
export function emptyManifest(limits?: HookLimits): HookManifest {
  return {
    id: '',
    name: '',
    enabled: false,
    hooks: [HOOK_REQUEST_BEFORE],
    timeoutMs: limits?.defaultTimeoutMs ?? 200,
    onError: 'continue',
  }
}
