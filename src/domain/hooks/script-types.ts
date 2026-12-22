/**
 * Hook 脚本的**类型声明**（作为 extra lib 注入 Monaco 的 TS 语言服务，编辑器据此报红线）。
 *
 * 这是「强类型」的唯一落点：Rust 侧的 oxc 只剥类型、不做类型检查（见 `hooks/ts.rs`），
 * 所以脚本的类型错误**只能**在编辑器里被发现 —— 声明写错一处，用户就会照着错误的形状写代码。
 *
 * 三处必须逐字同形（改一边就得改这里）：
 * 1. 快照字段 → Rust `hooks/input.rs`；
 * 2. 返回值补丁 → Rust `hooks/outcome.rs`；
 * 3. 原生接口 → Rust `hooks/native.rs` 的 `js_prelude()`；入口函数名 → `hooks/config.rs`。
 *    `src/tests/ui/hook-script-types.test.ts` 会盯住「六个入口 + 原生接口」不能漏。
 *
 * ⚠️ 它是一段**字符串**而不是磁盘上的 `.d.ts`：真放一个 `.d.ts` 到 src 下，tsconfig 会把它算进
 *    本项目编译，`declare const virlen` 这类全局声明会污染整个前端代码（virlen 在那边并不存在）。
 *    以字符串形式存着，只有 Monaco 拿得到它。
 *
 * ⚠️ **不要在这里声明 `console` / `fetch` / `setTimeout`**：Monaco 的 TS 语言服务默认加载
 *    `lib.esXXXX.full.d.ts`，里面已经带了完整的 DOM 声明 —— 再声明一次就是 `Duplicate identifier`。
 *    代价是 DOM 的那些 API（`document` / `window` / `setTimeout`）在类型上「存在」但运行时没有：
 *    这一点只能靠文档与提示说清楚（见编辑器下方那句 hint）。
 */

/** 注入到 Monaco 的文件名（`.d.ts` 结尾且无 import/export = 全局声明） */
export const HOOK_SCRIPT_DTS_FILE = 'file:///virlen-hooks.d.ts'

/** 类型声明正文（纯文本，`String.raw` 保住反斜杠与花括号原名） */
export const HOOK_SCRIPT_DTS = String.raw`/**
 * Virlen Hook 脚本的 API 声明（编辑器注入，运行时不执行这段）。
 *
 * 运行环境是进程内的 QuickJS（不是浏览器、不是 Node）：
 * - 有：标准 ES 内建（JSON / RegExp / Map / Promise …）、下面声明的 virlen.*、console.*
 * - 没有：require / process / fs / setTimeout / document / window
 *   （⚠️ 类型里那些 DOM 名字是 Monaco 默认 lib 带的，运行时并不存在）
 */

// ── 调用场景 ────────────────────────────────────────────────────────────────

/** chat / compress / title / adjudicate 只出现在 request.before；tool / session 是各自挂载点专用。 */
type HookKind = 'chat' | 'compress' | 'title' | 'adjudicate' | 'tool' | 'session'

/** 供应商只读事实（刻意不含 apiKey）。 */
interface HookProviderFacts {
  /** 接口协议：openai / anthropic / responses / gemini */
  providerType: string
  /** API 地址（按内网网关分流时用它） */
  baseUrl: string
  /** 供应商展示名 */
  name: string
  /** 供应商配置 id（同一协议配了多份时用它区分） */
  providerId: string
}

/** 六个挂载点共有的事实。 */
interface HookFacts {
  /** 挂载点名，如 'request.before' */
  hook: string
  kind: HookKind
  sessionId: string
  /** 本次使用的模型名 */
  model: string
  /** 轮次序号；只有 request.before 的 chat 场景是真实对话轮次，session.before 恒为 0 */
  round: number
  provider: HookProviderFacts
}

// ── 入参快照（与 Rust hooks/input.rs 同形）─────────────────────────────────

/** request.before 的入参（⚠️ 没有 messages：整份历史不进来） */
interface HookRequestInput extends HookFacts {
  /** 当前系统提示词；title 场景恒为 null */
  systemPrompt: string | null
  /** 已经注入的额外请求头（多个插件串联时后面的能看到前面加的） */
  headers: Record<string, string>
  /** 消息条数（只有条数，没有正文） */
  messageCount: number
  /** 本次可用的工具名（只有名字，不能改 schema） */
  tools: string[]
}

/** message.before 的入参：只给**最新一条**消息 */
interface HookMessageInput extends HookFacts {
  messageCount: number
  message: {
    id: string
    /** 'user' | 'assistant' | 'tool' | 'system' */
    role: string
    /** 这条消息在本次请求里的下标（0 基） */
    index: number
    /** 纯文本内容（含图片的块数组不会触发本挂载点） */
    text: string
    toolCallId: string | null
  }
}

/** tool.before / tool.after 的入参 */
interface HookToolInput extends HookFacts {
  tool: {
    /** 工具名，如 read_file / execute_command */
    name: string
    callId: string
    /** 工具参数（与工具 schema 同形）；参数过大时为 null */
    args: Record<string, unknown> | null
    /** 参数过大（如 write_file 的正文）时为 true，此时 args 为 null */
    argsOmitted: boolean
    /** 结果文本（仅 tool.after） */
    result: string
    /** 结果的真实字符数（truncated 为 true 时它比 result 长） */
    resultChars: number
    /** 结果过长、只给了开头时为 true（此时改写会被忽略） */
    truncated: boolean
    /** 这次工具调用是否失败（仅 tool.after） */
    isError: boolean
  }
}

/** response.after 的入参 */
interface HookResponseInput extends HookFacts {
  response: {
    /** 本轮回复正文（纯文本，不含工具调用） */
    text: string
    /** 本轮发了多少个工具调用（0 = 纯文本回答） */
    toolCallCount: number
    /** token 用量（provider 回报时才有） */
    usage: {
      promptTokens: number
      completionTokens: number
      totalTokens: number
    } | null
  }
}

/** session.before 的入参 */
interface HookSessionInput extends HookFacts {
  messageCount: number
  /** 会话标题（通常异步生成，可能为空串） */
  title: string
  /** 这个会话还没有任何消息（第一轮） */
  isNewSession: boolean
  /** 会话当前的系统提示词（追加用 systemPromptAppend） */
  systemPrompt: string
}

// ── 返回值补丁（与 Rust hooks/outcome.rs 同形）─────────────────────────────

interface HookBlockPatch {
  /** 拦下这次请求 / 这次工具调用；也可以直接写原因字符串 */
  block?: boolean | string
  /** 仅与 block 搭配；省略时用默认文案 */
  reason?: string
}

/** request.before 的返回值 */
interface HookRequestPatch extends HookBlockPatch {
  /** 合并进本次请求的请求头（鉴权类头会被引擎拒绝） */
  headers?: Record<string, string>
  /** 替换本次请求的系统提示词（不写库） */
  systemPrompt?: string
}

/** message.before 的返回值 */
interface HookMessagePatch extends HookBlockPatch {
  /** 替换这一条消息的文本（界面与库里仍是原文） */
  text?: string
}

/** tool.before / tool.after 的返回值 */
interface HookToolPatch extends HookBlockPatch {
  /** tool.before：替换工具参数（必须是对象，与工具 schema 同形） */
  args?: Record<string, unknown>
  /** tool.after：替换结果文本（结果被截断时忽略） */
  result?: string
}

/** response.after 的返回值（这个点没有拦截语义） */
interface HookResponsePatch {
  /** 替换本轮最终回复的文本 */
  text?: string
}

/** session.before 的返回值 */
interface HookSessionPatch extends HookBlockPatch {
  /** 追加到本轮系统提示词末尾（不覆盖原文，也不写库） */
  systemPromptAppend?: string
}

/** 入口函数可以返回补丁、null / undefined（什么都不改），或它们的 Promise（脚本可写 async）。 */
type HookResult<P> = P | null | void | Promise<P | null | void>

type HookEntry<I, P> = (input: I) => HookResult<P>

// ── 原生接口（Rust 实现，见 hooks/native.rs）────────────────────────────────

interface VirlenFetchInit {
  /** GET / POST / PUT / PATCH / DELETE / HEAD，默认 GET */
  method?: string
  headers?: Record<string, string>
  body?: string
}

/**
 * 一次 HTTP 响应。
 *
 * ⚠️ 它**不是**浏览器的 Response：headers 是普通对象（不是 Headers），json() 是同步的。
 *    想拿字段直接 res.headers['content-type']；想解 JSON 直接 res.json()（不用 await）。
 */
interface VirlenFetchResponse {
  /** status 在 200–299 */
  ok: boolean
  status: number
  headers: Record<string, string>
  /** 响应正文（超过 256 KB 会被截断） */
  body: string
  /** 正文被截断过 */
  truncated: boolean
  /** 把 body 当成 JSON 解（解析失败会抛异常） */
  json<T = unknown>(): T
}

interface VirlenApi {
  /** 十六进制摘要。algo 认 sha256 / sha512，其它值按 sha256 处理。 */
  hash(value: unknown, algo?: 'sha256' | 'sha512'): string
  base64: {
    /** UTF-8 文本 → Base64 */
    encode(value: unknown): string
    /** Base64 → UTF-8 文本（不是合法 Base64 会抛异常） */
    decode(text: string): string
  }
  /** 随机 UUID v4 */
  uuid(): string
  /** 当前 UTC 时间，RFC3339（如 2026-12-03T08:15:30.123Z） */
  now(): string
  /** 当前时间戳（毫秒） */
  timestampMs(): number
  /**
   * 读**插件目录里**的文本文件（相对路径，单文件 ≤ 512 KB）。
   *
   * 越界（../ 、绝对路径、指向目录外的符号链接）会抛异常。
   * 适合放屏蔽词 / 词典：别把几百 KB 的名单塞进脚本正文。
   */
  readText(path: string): string
  /**
   * 发一次 HTTP 请求（只认 http / https）。
   *
   * 同步完成的 Promise：const res = await virlen.fetch(url) 在脚本里是合法的。
   * 网络错误 / 超时会**抛异常**（可以用 try/catch 兜住）；超时上限由插件的 timeoutMs 决定。
   */
  fetch(url: string, init?: VirlenFetchInit): Promise<VirlenFetchResponse>
  /** 写一条日志（与 console.log 等价，会出现在插件出错时的提示里） */
  log(...args: unknown[]): void
  warn(...args: unknown[]): void
  error(...args: unknown[]): void
  info(...args: unknown[]): void
}

declare const virlen: VirlenApi

// ── 入口函数：**故意不在这里 declare** ────────────────────────────────────
//
// 入口函数名由 Rust hooks/config.rs 登记（onRequest / onMessage / onToolBefore /
// onToolAfter / onResponse / onSession），但声明它们会适得其反：
// * TS 会把 declare function onRequest(...) 当成一个**重载**，而实现侧不写返回类型时
//   它**不会**校验返回值形状（实测：return { ok: 'yes' } 不报错）；
// * 全局声明 + Monaco 的「一个 TS 程序管所有模型」= 两个脚本模型同时存在时，
//   onRequest 会变成重复标识符。
//
// 所以请照模板把**参数与返回值都写全**（补全插入的 snippet 已经写好了）：
//
//   function onRequest(req: HookRequestInput): HookResult<HookRequestPatch> { … }
//
// 写了返回类型，TS 才会真的管返回值：多一个引擎不认的字段、少一个必填字段、类型不对，都标红。
`
