/**
 * Hook 脚本 API 的**补全表**（给精简版 Monaco 的补全面板喂数据）。
 *
 * 三件事必须一起成立，补全才会出现在编辑器里（缺一条都表现为「按 Ctrl+Space 没反应」）：
 *  ① 本模块在**编辑器实例创建之前**求值（故由 `hook-edit-modal.tsx` 顶层 import，模块加载即注册）；
 *  ② `CodeEditor` 传了 `suggest`（否则 `quickSuggestions` 等选项是关的）；
 *  ③ 补全项与运行时**真源**一致：返回值契约见 Rust `hooks/outcome.rs`，快照字段见 `hooks/input.rs`。
 *     这三处老死不相往来，改一边忘了另一边，用户就会照着补全写出一条「引擎根本不认」的脚本。
 *
 * ⚠️ 一个脚本可以同时实现多个挂载点的入口（`onRequest` / `onMessage` / …）。表里是**并集**：
 * 成员按参数名分组（`req.` / `msg.` / `call.` / `res.` / `sess.`），所以打出 `msg.` 只会看到
 * `message.before` 的入参，不会混进别的点的字段。同一个字段在多个入口上同名同义时，
 * 用一个 `qualifier` 数组列一次（见 `@/monaco/completions`）。
 *
 * 文案走 `t()`，且**现算**（`items` 是函数）：语言切换后不必重新注册 provider。
 *
 * ## 为什么它现在只是「兜底」
 * 脚本语言是 **TypeScript**，编辑器会加载真实的 TS 语言服务（`@/monaco/tsService`）。
 * 语言服务一旦**真的能用**，它的补全（带 `.d.ts` 里的中文 JSDoc、局部变量）比这张手写表更全；
 * 两套同时弹出只会让每个字段出现两次（Monaco **不会**帮你去重）。
 * 所以 `registerCompletions` 传了 `yieldTo: isTsTypeCheckReady`。
 *
 * ⚠️ 但「让位」必须建立在「对方真能给项」上，否则就是用户报过两次的那个事故：
 * 「Ctrl+Space 完全没反应」（没崩、没报错、面板就不出现）。踩过两个坑：
 *  ① 判据曾经是「语言服务模块加载完了」—— 模块加载是同步成功的，worker 却可能永远不回应；
 *  ② 更阴的：monaco 用 `await Promise.all(...)` 聚合**同一组** provider（同为 typescript，score 都是 10），
 *    所以只要 TS 那个 provider 永不 resolve（`$ping` 没有超时，不是 reject），
 *    **本表已经算好的建议也会一起被卡死**，而且控制台一句错都不报。
 *
 * 所以现在两边各承担一半：`tsService` 负责「worker 体检不过就**一个 TS provider 都不注册**」，
 * 本文件负责「体检没过就照常给项」。两边合起来的不变式是：
 * **面板要么拿到 TS 的建议，要么拿到这张表的建议，绝不会两边都空。**
 * （`?hang=1` 预览台可复现：worker 挂死时面板 154ms 就给 10 条。）
 *
 * 排序也在这里给：补全层的 `priority` 越小越靠前，否则 Ctrl+Space 打开的是一屏字母序
 *（`args` / `block` / `headers` 排在最前，入口函数得往下找）。四档：
 * 10–15 入口函数（按挂载点顺序，`onRequest` 最先；纯字母序会把 `onMessage` 顶到第一位）
 * → 20 返回值补丁字段 → 30 只读事实（成员项默认 40）→ 50 环境内建。
 *
 * 成员项用 `qualifier` 声明归属，支持多级路径与后缀匹配（`call.tool.` → `qualifier: 'tool'`）。
 */
import { registerCompletions, type CompletionItemSpec } from '@/monaco/completions'
import { isTsTypeCheckReady } from '@/monaco/tsService'
import { t } from '@/ui/i18n'

/** 注册身份（全局唯一，重复注册会被忽略） */
const COMPLETION_ID = 'hook.script'

/** 脚本语言的 Monaco id：hook 脚本是 **TypeScript**（编译剥类型由 Rust 侧的 oxc 做） */
export const HOOK_SCRIPT_LANGUAGE = 'typescript'

/** 五个入口函数共用的事实字段（参数名不同、语义相同，故一个 qualifier 数组列一次） */
const ALL_PARAMS = ['req', 'msg', 'call', 'res', 'sess']

/** 补全项：入口函数 + 返回值字段 + 各入口的参数快照成员 */
export function hookScriptCompletions(): CompletionItemSpec[] {
  return [
    // ── 入口函数（挂载点 → 函数名，由 Rust `config::entry_function` 登记） ──
    {
      label: 'onRequest',
      kind: 'function',
      priority: 10,
      detail: t('request.before → (req: HookRequestInput) => HookRequestPatch | null'),
      insertText:
        'function onRequest(req: HookRequestInput): HookResult<HookRequestPatch> {\n\t${1:return null}\n}',
      snippet: true,
      documentation: t(
        'request.before 的入口：每次模型请求发出前调用一次（对话 / 压缩上下文 / 生成标题三种场景共用，靠 req.kind 区分）。返回 null 表示这次请求一个字都不改。',
      ),
    },
    {
      label: 'onMessage',
      kind: 'function',
      priority: 11,
      detail: t('message.before → (msg: HookMessageInput) => HookMessagePatch | null'),
      insertText:
        'function onMessage(msg: HookMessageInput): HookResult<HookMessagePatch> {\n\t${1:return null}\n}',
      snippet: true,
      documentation: t(
        'message.before 的入口：只拿到**最新一条**消息（msg.message），可以改它的文本或拦下这次请求。整份历史不会提供 —— 那是体积与语义都不该走的路。',
      ),
    },
    {
      label: 'onToolBefore',
      kind: 'function',
      priority: 12,
      detail: t('tool.before → (call: HookToolInput) => HookToolPatch | null'),
      insertText:
        'function onToolBefore(call: HookToolInput): HookResult<HookToolPatch> {\n\t${1:return null}\n}',
      snippet: true,
      documentation: t(
        'tool.before 的入口：工具执行前调用。可以改工具参数（call.tool.args）或拦下这次调用（返回 block）—— 拦下后工具根本不会执行。',
      ),
    },
    {
      label: 'onToolAfter',
      kind: 'function',
      priority: 13,
      detail: t('tool.after → (call: HookToolInput) => HookToolPatch | null'),
      insertText:
        'function onToolAfter(call: HookToolInput): HookResult<HookToolPatch> {\n\t${1:return null}\n}',
      snippet: true,
      documentation: t(
        'tool.after 的入口：工具执行后调用，可以改写结果文本（返回 result）。结果超过 32K 字时只给你开头，此时改写会被忽略（避免拿半截替换真结果）。',
      ),
    },
    {
      label: 'onResponse',
      kind: 'function',
      priority: 14,
      detail: t('response.after → (res: HookResponseInput) => HookResponsePatch | null'),
      insertText:
        'function onResponse(res: HookResponseInput): HookResult<HookResponsePatch> {\n\t${1:return null}\n}',
      snippet: true,
      documentation: t(
        'response.after 的入口：本轮模型回复完成后调用，可以改写最终文本（返回 text）。这个点没有拦截语义 —— 回复已经产出，拦断只能变成一条假错误。',
      ),
    },
    {
      label: 'onSession',
      kind: 'function',
      priority: 15,
      detail: t('session.before → (sess: HookSessionInput) => HookSessionPatch | null'),
      insertText:
        'function onSession(sess: HookSessionInput): HookResult<HookSessionPatch> {\n\t${1:return null}\n}',
      snippet: true,
      documentation: t(
        'session.before 的入口：一轮对话开始前调用。可以拦下本次对话，或给本轮追加系统提示词（systemPromptAppend，不写入会话历史）。',
      ),
    },

    // ── 返回值补丁字段（顶层） ──
    {
      label: 'block',
      kind: 'property',
      priority: 20,
      detail: 'true',
      insertText: "block: true,\n\t\treason: '${1:命中屏蔽词}',",
      snippet: true,
      documentation: t(
        '拦截：request.before / message.before / tool.before / session.before 有效（也能直接写 block: "原因"）。response.after 与 tool.after 没有拦截语义，写了不生效。',
      ),
    },
    {
      label: 'reason',
      kind: 'property',
      priority: 20,
      detail: 'string',
      insertText: "reason: '${1:拦截原因}',",
      snippet: true,
      documentation: t('仅与 block 搭配。省略时用默认文案「插件拦截了本次请求」。'),
    },
    {
      label: 'headers',
      kind: 'property',
      priority: 20,
      detail: '{ [name]: value }',
      insertText: "headers: {\n\t\t'${1:X-Name}': '${2:value}',\n\t},",
      snippet: true,
      documentation: t(
        '仅 request.before：合并进本次请求的请求头。鉴权 / 内容协商类头（Authorization、Content-Type 等）会被引擎拒绝，值必须是字符串。',
      ),
    },
    {
      label: 'systemPrompt',
      kind: 'property',
      priority: 20,
      detail: 'string',
      insertText: "systemPrompt: '${1:新的系统提示词}',",
      snippet: true,
      documentation: t('仅 request.before：替换本次请求的系统提示词。只影响这次请求，不写入会话历史。'),
    },
    {
      label: 'systemPromptAppend',
      kind: 'property',
      priority: 20,
      detail: 'string',
      insertText: "systemPromptAppend: '${1:【约定】…}',",
      snippet: true,
      documentation: t(
        '仅 session.before：追加到本轮系统提示词末尾（不覆盖原文，也不写入会话历史）。多个插件各自追加的段会按顺序拼接。',
      ),
    },
    {
      label: 'text',
      kind: 'property',
      priority: 20,
      detail: 'string',
      insertText: "text: '${1:改写后的文本}',",
      snippet: true,
      documentation: t(
        'message.before：替换这一条消息的文本；response.after：替换本轮最终回复。只改发给模型 / 落库的那一份，不会回写会话历史。',
      ),
    },
    {
      label: 'args',
      kind: 'property',
      priority: 20,
      detail: '{ …工具参数 }',
      insertText: 'args: {\n\t\t\t...call.tool.args,\n\t\t\t${1:key}: ${2:value},\n\t\t},',
      snippet: true,
      documentation: t(
        '仅 tool.before：替换工具参数。必须是 JSON 对象（与工具 schema 的 parameters 同形），其它类型会被忽略。',
      ),
    },
    {
      label: 'result',
      kind: 'property',
      priority: 20,
      detail: 'string',
      insertText: "result: '${1:改写后的工具结果}',",
      snippet: true,
      documentation: t('仅 tool.after：替换工具结果文本。结果被截断（truncated = true）时忽略。'),
    },

    // ── 所有入口共有的只读事实 ──
    {
      label: 'hook',
      kind: 'property',
      qualifier: ALL_PARAMS,
      detail: 'string',
      documentation: t(
        '挂载点名：request.before / message.before / tool.before / tool.after / response.after / session.before。',
      ),
      insertText: 'hook',
    },
    {
      label: 'kind',
      kind: 'property',
      qualifier: ALL_PARAMS,
      detail: "'chat' | 'compress' | 'title' | 'adjudicate' | 'tool' | 'session'",
      documentation: t(
        '调用场景。request.before 的四种（chat / compress / title / adjudicate）共用同一个入口函数，不区分就写不出「只在真实对话时加头」这类判断；adjudicate 是裁决器一次性调用（AI 自动回应等）；tool 与 session 是各自挂载点专用。',
      ),
      insertText: 'kind',
    },
    {
      label: 'sessionId',
      kind: 'property',
      qualifier: ALL_PARAMS,
      detail: 'string',
      documentation: t('会话 id。'),
      insertText: 'sessionId',
    },
    {
      label: 'model',
      kind: 'property',
      qualifier: ALL_PARAMS,
      detail: 'string',
      documentation: t('本次使用的模型名。'),
      insertText: 'model',
    },
    {
      label: 'round',
      kind: 'property',
      qualifier: ALL_PARAMS,
      detail: 'number',
      documentation: t(
        '轮次序号。只有 request.before 的 chat 场景是真实对话轮次；压缩 / 标题 / 裁决是内部一次性调用，session.before 恒为 0。',
      ),
      insertText: 'round',
    },
    {
      label: 'provider',
      kind: 'property',
      qualifier: ALL_PARAMS,
      detail: '{ providerType, baseUrl, name, providerId }',
      documentation: t(
        '供应商只读事实。providerType 是接口协议（openai / anthropic / responses / gemini），baseUrl 是 API 地址，name 是供应商名称，providerId 是配置 id。⚠️ 不包含 apiKey。未提供时各项为空串。',
      ),
      insertText: 'provider',
    },

    // ── provider 的成员（只读事实的下一层）──
    // 插件拿不到 apiKey（刻意不给），所以「按域名加头」这类判断只能看 baseUrl / providerType。
    {
      label: 'providerType',
      kind: 'property',
      qualifier: 'provider',
      detail: "'openai' | 'anthropic' | 'responses' | 'gemini'",
      documentation: t(
        '接口协议，不是供应商名字。同一家供应商可能用不同协议（例如走 responses 接口），按协议分支时才用它。',
      ),
      insertText: 'providerType',
    },
    {
      label: 'baseUrl',
      kind: 'property',
      qualifier: 'provider',
      detail: 'string',
      documentation: t('API 地址。按域名 / 内网网关判断只能用它（apiKey 不在快照里）。'),
      insertText: 'baseUrl',
    },
    {
      label: 'name',
      kind: 'property',
      qualifier: 'provider',
      detail: 'string',
      documentation: t('供应商名称（用户在设置里填的显示名，可能重复，不适合当唯一标识）。'),
      insertText: 'name',
    },
    {
      label: 'providerId',
      kind: 'property',
      qualifier: 'provider',
      detail: 'string',
      documentation: t('供应商配置 id。同一协议配了多个供应商时用它区分。'),
      insertText: 'providerId',
    },

    // ── request.before（req） ──
    {
      label: 'systemPrompt',
      kind: 'property',
      qualifier: 'req',
      detail: 'string | null',
      documentation: t('当前系统提示词；本次请求没有系统提示词时为 null（title 场景恒为 null）。'),
      insertText: 'systemPrompt',
    },
    {
      label: 'headers',
      kind: 'property',
      qualifier: 'req',
      detail: '{ [name]: string }',
      documentation: t('已经注入的额外请求头。多个插件串联时，后面的插件能看到前面加的头。'),
      insertText: 'headers',
    },
    {
      label: 'messageCount',
      kind: 'property',
      qualifier: ['req', 'msg', 'sess'],
      detail: 'number',
      documentation: t('消息条数（只有条数，没有正文）。需要按对话长度做判断时用它。'),
      insertText: 'messageCount',
    },
    {
      label: 'tools',
      kind: 'property',
      qualifier: 'req',
      detail: 'string[]',
      documentation: t('本次请求可用的工具名（只有名字，插件不能改工具 schema）。'),
      insertText: 'tools',
    },

    // ── message.before（msg） ──
    {
      label: 'message',
      kind: 'property',
      qualifier: 'msg',
      detail: '{ id, role, index, text, toolCallId }',
      documentation: t('最新那一条消息本身。整份历史不会提供，这里只有这一条。'),
      insertText: 'message',
    },
    {
      label: 'id',
      kind: 'property',
      qualifier: 'message',
      detail: 'string',
      documentation: t('消息 id。'),
      insertText: 'id',
    },
    {
      label: 'role',
      kind: 'property',
      qualifier: 'message',
      detail: "'user' | 'tool' | …",
      documentation: t('消息角色。工具循环里最新一条通常是 tool（工具结果）。'),
      insertText: 'role',
    },
    {
      label: 'index',
      kind: 'property',
      qualifier: 'message',
      detail: 'number',
      documentation: t('这条消息在本次请求里的下标（0 基）。'),
      insertText: 'index',
    },
    {
      label: 'text',
      kind: 'property',
      qualifier: 'message',
      detail: 'string',
      documentation: t('这条消息的纯文本内容（含图片的块数组不会触发本挂载点）。'),
      insertText: 'text',
    },
    {
      label: 'toolCallId',
      kind: 'property',
      qualifier: 'message',
      detail: 'string | null',
      documentation: t('工具结果消息所属的 tool_call id；其它角色为 null。'),
      insertText: 'toolCallId',
    },

    // ── tool.before / tool.after（call） ──
    {
      label: 'tool',
      kind: 'property',
      qualifier: 'call',
      detail: '{ name, callId, args, result, … }',
      documentation: t('被调用的工具：名字、调用 id、参数（tool.after 还带结果）。'),
      insertText: 'tool',
    },
    {
      label: 'name',
      kind: 'property',
      qualifier: 'tool',
      detail: 'string',
      documentation: t('工具名（如 read_file / execute_command）。'),
      insertText: 'name',
    },
    {
      label: 'callId',
      kind: 'property',
      qualifier: 'tool',
      detail: 'string',
      documentation: t('本次工具调用的 id。'),
      insertText: 'callId',
    },
    {
      label: 'args',
      kind: 'property',
      qualifier: 'tool',
      detail: 'object | null',
      documentation: t(
        '工具参数（与工具 schema 同形）。参数体积过大时 args 为 null、argsOmitted 为 true。',
      ),
      insertText: 'args',
    },
    {
      label: 'argsOmitted',
      kind: 'property',
      qualifier: 'tool',
      detail: 'boolean',
      documentation: t('参数过大（如 write_file 的正文）时为 true，此时 args 为 null。'),
      insertText: 'argsOmitted',
    },
    {
      label: 'result',
      kind: 'property',
      qualifier: 'tool',
      detail: 'string',
      documentation: t('工具结果文本（仅 tool.after）。'),
      insertText: 'result',
    },
    {
      label: 'resultChars',
      kind: 'property',
      qualifier: 'tool',
      detail: 'number',
      documentation: t('结果的真实字符数（truncated 为 true 时它比 result 长）。'),
      insertText: 'resultChars',
    },
    {
      label: 'truncated',
      kind: 'property',
      qualifier: 'tool',
      detail: 'boolean',
      documentation: t('结果过长、只给了开头时为 true。此时改写结果会被忽略。'),
      insertText: 'truncated',
    },
    {
      label: 'isError',
      kind: 'property',
      qualifier: 'tool',
      detail: 'boolean',
      documentation: t('这次工具调用是否失败（仅 tool.after）。'),
      insertText: 'isError',
    },

    // ── response.after（res） ──
    {
      label: 'response',
      kind: 'property',
      qualifier: 'res',
      detail: '{ text, toolCallCount, usage }',
      documentation: t('本轮模型回复。'),
      insertText: 'response',
    },

    // ── res.response（response） ──
    {
      label: 'text',
      kind: 'property',
      qualifier: 'response',
      detail: 'string',
      documentation: t(
        '本轮的回复正文（纯文本，不含工具调用）。要改最终回复时读它，返回 `text` 补丁写回。',
      ),
      insertText: 'text',
    },
    {
      label: 'toolCallCount',
      kind: 'property',
      qualifier: 'response',
      detail: 'number',
      documentation: t('本轮发了多少个工具调用（0 = 纯文本回答）。'),
      insertText: 'toolCallCount',
    },
    {
      label: 'usage',
      kind: 'property',
      qualifier: 'response',
      detail: '{ promptTokens, completionTokens, totalTokens } | null',
      documentation: t('本轮 token 用量（provider 回报时才有）。'),
      insertText: 'usage',
    },

    // ── res.response.usage（usage） ──
    {
      label: 'promptTokens',
      kind: 'property',
      qualifier: 'usage',
      detail: 'number',
      documentation: t('输入 token 数。'),
      insertText: 'promptTokens',
    },
    {
      label: 'completionTokens',
      kind: 'property',
      qualifier: 'usage',
      detail: 'number',
      documentation: t('输出 token 数。'),
      insertText: 'completionTokens',
    },
    {
      label: 'totalTokens',
      kind: 'property',
      qualifier: 'usage',
      detail: 'number',
      documentation: t('总 token 数。'),
      insertText: 'totalTokens',
    },

    // ── session.before（sess） ──
    {
      label: 'title',
      kind: 'property',
      qualifier: 'sess',
      detail: 'string',
      documentation: t('会话标题（可能为空串，标题通常是异步生成的）。'),
      insertText: 'title',
    },
    {
      label: 'isNewSession',
      kind: 'property',
      qualifier: 'sess',
      detail: 'boolean',
      documentation: t('这个会话还没有任何消息（第一轮）。常用于「只在新会话注入初始上下文」。'),
      insertText: 'isNewSession',
    },
    {
      label: 'systemPrompt',
      kind: 'property',
      qualifier: 'sess',
      detail: 'string',
      documentation: t('会话当前的系统提示词（追加用 systemPromptAppend，别整体替换）。'),
      insertText: 'systemPrompt',
    },

    // ── 原生接口（Rust 实现，见 Rust `hooks/native.rs`）──
    // 这一组是脚本能拿到的**全部**宿主能力：没有 fs、没有进程、没有定时器。
    {
      label: 'virlen',
      kind: 'property',
      priority: 50,
      detail: '{ hash, base64, uuid, now, readText, fetch, log, … }',
      insertText: 'virlen.',
      documentation: t(
        '由 Rust 注入的原生接口（脚本没有 fs / 进程 / 定时器）。打 `virlen.` 看全部成员；下面每一项都是同步完成的，可以直接 await。',
      ),
    },
    {
      label: 'hash',
      kind: 'function',
      qualifier: 'virlen',
      priority: 50,
      detail: "(value, algo?: 'sha256' | 'sha512') => string",
      insertText: "hash('${1:value}', 'sha256')",
      snippet: true,
      documentation: t('算摘要（十六进制）。默认 sha256，写错算法名也按 sha256 走，不会静默返回空串。'),
    },
    {
      label: 'base64',
      kind: 'property',
      qualifier: 'virlen',
      priority: 50,
      detail: '{ encode(text), decode(text) }',
      insertText: 'base64.',
      documentation: t('文本与 Base64 互转（UTF-8）。解码失败会抛异常。'),
    },
    {
      label: 'encode',
      kind: 'function',
      qualifier: 'virlen.base64',
      priority: 50,
      detail: '(value) => string',
      insertText: 'encode(${1:value})',
      snippet: true,
      documentation: t('UTF-8 文本 → Base64。'),
    },
    {
      label: 'decode',
      kind: 'function',
      qualifier: 'virlen.base64',
      priority: 50,
      detail: '(text) => string',
      insertText: 'decode(${1:text})',
      snippet: true,
      documentation: t('Base64 → UTF-8 文本。不是合法 Base64 时**抛异常**（可以用 try/catch 兜住）。'),
    },
    {
      label: 'uuid',
      kind: 'function',
      qualifier: 'virlen',
      priority: 50,
      detail: '() => string',
      insertText: 'uuid()',
      snippet: true,
      documentation: t('随机 UUID v4（幂等键 / 请求 id）。'),
    },
    {
      label: 'now',
      kind: 'function',
      qualifier: 'virlen',
      priority: 50,
      detail: '() => string',
      insertText: 'now()',
      snippet: true,
      documentation: t('当前 UTC 时间，RFC3339（如 2026-12-03T08:15:30.123Z）。'),
    },
    {
      label: 'timestampMs',
      kind: 'function',
      qualifier: 'virlen',
      priority: 50,
      detail: '() => number',
      insertText: 'timestampMs()',
      snippet: true,
      documentation: t('当前时间戳（毫秒）。'),
    },
    {
      label: 'readText',
      kind: 'function',
      qualifier: 'virlen',
      priority: 50,
      detail: '(path: string) => string',
      insertText: "readText('${1:blocklist.txt}')",
      snippet: true,
      documentation: t(
        '读**插件目录里**的文本文件（相对路径、单文件 ≤ 512KB）。屏蔽词 / 词典放成同目录的 txt，比塞进脚本正文强：越界路径（../、绝对路径、指向目录外的链接）会抛异常。',
      ),
    },
    {
      label: 'fetch',
      kind: 'function',
      qualifier: 'virlen',
      priority: 50,
      detail: '(url, init?) => Promise<VirlenFetchResponse>',
      insertText:
        "await virlen.fetch('${1:https://example.com}', { method: '${2:GET}' })",
      snippet: true,
      documentation: t(
        '发 HTTP 请求（只认 http / https，超时上限是插件的 timeoutMs）。返回 { ok, status, headers, body, truncated, json() }。网络失败会抛异常，记得 try/catch —— 入口函数可以直接写成 async。',
      ),
    },
    {
      label: 'log',
      kind: 'function',
      qualifier: 'virlen',
      priority: 50,
      detail: '(...args) => void',
      insertText: "log('${1:…}')",
      snippet: true,
      documentation: t(
        '写一条日志（与 console.log 等价，最多 200 条）。插件出错时这些日志会跟在错误提示后面 —— 这是排查「插件到底跑到哪一步」的唯一手段。',
      ),
    },
    {
      label: 'warn',
      kind: 'function',
      qualifier: 'virlen',
      priority: 50,
      detail: '(...args) => void',
      insertText: "warn('${1:…}')",
      snippet: true,
      documentation: t('写一条警告日志（同样会在出错时回显）。'),
    },

    // ── 环境内建（QuickJS 标准库，不是 hook API）──
    // 脚本没有 console / fetch / setTimeout（见 Rust `hooks/runtime.rs` 的 no_host_functions_are_exposed），
    // 但标准库齐全：判类型、序列化、取键名都得靠它们。列进来只为了少切一次浏览器查文档。
    {
      label: 'stringify',
      kind: 'function',
      qualifier: 'JSON',
      priority: 50,
      detail: '(value) => string',
      documentation: t('序列化成 JSON 文本。'),
      insertText: 'stringify(${1:value})',
      snippet: true,
    },
    {
      label: 'parse',
      kind: 'function',
      qualifier: 'JSON',
      priority: 50,
      detail: '(text) => any',
      documentation: t(
        '把 JSON 文本解回对象。参数不是合法 JSON 时**会抛异常**，整次插件调用按出错策略处理（插件被中断）。',
      ),
      insertText: 'parse(${1:text})',
      snippet: true,
    },
    {
      label: 'keys',
      kind: 'function',
      qualifier: 'Object',
      priority: 50,
      detail: '(value) => string[]',
      documentation: t('取对象自身的键名。检查工具参数里多了 / 少了哪个字段时用它。'),
      insertText: 'keys(${1:value})',
      snippet: true,
    },
    {
      label: 'entries',
      kind: 'function',
      qualifier: 'Object',
      priority: 50,
      detail: '(value) => [key, value][]',
      documentation: t('把对象拆成 [键, 值] 数组，适合遍历参数逐个脱敏。'),
      insertText: 'entries(${1:value})',
      snippet: true,
    },
    {
      label: 'isArray',
      kind: 'function',
      qualifier: 'Array',
      priority: 50,
      detail: '(value) => boolean',
      documentation: t('判断是不是数组。参数可能是对象 / 数组 / null 时，先判再取。'),
      insertText: 'isArray(${1:value})',
      snippet: true,
    },
  ]
}

// ⚠️ 模块加载即注册：补全 provider 与 suggest 贡献都必须在编辑器实例创建之前就位
registerCompletions({
  id: COMPLETION_ID,
  language: HOOK_SCRIPT_LANGUAGE,
  // `.` 触发成员补全（打完 req. / msg. 立刻弹）；其余靠 Ctrl+Space
  triggerCharacters: ['.'],
  items: hookScriptCompletions,
  // 只在「TS provider 真的注册了、worker 也真的能算」时让位（不是「模块加载完」）——
  // 体检不过时 TS 的 provider 根本没注册，本表就是**唯一**来源，不能让位。
  // 详见文件头与 `@/monaco/tsService`。
  yieldTo: isTsTypeCheckReady,
})
