/**
 * Hook 脚本 API 的**补全表**（给精简版 Monaco 的补全面板喂数据）。
 *
 * 三件事必须一起成立，补全才会出现在编辑器里（缺一条都表现为「按 Ctrl+Space 没反应」）：
 *  ① 本模块在**编辑器实例创建之前**求值（故由 `hook-edit-modal.tsx` 顶层 import，模块加载即注册）；
 *  ② `CodeEditor` 传了 `suggest`（否则 `quickSuggestions` 等选项是关的）；
 *  ③ 补全项与运行时**真源**一致：返回值契约见 Rust `hooks/outcome.rs`，快照字段见 `hooks/input.rs`。
 *     这三处老死不相往来，改一边忘了另一边，用户就会照着补全写出一条「引擎根本不认」的脚本。
 *
 * 文案走 `t()`，且**现算**（`items` 是函数）：语言切换后不必重新注册 provider。
 */
import { registerCompletions, type CompletionItemSpec } from '@/monaco/completions'
import { t } from '@/ui/i18n'

/** 注册身份（全局唯一，重复注册会被忽略） */
const COMPLETION_ID = 'hook.request.before'

/** 脚本语言的 Monaco id（`.js` 插件脚本） */
export const HOOK_SCRIPT_LANGUAGE = 'javascript'

/** 补全项：入口函数 + 返回值字段 + `req` 快照成员 */
export function hookScriptCompletions(): CompletionItemSpec[] {
  return [
    {
      label: 'onRequest',
      kind: 'function',
      detail: t('入口函数：(req) => 补丁 | null'),
      documentation: t(
        'request.before 的入口函数。每次模型请求发出前调用一次；返回 null（或不返回）表示这次请求一个字都不改。一个脚本可同时实现多个挂载点的入口，各点互不影响。',
      ),
      insertText: "function onRequest(req) {\n\t${1:return null}\n}",
      snippet: true,
    },
    {
      label: 'headers',
      kind: 'property',
      detail: '{ [name]: value }',
      documentation: t(
        '合并进本次请求的请求头。鉴权 / 内容协商类头（Authorization、Content-Type 等）会被引擎拒绝，值必须是字符串。',
      ),
      insertText: "headers: {\n\t\t'${1:X-Name}': '${2:value}',\n\t},",
      snippet: true,
    },
    {
      label: 'provider',
      kind: 'property',
      qualifier: 'req',
      detail: '{ providerType, baseUrl, name, providerId }',
      documentation: t(
        '本次请求的供应商信息（只读事实）。providerType 是接口协议（openai / anthropic / responses / gemini），baseUrl 是 API 地址，name 是供应商名称，providerId 是配置 id。⚠️ 不包含 apiKey。未提供时各项为空串。',
      ),
      insertText: 'provider',
    },
    {
      label: 'systemPrompt',
      kind: 'property',
      detail: 'string',
      documentation: t('替换本次请求的系统提示词。只影响这次请求，不写入会话历史。'),
      insertText: "systemPrompt: '${1:新的系统提示词}',",
      snippet: true,
    },
    {
      label: 'block',
      kind: 'property',
      detail: 'true',
      documentation: t(
        '拦截这次请求：请求不会发出。reason 会原样显示给用户；也能直接写 block: "原因"。',
      ),
      insertText: "block: true,\n\t\treason: '${1:命中屏蔽词}',",
      snippet: true,
    },
    {
      label: 'reason',
      kind: 'property',
      detail: 'string',
      documentation: t('仅与 block: true 搭配。省略时用默认文案「插件拦截了本次请求」。'),
      insertText: "reason: '${1:拦截原因}',",
      snippet: true,
    },
    {
      label: 'hook',
      kind: 'property',
      qualifier: 'req',
      detail: 'string',
      documentation: t('挂载点名（v1 只有 request.before）。'),
      insertText: 'hook',
    },
    {
      label: 'sessionId',
      kind: 'property',
      qualifier: 'req',
      detail: 'string',
      documentation: t('会话 id。'),
      insertText: 'sessionId',
    },
    {
      label: 'model',
      kind: 'property',
      qualifier: 'req',
      detail: 'string',
      documentation: t('本次请求使用的模型名。'),
      insertText: 'model',
    },
    {
      label: 'round',
      kind: 'property',
      qualifier: 'req',
      detail: 'number',
      documentation: t('本轮会话的轮次序号。'),
      insertText: 'round',
    },
    {
      label: 'kind',
      kind: 'property',
      qualifier: 'req',
      detail: "'chat' | 'compress' | 'title'",
      documentation: t(
        '本次调用的场景：chat = 正常对话，compress = 压缩上下文，title = 生成会话标题。同一个 onRequest 会被这三种场景共用，不区分时很难写出「只在真实对话时加头」这类判断。不读它也能正常工作。',
      ),
      insertText: 'kind',
    },
    {
      label: 'systemPrompt',
      kind: 'property',
      qualifier: 'req',
      detail: 'string | null',
      documentation: t('当前系统提示词；本次请求没有系统提示词时为 null。'),
      insertText: 'systemPrompt',
    },
    {
      label: 'headers',
      kind: 'property',
      qualifier: 'req',
      detail: '{ [name]: string }',
      documentation: t(
        '已经注入的额外请求头。多个插件串联时，后面的插件能看到前面加的头。',
      ),
      insertText: 'headers',
    },
    {
      label: 'messageCount',
      kind: 'property',
      qualifier: 'req',
      detail: 'number',
      documentation: t(
        '本次请求的消息条数（只有条数，没有正文）。需要按对话长度做判断时用它；对话正文不提供给本挂载点。',
      ),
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
  ]
}

// ⚠️ 模块加载即注册：补全 provider 与 suggest 贡献都必须在编辑器实例创建之前就位
registerCompletions({
  id: COMPLETION_ID,
  language: HOOK_SCRIPT_LANGUAGE,
  // `.` 触发成员补全（打完 req. 立刻弹）；其余靠 Ctrl+Space
  triggerCharacters: ['.'],
  items: hookScriptCompletions,
})
