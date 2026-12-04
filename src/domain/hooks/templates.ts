/**
 * 示例脚本（设置页「插入示例」）。
 *
 * 它们同时充当**契约的活文档** —— 返回值能写什么、`onError` 该怎么选，看这几段比看文档快。
 * 每个挂载点至少有一条：`onRequest` / `onMessage` / `onToolBefore` / `onToolAfter` /
 * `onResponse` / `onSession`（入口函数名由 Rust 侧登记，见 `hooks::config::entry_function`）。
 *
 * ⚠️ `request.before` 的入参**没有 `messages`**（见 Rust `hooks/input.rs`）：整份对话历史会随
 * 上下文线性膨胀。需要消息级处理请用 `message.before` —— 它只给**最新一条**。
 *
 * `title` / `description` 是 i18n 键（中文即 key），渲染时走 `t()`。
 */
import {
  HOOK_MESSAGE_BEFORE,
  HOOK_REQUEST_BEFORE,
  HOOK_RESPONSE_AFTER,
  HOOK_SESSION_BEFORE,
  HOOK_TOOL_AFTER,
  HOOK_TOOL_BEFORE,
} from './types'

export interface HookTemplate {
  /** 这个模板对应的挂载点（插入时界面会自动把它勾上，并写上对应入口函数） */
  hook: string
  /** i18n 键 */
  title: string
  /** i18n 键 */
  description: string
  /** 建议的 `onError`（安全型插件必须 `block`，否则脚本写坏 = 静默放行） */
  onError: 'continue' | 'block'
  script: string
}

export const HOOK_TEMPLATES: HookTemplate[] = [
  {
    hook: HOOK_REQUEST_BEFORE,
    title: '加请求头',
    description: '给每一次模型请求加上自定义请求头（鉴权类头会被引擎拒绝）',
    onError: 'continue',
    script: `// 请求发送前调用；返回值只放「要改的项」（无返回值 = 什么都不改）
// 入参没有 messages；可读字段：kind / headers / systemPrompt / sessionId / model / round / tools / provider
//
// req.provider 是供应商只读事实（不含 apiKey）：
//   provider.providerType  'openai' | 'anthropic' | 'responses' | 'gemini'
//   provider.baseUrl       API 地址
//   provider.name          供应商名称
//   provider.providerId    配置 id
function onRequest(req) {
  const headers = {
    'X-Org-Id': 'acme',
    'X-Session-Id': req.sessionId,
    // 带上场景与供应商，网关就能把流量分开统计
    'X-Call-Kind': req.kind,
    'X-Provider': req.provider.providerType,
  }
  // 例：只在自建网关时加内部鉴权头
  if (req.provider.baseUrl.includes('gateway.internal')) {
    headers['X-Internal-Auth'] = 'on'
  }
  return { headers }
}
`,
  },
  {
    hook: HOOK_REQUEST_BEFORE,
    title: '屏蔽关键字',
    description: '系统提示词命中关键字就拦下这次请求（onError 必须是 block，脚本坏了才不会被静默放行）',
    onError: 'block',
    script: `// 命中即拦截：reason 会原样显示给用户
// ⚠️ 只能检查 systemPrompt：本挂载点拿不到对话正文（要看内容请用 onMessage）
const PATTERNS = [/密码\\s*[:：]/, /sk-[A-Za-z0-9]{20,}/]

function onRequest(req) {
  const text = req.systemPrompt || ''
  if (PATTERNS.some((p) => p.test(text))) {
    return { block: true, reason: '命中屏蔽词，已阻止发送' }
  }
}
`,
  },
  {
    hook: HOOK_REQUEST_BEFORE,
    title: '追加系统提示词',
    description: '在系统提示词末尾追加一段约定（只改本次请求的副本，不写入会话历史）',
    onError: 'continue',
    script: `// 返回 systemPrompt 会替换本次请求的系统提示词（库里保存的仍是原文）
function onRequest(req) {
  const base = req.systemPrompt || ''
  return {
    systemPrompt: base + '\\n\\n【约定】回答用简体中文，先给结论再给理由。',
  }
}
`,
  },
  {
    hook: HOOK_MESSAGE_BEFORE,
    title: '敏感信息脱敏',
    description: '把最新一条消息里的手机号 / 身份证号打码（只处理这一条，历史不动）',
    onError: 'continue',
    script: `// 只会收到**最新一条**消息（msg.message），不是整份历史：
// 体积恒定，语义也确定 —— 改的就是即将发给模型的那一条。界面与库里仍是原文。
const RULES = [
  { re: /1[3-9]\\d{9}/g, to: '[手机号]' },
  { re: /\\b\\d{17}[\\dXx]\\b/g, to: '[身份证号]' },
  { re: /sk-[A-Za-z0-9]{20,}/g, to: '[API Key]' },
]

function onMessage(msg) {
  const original = msg.message.text
  let text = original
  for (const rule of RULES) text = text.replace(rule.re, rule.to)
  // 什么都没变就别返回补丁（返回值也会占用插件的时间预算）
  if (text === original) return null
  return { text }
}
`,
  },
  {
    hook: HOOK_TOOL_BEFORE,
    title: '归一化工具参数',
    description: '工具执行前改参数：去掉路径里的 ..（真正的安全校验仍在工具内部）',
    onError: 'continue',
    script: `// 工具执行前：可以改参数（返回值 args 必须是对象），也可以 block 掉这次调用
// call.tool = { name, callId, args, argsOmitted }
// ⚠️ 参数过大（比如 write_file 的正文）时 argsOmitted = true、args 为 null ——
//    这时看不到内容，也就别返回一个“凭空造的” args。
function onToolBefore(call) {
  const args = call.tool.args
  if (!args || typeof args.file_path !== 'string') return null
  const path = args.file_path
  if (!path.includes('..')) return null
  // 把 .. 段直接摘掉（真实拦截仍由工具内部的路径校验负责，插件不是安全边界）
  return { args: { ...args, file_path: path.split('..').join('') } }
}
`,
  },
  {
    hook: HOOK_TOOL_AFTER,
    title: '工具结果脱敏',
    description: '工具执行后改结果：把输出里的密钥打码（结果太长的场合会被忽略）',
    onError: 'continue',
    script: `// 工具执行后：可以改写结果文本
// call.tool = { name, callId, args, result, resultChars, truncated, isError }
// ⚠️ 结果超过 32K 字时你只拿到开头（truncated = true），此时「改结果」会被引擎忽略 ——
//    拿半截去替换真结果等于把文件截断，所以宁可不动。
function onToolAfter(call) {
  if (call.tool.truncated) return null
  const r = call.tool.result
  const masked = r.replace(/sk-[A-Za-z0-9]{20,}/g, '[API Key]')
  if (masked === r) return null
  return { result: masked }
}
`,
  },
  {
    hook: HOOK_RESPONSE_AFTER,
    title: '回复加署名',
    description: '模型回复完成后在末尾加一段固定说明（拦断无意义，所以这个点没有 block）',
    onError: 'continue',
    script: `// 回复完成后：可以改写本轮最终文本（res.response.text）
// ⚠️ 这个挂载点**没有拦截语义**：回复已经产出并流式显示过了，onError: block 也不生效。
function onResponse(res) {
  // 带工具调用的轮次往往只是中间过程，不署名
  if (res.response.toolCallCount > 0) return null
  return { text: res.response.text + '\\n\\n> 本文由本地插件附加署名' }
}
`,
  },
  {
    hook: HOOK_SESSION_BEFORE,
    title: '新会话注入约定',
    description: '只有会话第一轮才追加一段系统提示词（不写库，下一次发送不会重复叠加）',
    onError: 'continue',
    script: `// 一轮对话开始前：sess.isNewSession 为 true 表示这个会话还没有任何消息
// systemPromptAppend 追加到**本轮**系统提示词末尾，库里的 system_prompt 一个字都不改。
function onSession(sess) {
  if (!sess.isNewSession) return null
  return {
    systemPromptAppend: '【项目约定】回答用简体中文；改代码前先读相关文件。',
  }
}
`,
  },
]
