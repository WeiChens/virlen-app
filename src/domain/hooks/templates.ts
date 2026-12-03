/**
 * 示例脚本（设置页「插入示例」）。
 *
 * 两个就是需求里点名的用例：给请求加自定义头、屏蔽关键字。它们同时充当**契约的活文档** ——
 * 返回值能写什么、`onError` 该怎么选，看这两段比看文档快。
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
    script: `// 请求发送前调用；返回值决定要改什么（无返回值 = 什么都不改）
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
    description: '命中关键字就拦下这次请求（onError 必须是 block，脚本坏了才不会被静默放行）',
    onError: 'block',
    script: `// 命中即拦截：reason 会原样显示给用户
const PATTERNS = [/密码\\s*[:：]/, /sk-[A-Za-z0-9]{20,}/]

function onRequest(req) {
  for (const m of req.messages) {
    const text =
      typeof m.content === 'string'
        ? m.content
        : (m.content || [])
            .filter((b) => b.type === 'text')
            .map((b) => b.text)
            .join(' ')
    if (PATTERNS.some((p) => p.test(text))) {
      return { block: true, reason: '命中屏蔽词，已阻止发送' }
    }
  }
}
`,
  },
  {
    title: '脱敏手机号',
    description: '把消息里的手机号替换成星号后再发给模型（只改副本，不写入会话历史）',
    onError: 'continue',
    script: `// 只改这一次请求的副本：会话里保存的仍是原文
function onRequest(req) {
  const masked = req.messages.map((m) => ({
    ...m,
    content:
      typeof m.content === 'string'
        ? m.content.replace(/1[3-9]\\d{9}/g, '***********')
        : m.content,
  }))
  return { messages: masked }
}
`,
  },
]
