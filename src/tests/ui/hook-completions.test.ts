/**
 * Hook 脚本补全表（`ui/pages/Settings/hook-completions.ts`）与它的注册层（`@/monaco/completions`）。
 *
 * 守这些行为（真值来源：Rust `hooks/outcome.rs` 的返回值契约、`hooks/input.rs` 的快照字段）：
 *  ① 默认列出入口函数与补丁字段（**没有 messages**），且入口函数靠 `priority` 排在补丁字段前面；
 *  ② 成员补全只在成员位置出现、只插裸名，且支持**多级路径**（`call.tool.` / `res.response.usage.`）；
 *  ③ 认不得的对象（`foo.`）后面一项都不列（否则会插出 `foo.onRequest`）；
 *  ④ 注释 / 字符串 / 正则里不弹（补下去只会生成语法错误的代码）；
 *  ⑤ 需要占位符的项走 snippet（否则 Tab 不跳转，用户得手删示例值）。
 *
 * Monaco 本体不进用例：`setupMonaco` 与 suggest 贡献都被替换成可观测的桩，
 * 用例直接调 provider 的 `provideCompletionItems`。分词桩只认「引号字符串」与「// 行注释」——
 * 足够覆盖 ④ 的三种上下文，又不必把 Monarch 搬进 jsdom。
 */
import { beforeEach, expect, it, vi } from 'vitest'

const providers = vi.hoisted(() => [] as { language: string; provider: any }[])

interface FakeToken {
  offset: number
  type: string
  language: string
}

/**
 * 极简分词器桩：普通代码 / 字符串 / 行注释三种 token。
 * 闭合引号之后补一个「普通代码」token —— 光标停在闭合引号外时不能被当成还在字符串里，
 * 那会把整片补全搞哑（真 Monarch 也是这么切的）。
 */
function fakeTokenize(text: string): FakeToken[][] {
  return text.split('\n').map((line) => {
    const tokens: FakeToken[] = [{ offset: 0, type: 'source.js', language: 'javascript' }]
    let index = 0
    while (index < line.length) {
      const char = line[index]
      if (char === '/' && line[index + 1] === '/') {
        tokens.push({ offset: index, type: 'comment.js', language: 'javascript' })
        break
      }
      if (char === "'" || char === '"') {
        tokens.push({ offset: index, type: 'string.quote.js', language: 'javascript' })
        const end = line.indexOf(char, index + 1)
        index = end >= 0 ? end + 1 : line.length
        if (end >= 0 && index < line.length) {
          tokens.push({ offset: index, type: 'source.js', language: 'javascript' })
        }
        continue
      }
      index += 1
    }
    return tokens
  })
}

vi.mock('@/monaco/setupMonaco', () => ({
  monaco: {
    // 只在 `contextAtCursor` 里被调用（注释 / 字符串抑制）
    editor: { tokenize: (text: string) => fakeTokenize(text) },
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

/** 只实现 provider 用到的那几个方法 */
function modelOf(text: string) {
  return {
    getLineContent: () => text,
    getValue: () => text,
    getVersionId: () => 0,
    getLanguageId: () => HOOK_SCRIPT_LANGUAGE,
    getLineLength: () => text.length,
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

it('语言是 typescript：插件的脚本文件就是 .ts（类型由 Rust 侧 oxc 剥掉）', () => {
  expect(HOOK_SCRIPT_LANGUAGE).toBe('typescript')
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

it('排序：入口函数排在补丁字段前面（否则 Ctrl+Space 先看到一屏字母序）', () => {
  const entry = byLabel('return { ', 'onRequest')
  const patch = byLabel('return { ', 'block')
  expect(entry.sortText).toBe('010onRequest')
  expect(patch.sortText).toBe('020block')
  expect(entry.sortText < patch.sortText).toBe(true)
  // 成员项自动排最后（归属已经由位置表达，不该跟顶层入口抢前排）
  expect(byLabel('const id = req.', 'sessionId').sortText.startsWith('040')).toBe(true)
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

it('多级成员：`req.provider.` / `res.response.` / `res.response.usage.` 各列自己的字段', () => {
  expect(labels('const t = req.provider.')).toEqual(
    expect.arrayContaining(['providerType', 'baseUrl', 'name', 'providerId']),
  )
  // `res.response.` 以前只列到 toolCallCount / usage —— 正文 text 漏了
  expect(labels('const t = res.response.')).toEqual(
    expect.arrayContaining(['text', 'toolCallCount', 'usage']),
  )
  expect(labels('const t = res.response.usage.')).toEqual(
    expect.arrayContaining(['promptTokens', 'completionTokens', 'totalTokens']),
  )
  // 后缀匹配：`tool` 的成员在 `call.tool.` 后面照样列
  expect(labels('const t = call.tool.')).toEqual(
    expect.arrayContaining(['name', 'callId', 'args', 'result']),
  )
})

it('环境内建（QuickJS 标准库）也有补全：JSON. / Object. / Array.', () => {
  expect(labels('const s = JSON.')).toEqual(expect.arrayContaining(['stringify', 'parse']))
  expect(labels('const k = Object.')).toEqual(expect.arrayContaining(['keys', 'entries']))
  expect(labels('const a = Array.')).toEqual(['isArray'])
})

it('原生接口：`virlen.` 列全套，`virlen.base64.` 再列一层', () => {
  const top = labels('const x = virlen.')
  expect(top).toEqual(
    expect.arrayContaining([
      'hash',
      'base64',
      'uuid',
      'now',
      'timestampMs',
      'readText',
      'fetch',
      'log',
      'warn',
    ]),
  )
  // 成员项只插裸名：前缀 `virlen.` 已经敲过了
  expect(byLabel('const x = virlen.', 'hash').insertText).toBe("hash('${1:value}', 'sha256')")
  expect(labels('const x = virlen.base64.')).toEqual(expect.arrayContaining(['encode', 'decode']))
  // 成员位置不列顶层项（否则打完 `virlen.` 还会看到 onRequest）
  expect(top).not.toContain('onRequest')
})

it('认不得的对象后面一项都不列（否则会插出 `foo.onRequest`）', () => {
  expect(labels('const id = foo.')).toEqual([])
  expect(labels('const id = console.')).toEqual([])
})

it('注释里不弹：补下去只会变成一句注释里的垃圾', () => {
  expect(labels('// req.')).toEqual([])
  expect(labels('const a = 1 // 说明 req.')).toEqual([])
})

it('字符串里不弹，但光标出了闭合引号就照常弹', () => {
  expect(labels("const a = 'req.")).toEqual([])
  // 闭合引号之后是普通代码位置：不能被误判成还在字符串里
  expect(labels("const a = 'x' + ")).toContain('onRequest')
})

it('成员名只在成员位置出现，别的地方不插', () => {
  expect(labels('const id = ses')).not.toContain('sessionId')
})

it('入口函数的 snippet 带 TS 类型标注（不标就是隐式 any，保存能过、编辑器会标红）', () => {
  const entry = byLabel('return { ', 'onRequest')
  expect(entry.insertText).toContain('req: HookRequestInput')
  expect(entry.insertText).toContain('HookResult<HookRequestPatch>')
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

it('每一项都有说明文案（i18n 键在中文环境即原文），且没有重复的「名称 + 归属」', () => {
  const seen = new Set<string>()
  for (const item of hookScriptCompletions()) {
    expect(item.label.length).toBeGreaterThan(0)
    expect(item.insertText.length).toBeGreaterThan(0)
    expect(item.documentation ?? '').not.toBe('')
    const owners = Array.isArray(item.qualifier) ? item.qualifier.join(',') : (item.qualifier ?? '')
    const key = `${item.label}@${owners}`
    // 同一个 label 可以有多份（补丁 text / msg.message.text / res.response.text），
    // 但「同归属同名」会让补全面板出现两条一模一样的项
    expect(seen.has(key)).toBe(false)
    seen.add(key)
  }
})

/**
 * ⭐ 回归：**TS 不可用时本表必须顶上**。
 *
 * 用户报的「按 Ctrl+Space 完全没反应」就是这个 bug：
 * - TypeScript 语言服务的 worker 因为 `MonacoEnvironment.getWorker` 分发错了（拿了通用 worker）
 *   而永远不回应，`SuggestAdapter` 的 Promise 永久 pending；
 * - `suggest.js` 对 provider 是 `try { … } catch { … }`，**pending 不是 reject**，catch 抓不到；
 * - 而此时 `yieldTo` 却返回 true（当时的判据是「语言服务模块加载完」）→ 本表也交白卷。
 *
 * 两边都空 → `suggestWidget` 拿到 0 条 → 状态直接进 `Hidden`（手动触发时才是 `Empty`）→
 * **面板根本不出现**，控制台一句错都不报。
 *
 * 所以这里钉住两件事：
 * ① 健康状态未确认（`pending` / `broken`）时，本表**不让位**；
 * ② 让位只是「不返回建议」，不影响本表自身的完整度。
 */
it('TS 未就绪时不让位：面板不能因为语言服务没起来而整片空', async () => {
  const { isTsTypeCheckReady, isTsTypeCheckLoaded } = await import('@/monaco/tsService')
  // 本用例没有 acquire 过语言服务（也没 mock），所以两个都应是否
  expect(isTsTypeCheckLoaded()).toBe(false)
  // ⭐ 关键：不是「加载完就让位」，而是「worker 真算得出补全才让位」
  expect(isTsTypeCheckReady()).toBe(false)

  // 让位与否的最终仲裁者是 yieldTo；它必须与上面一致
  expect(providers[0].provider.yieldTo?.() ?? false).toBe(false)

  // 而且本表此时确实给得出东西（否则「不让位」也没意义）
  expect(labels('const id = req.')).toContain('sessionId')
})
