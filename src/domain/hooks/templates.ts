/**
 * 示例脚本（设置页「插入示例」）。
 *
 * 它们同时充当**契约的活文档** —— 返回值能写什么、`onError` 该怎么选，看这三段比看文档快。
 *
 * ⚠️ 入参**没有 `messages`**（见 Rust `hooks/input.rs`）：整份对话历史会随上下文线性膨胀，
 * 而这个挂载点只负责改请求头 / 系统提示词 / 拦截。需要消息级处理（脱敏等）要等专用挂载点，
 * 那个挂载点只给**最新一条**消息。
 *
 * `title` / `description` 是 i18n 键（中文即 key），渲染时走 `t()`。
 */

export interface HookTemplate {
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
    title: '加请求头',
    description: '给每一次模型请求加上自定义请求头（鉴权类头会被引擎拒绝）',
    onError: 'continue',
    script: `// 请求发送前调用；返回值只放「要改的项」（无返回值 = 什么都不改）
// 注意：入参没有 messages，只能读 headers / systemPrompt / sessionId / model / round / tools
function onRequest(req) {
  return {
    headers: {
      'X-Org-Id': 'acme',
      'X-Session-Id': req.sessionId,
    },
  }
}
`,
  },
  {
    title: '屏蔽关键字',
    description: '系统提示词命中关键字就拦下这次请求（onError 必须是 block，脚本坏了才不会被静默放行）',
    onError: 'block',
    script: `// 命中即拦截：reason 会原样显示给用户
// ⚠️ 只能检查 systemPrompt：本挂载点拿不到对话正文（messages）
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
]
