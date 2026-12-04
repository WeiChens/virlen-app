/**
 * Hook 脚本补全表（`ui/pages/Settings/hook-completions.ts`）与它的注册层（`@/monaco/completions`）。
 *
 * 守三条行为（真值来源：Rust `hooks/outcome.rs` 的返回值契约、`hooks/input.rs` 的快照字段）：
 *  ① 默认列出补丁字段（headers / systemPrompt / block / reason）与入口函数（**没有 messages**）；
 *  ② 成员补全只在 `req.` 之后出现，且此时**只插裸名**（否则会插成 `req.req.sessionId`）；
 *  ③ 需要占位符的项走 snippet（否则 Tab 不跳转，用户得手删示例值）。
 *
 * Monaco 本体不进用例：`setupMonaco` 与 suggest 贡献都被替换成可观测的桩，
 * 用例直接调 provider 的 `provideCompletionItems`。
 */
import { beforeEach, expect, it, vi } from 'vitest'

const providers = vi.hoisted(() => [] as { language: string; provider: any }[])

vi.mock('@/monaco/setupMonaco', () => ({
  monaco: {
    languages: {
      // 值不参与断言，只要与真实枚举同形即可
      CompletionItemKind: { Function: 2, Property: 9, Keyword: 17, Value: 11, Snippet: 27 },
      CompletionItemInsertTextRule: { InsertAsSnippet: 4 },
      registerCompletionItemProvider: (language: string, provider: any) => {
        providers.push({ language, provider })
        return { dispose: () => {} }
      },
    },
  },
}))
// 这个 contrib 只在浏览器里注册编辑器贡献，用例里没有编辑器
vi.mock('monaco-editor/editor/contrib/suggest/browser/suggestController.js', () => ({}))

import {
  HOOK_SCRIPT_LANGUAGE,
  hookScriptCompletions,
} from '@/ui/pages/Settings/hook-completions'

/** 只实现 provider 用到的那两个方法 */
function modelOf(text: string) {
  return {
    getLineContent: () => text,
    getWordUntilPosition: (position: { column: number }) => {
      const before = text.slice(0, position.column - 1)
      const word = /[\w$]*$/.exec(before)![0]
      return {
        word,
        startColumn: position.column - word.length,
        endColumn: position.column,
      }
    },
  } as any
}

/** 在 `text` 末尾唤起一次补全（`text` = 光标前的那一行） */
function suggestAt(text: string) {
  const column = text.length + 1
  return providers[0].provider.provideCompletionItems(modelOf(text), {
    lineNumber: 1,
    column,
  }) as { suggestions: any[] }
}

const labels = (text: string) => suggestAt(text).suggestions.map((s) => s.label)
const byLabel = (text: string, label: string) =>
  suggestAt(text).suggestions.find((s) => s.label === label)

beforeEach(() => {
  // 注册在模块加载时就发生了（只一次），这里只确认它确实注册到了 js 语言上
  expect(providers).toHaveLength(1)
  expect(providers[0].language).toBe(HOOK_SCRIPT_LANGUAGE)
})

it('语言是 javascript：插件的脚本文件就是 .js', () => {
  expect(HOOK_SCRIPT_LANGUAGE).toBe('javascript')
})

it('默认列出补丁字段与入口函数，且不列成员补全', () => {
  const all = labels('return {\n  ')
  for (const field of ['onRequest', 'headers', 'systemPrompt', 'block', 'reason']) {
    expect(all).toContain(field)
  }
  // messages 已不在契约内：补全不能建议用户写一个会被忽略的字段
  expect(all).not.toContain('messages')
  // 没有 `req.` 就不该冒出 sessionId 这类成员
  expect(all).not.toContain('req.sessionId')
})

it('`req.` 之后只列成员（顶点补丁字段不再出现），且只插裸名', () => {
  const all = labels('const id = req.')
  expect(all).not.toContain('onRequest')
  expect(all).toContain('sessionId')
  expect(byLabel('const id = req.', 'sessionId').insertText).toBe('sessionId')
  // 同名不同作用域：这里的 headers 是 req 的快照，而不是补丁里的 headers
  expect(all).toContain('headers')
  // `req .` （空格）也算成员访问
  expect(labels('const id = req .')).toEqual(all)
})

it('别的地方不插成员：成员名只在 req. 后面出现', () => {
  expect(labels('const id = ses')).not.toContain('sessionId')
  // 认不得的对象（foo.）不收窄范围 —— 本表与它无关
  expect(labels('const id = foo.')).toContain('onRequest')
})

it('需要占位符的项走 snippet，纯字段走普通插入', () => {
  const snippet = 4 // InsertAsSnippet
  expect(byLabel('return { ', 'onRequest').insertTextRules).toBe(snippet)
  expect(byLabel('return { ', 'headers').insertTextRules).toBe(snippet)
  expect(byLabel('const id = req.', 'sessionId').insertTextRules).toBeUndefined()
})

it('插入范围 = 光标前的当前单词（不能从行首算，否则会吃掉整行）', () => {
  const suggestion = byLabel('const id = req.ses', 'sessionId')
  expect(suggestion.range.startColumn).toBe('const id = req.'.length + 1)
  expect(suggestion.range.endColumn).toBe('const id = req.ses'.length + 1)
})

it('每一项都有说明文案（i18n 键在中文环境即原文）', () => {
  for (const item of hookScriptCompletions()) {
    expect(item.label.length).toBeGreaterThan(0)
    expect(item.insertText.length).toBeGreaterThan(0)
    expect(item.documentation ?? '').not.toBe('')
  }
})
