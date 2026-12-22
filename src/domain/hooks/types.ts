/**
 * Hook 插件的数据契约 —— 与 Rust `virlen_core::hooks` 逐字同形。
 *
 * ⚠️ 字段名不许改：`HookManifest` 在 Rust 侧是 `serde(rename_all = "camelCase")`，
 * 这里换一个名字（哪怕只是 `timeout` vs `timeoutMs`）就会变成「配置存进去、引擎读不出来」的静默失效。
 */

/** 全部挂载点（Rust `KNOWN_HOOKS`）。新增挂载点必须两边同时登记 */
/** 请求发送前（对话 / 压缩 / 标题共用，靠 `kind` 区分） */
export const HOOK_REQUEST_BEFORE = 'request.before'
/** 发请求前，**只处理最新一条**消息 */
export const HOOK_MESSAGE_BEFORE = 'message.before'
/** 工具执行前（可改参数 / 拦下这次调用） */
export const HOOK_TOOL_BEFORE = 'tool.before'
/** 工具执行后（可改结果文本） */
export const HOOK_TOOL_AFTER = 'tool.after'
/** 模型回复完成后（可改最终文本） */
export const HOOK_RESPONSE_AFTER = 'response.after'
/** 一轮对话开始前（可拦截 / 追加本轮系统提示词） */
export const HOOK_SESSION_BEFORE = 'session.before'

/**
 * 挂载点 → 脚本入口函数（与 Rust `config::entry_function` 逐字同形）。
 *
 * ⚠️ 这只是一份方便前端做模板 / 文案的**只读**映射：真正的可选列表由 `cmd_hooks_list` 下发，
 * 界面不靠它校验（否则新增挂载点必漏一边）。
 */
export const HOOK_ENTRIES: Record<string, string> = {
  [HOOK_REQUEST_BEFORE]: 'onRequest',
  [HOOK_MESSAGE_BEFORE]: 'onMessage',
  [HOOK_TOOL_BEFORE]: 'onToolBefore',
  [HOOK_TOOL_AFTER]: 'onToolAfter',
  [HOOK_RESPONSE_AFTER]: 'onResponse',
  [HOOK_SESSION_BEFORE]: 'onSession',
}

/**
 * 这次调用是哪个场景（快照里的 `kind`）。
 *
 * `chat` / `compress` / `title` / `adjudicate` 只出现在 `request.before`；`tool` 与 `session` 是各自挂载点专用。
 */
export type HookKind = 'chat' | 'compress' | 'title' | 'adjudicate' | 'tool' | 'session'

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

/** `message.before` 的返回值（见 Rust `outcome.rs::MessagePatch`） */
export interface MessageHookPatch {
  /** 拦截本次请求 */
  block?: boolean | string
  reason?: string
  /** 替换**这一条**消息的文本 */
  text?: string
}

/** `tool.before` / `tool.after` 的返回值（见 Rust `outcome.rs::ToolPatch`） */
export interface ToolHookPatch {
  /** 只有 `tool.before` 生效：拦下这次调用（工具不会执行） */
  block?: boolean | string
  reason?: string
  /** `tool.before`：替换工具参数（必须是 JSON 对象） */
  args?: Record<string, unknown>
  /** `tool.after`：替换结果文本（结果过长被截断时忽略） */
  result?: string
}

/** `response.after` 的返回值（见 Rust `outcome.rs::ResponsePatch`） */
export interface ResponseHookPatch {
  /** 替换本轮最终回复的文本 */
  text?: string
}

/** `session.before` 的返回值（见 Rust `outcome.rs::SessionPatch`） */
export interface SessionHookPatch {
  block?: boolean | string
  reason?: string
  /** 追加到**本轮**系统提示词末尾（不写库） */
  systemPromptAppend?: string
}

/** 一个插件（一份清单 + 一个脚本文件） */
export interface HookManifest {
  /** 稳定标识，**同时是脚本文件名**（`[A-Za-z0-9_-]{1,64}`） */
  id: string
  /** 展示名（空则退回 id） */
  name: string
  /** 一句话介绍（列表页展示；引擎不读，纯展示字段，空串表示没填） */
  description: string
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
  /** 会写入的位置（`.ts`） */
  path: string
  exists: boolean
  content: string
  /**
   * 正文来自旧版的 `<id>.js`（升级前的插件）。
   *
   * 界面据此提示「保存后会写到 `.ts`」—— 否则用户会发现自己的文件莫名换了前缀。
   */
  legacy?: boolean
}

/** 一条**编译**诊断（Rust 侧 oxc 给的，行列都是 1 基） */
export interface HookScriptDiagnostic {
  line: number
  column: number
  message: string
}

/** `cmd_hooks_write_script` 的返回 */
export interface HookScriptWriteResult {
  /** 写成功了（= 编译通过 + 落盘成功） */
  ok: boolean
  saved: boolean
  /** 写入位置（`ok=false` 时是「本该写到哪里」） */
  path: string
  /** 编译不过时的整体文案（已含「第 N 行第 M 列」） */
  error?: string
  diagnostics: HookScriptDiagnostic[]
}

/** `cmd_hooks_check_script` 的返回（只校验，不落盘） */
export interface HookScriptCheckResult {
  ok: boolean
  diagnostics: HookScriptDiagnostic[]
  /** 编译出来的 JS 字节数（给「脚本有多大」一个概念，0 = 编译失败） */
  jsBytes: number
}

/** 新插件的空白清单 */
export function emptyManifest(limits?: HookLimits): HookManifest {
  return {
    id: '',
    name: '',
    description: '',
    enabled: false,
    hooks: [HOOK_REQUEST_BEFORE],
    timeoutMs: limits?.defaultTimeoutMs ?? 200,
    onError: 'continue',
  }
}
