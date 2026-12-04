/**
 * 自定义补全登记表 —— 精简版 Monaco **没有语言服务**（无 worker、无 TS 语义），
 * 所以补全项只能由业务自己给一张表。
 *
 * ⚠️ 补全面板是 Monaco 的 **contrib**，而且它有两道「必须早」的门槛，缺一道就是「按 Ctrl+Space 没反应」：
 *  ① **DI 单例**：`SuggestController` 从 DI 取 `ISuggestMemories`，该单例由 `suggest/suggestMemory.js`
 *     注册，且 `StandaloneServices` 只在**首次初始化时**读一遍注册表 —— 所以那行 import 挂在的
 *    `setupMonaco.ts` 顶部（早于它的 `defineTheme`），不在本文件。挪到这里就晚了，报
 *    `[createInstance] SuggestController depends on UNKNOWN service ISuggestMemories`；
 *  ② **贡献注册**：`registerEditorContribution` 在编辑器构造时读，所以本模块（引 `suggestController.js`
 *     并注册 provider）必须在编辑器实例创建之前求值 → 调用方要在**模块顶层**静态 import。
 *
 * 两条都验证过：`src/tests/ui/monaco-suggest-widget.test.tsx` 在 jsdom 里真建编辑器、
 * 真触发 `editor.action.triggerSuggest`，断言面板里出现补全项。
 *
 * 模块边界：这里只管「怎么注册到 Monaco」，不认识任何业务 API；补全项内容由调用方给
 *（如 Hook 插件的脚本 API 在 `ui/pages/Settings/hook-completions.ts`）。
 */
import 'monaco-editor/editor/contrib/suggest/browser/suggestController.js'
import type * as MonacoNs from 'monaco-editor'
import { monaco } from './setupMonaco'

/** 补全项类别（映射到 Monaco 的 CompletionItemKind，决定列表左侧的图标） */
export type CompletionKind =
  | 'function'
  | 'property'
  | 'keyword'
  | 'snippet'
  | 'value'

export interface CompletionItemSpec {
  /** 列表里显示的文本 */
  label: string
  /** 实际插入的文本；含 `${1:占位}` 时必须 `snippet: true` */
  insertText: string
  /** 按 snippet 语法解析插入文本（占位符依次 Tab 跳转） */
  snippet?: boolean
  kind?: CompletionKind
  /** 列表项右侧的小字（一行，例如类型 / 返回什么） */
  detail?: string
  /** 展开补全时显示的说明（纯文本，调用方负责 i18n） */
  documentation?: string
  /**
   * 排序权重：**数字小的排前面**（同权按 label）。
   *
   * Monaco 在没有 `sortText` 时按 label 的字母序排 —— 一按 Ctrl+Space，
   * `args` / `block` / `headers` 会挤在入口函数 `onRequest` 前面，用户得先扫过半屏才看见它。
   * 默认值：成员项（带 qualifier）40，其余 100；表里给入口函数 10、补丁字段 20、只读事实 30。
   */
  priority?: number
  /**
   * 「成员」补全：**只在 `<qualifier>.` 之后列出**（如 `req.` 之后才提示 `sessionId`），
   * 且 `insertText` 只写裸名 —— 成员位置上前缀已经敲过了。
   *
   * 可以是数组：同一个字段在多个入口的参数上都有（如 `sessionId` 在 `req.` / `msg.` /
   * `call.` 上含义相同），列一份就够，不必每个参数名抄一遍。
   *
   * 支持**多级路径**（`'call.tool'` / `'res.response.usage'`），匹配规则是**后缀**：
   * `'tool'` 在 `call.tool.` 后面也命中（`tool` 的成员在哪儿都是那几个），
   * 而 `'req.provider'` 只认完整两级，不会把其它 `provider.` 抢过来。
   *
   * 反过来，一旦光标落在成员位置上，不带 qualifier 的项也不再列出
   *（否则打完 `req.` 还会看到 `onRequest` / 补丁字段，纯噪音）；
   * 连对象都认不得时（`JSON.` / `foo.`）**一项都不列** —— 把顶层字段插成 `foo.onRequest`
   * 比什么都不弹选得更离谱。
   */
  qualifier?: string | string[]
}

export interface CompletionRegistration {
  /** 注册身份（重复注册直接跳过；HMR / 多次挂载都靠它幂等） */
  id: string
  /** Monaco 语言 id（如 javascript） */
  language: string
  /**
   * 每次唤起补全现算：说明文案走 `t()`，语言切换后不必重新注册。
   * 返回空数组 = 这次没什么可提示的。
   */
  items: () => CompletionItemSpec[]
  /** 触发字符（如 `['.']`），默认不自动弹（用户按 Ctrl+Space） */
  triggerCharacters?: string[]
  /**
   * 「语言服务已接手」的判据：返回 true 时本 provider 直接给空建议。
   *
   * 为什么要它：某些调用方同时有**手写补全表**与**真语言服务**（hook 脚本装了 TS 语言服务）。
   * Monaco 不会跨 provider 去重，两套并存的结果就是每个字段在面板里出现两次。
   * 传函数而不是布尔值：就绲绪状态是运行期变的，而注册只发生一次。
   */
  yieldTo?: () => boolean
}

const registered = new Set<string>()

/** 类别 → Monaco 图标。Enum 在 monaco 命名空间上，必须在调用时取（不能提到模块顶层） */
function kindOf(kind: CompletionKind | undefined): MonacoNs.languages.CompletionItemKind {
  const K = monaco.languages.CompletionItemKind
  switch (kind) {
    case 'function':
      return K.Function
    case 'property':
      return K.Property
    case 'keyword':
      return K.Keyword
    case 'value':
      return K.Value
    case 'snippet':
    default:
      return K.Snippet
  }
}

/** 一个补全项所属的全部「对象」名（无 qualifier = 顶层项） */
function qualifiersOf(item: CompletionItemSpec): string[] | null {
  if (!item.qualifier) return null
  return Array.isArray(item.qualifier) ? item.qualifier : [item.qualifier]
}

/**
 * 光标前的成员访问链：`call.tool.` → `['call','tool']`，`req.ses` → `['req']`
 *（末段是正在敲的半截词，不算链的一部分）。不在成员位置时返回 null。
 *
 * 比「只取最后一段」多一层信息：`req.provider.` 与 `provider.` 不是一回事，
 * 而 `call.tool.` 的成员与 `tool.` 的成员是同一批（后缀匹配，见 `matchesPath`）。
 */
function accessPathOf(before: string): string[] | null {
  const tail = /[A-Za-z_$][\w$]*$/.exec(before)
  const head = (tail ? before.slice(0, tail.index) : before).trimEnd()
  if (!/\.$/.test(head)) return null
  const chain: string[] = []
  let rest = head
  for (;;) {
    const matched = /([A-Za-z_$][\w$]*)\s*\.$/.exec(rest)
    if (!matched) break
    chain.unshift(matched[1])
    rest = rest.slice(0, matched.index).trimEnd()
  }
  return chain.length > 0 ? chain : null
}

/** qualifier 是不是这条访问链的**后缀**（`tool` 命中 `call.tool`；`req.provider` 只命中完整两级） */
function matchesPath(path: string[], qualifier: string): boolean {
  const segments = qualifier.split('.')
  if (segments.length > path.length) return false
  const offset = path.length - segments.length
  return segments.every((segment, index) => segment === path[offset + index])
}

/** `monaco.editor.tokenize` 的签名（测试桩里可能没有，故走可选调用） */
type TokenizeFn = (text: string, languageId: string) => MonacoNs.Token[][]

/** 按「模型版本」缓存分词结果：一次补全请求里模型没变，重复分词是白花钱 */
const tokenCache = new WeakMap<object, { version: number; lines: MonacoNs.Token[][] }>()

function tokenLinesOf(model: MonacoNs.editor.ITextModel): MonacoNs.Token[][] | null {
  const api = monaco as unknown as { editor?: { tokenize?: TokenizeFn } }
  const tokenize = api.editor?.tokenize
  if (typeof tokenize !== 'function') return null
  const version = model.getVersionId()
  const cached = tokenCache.get(model)
  if (cached && cached.version === version) return cached.lines
  const lines = tokenize(model.getValue(), model.getLanguageId())
  tokenCache.set(model, { version, lines })
  return lines
}

/**
 * 光标处是不是注释 / 字符串 / 正则字面量。
 *
 * 在那些地方弹「脚本 API」纯属噪音：补下去就是 `// req.sessionId` 或 `'headers:'` 这种垃圾代码。
 * 判断走 Monarch 分词（`monaco.editor.tokenize` 会逐行带着状态走完整篇文本，跨行块注释也准），
 * 并且要求光标**落在 token 内部**（不是停在闭合引号上）—— 否则 `const a = 'x'|` 这种
 * 「光标已经出了字符串」的位置会被误判成字符串，补全就整片哑了。
 *
 * ⚠️ 任何一步拿不到（语言没注册 tokenizer / 测试桩没有 editor API）都返回 null = 「照常弹」：
 *    宁可多弹，也不要因为判断不了而让补全整体失效。
 */
function contextAtCursor(
  model: MonacoNs.editor.ITextModel,
  position: MonacoNs.Position,
): 'comment' | 'string' | 'regexp' | null {
  let tokens: MonacoNs.Token[] | undefined
  let lineLength = 0
  try {
    tokens = tokenLinesOf(model)?.[position.lineNumber - 1]
    lineLength = model.getLineLength(position.lineNumber)
  } catch {
    return null
  }
  if (!tokens || tokens.length === 0) return null
  // 光标**前**一个字符所在的 token（offset 是行内 0 基下标）
  const column = position.column - 2
  if (column < 0 || column >= lineLength) return null
  let type = ''
  for (let index = 0; index < tokens.length; index += 1) {
    const start = tokens[index].offset
    const end = index + 1 < tokens.length ? tokens[index + 1].offset : lineLength
    if (column >= start && column < end) {
      type = tokens[index].type
      break
    }
  }
  if (type.startsWith('comment')) return 'comment'
  if (type.startsWith('string')) return 'string'
  if (type.startsWith('regexp')) return 'regexp'
  return null
}

/**
 * 注册一份补全。重复调用同一 `id` 直接返回（注册是全局的，重复注册只会让列表出现两份）。
 *
 * ⚠️ 调用点必须在**模块顶层**：见文件头「必须在编辑器实例创建之前求值」。
 */
export function registerCompletions(registration: CompletionRegistration): void {
  if (registered.has(registration.id)) return
  registered.add(registration.id)

  monaco.languages.registerCompletionItemProvider(registration.language, {
    triggerCharacters: registration.triggerCharacters ?? ['.'],
    provideCompletionItems(model, position) {
      // 语言服务（TS）已经接手：让位，否则同一个字段会在面板里出现两次
      if (registration.yieldTo?.()) return { suggestions: [] }
      // 插入范围 = 光标前的当前单词（Monaco 会替换掉这段，不能从整行开头算）
      const word = model.getWordUntilPosition(position)
      const range: MonacoNs.IRange = {
        startLineNumber: position.lineNumber,
        endLineNumber: position.lineNumber,
        startColumn: word.startColumn,
        endColumn: word.endColumn,
      }
      // 注释 / 字符串 / 正则里不弹：那里无论插什么都只会生成语法错误的代码
      if (contextAtCursor(model, position) !== null) return { suggestions: [] }

      const before = model.getLineContent(position.lineNumber).slice(0, position.column - 1)
      const path = accessPathOf(before)

      const suggestions: MonacoNs.languages.CompletionItem[] = []
      for (const item of registration.items()) {
        const owners = qualifiersOf(item)
        if (path) {
          // 成员位置：只列这个对象的成员；连对象都认不得（`JSON.` / `foo.`）就一项都不列
          if (!owners || !owners.some((qualifier) => matchesPath(path, qualifier))) continue
        } else if (owners) {
          // 不在成员位置就不列成员项（那是纯噪音，插出去也是错的）
          continue
        }
        suggestions.push({
          label: item.label,
          kind: kindOf(item.kind),
          insertText: item.insertText,
          insertTextRules: item.snippet
            ? monaco.languages.CompletionItemInsertTextRule.InsertAsSnippet
            : undefined,
          detail: item.detail,
          documentation: item.documentation
            ? { value: item.documentation }
            : undefined,
          // 分组排序：入口函数 → 补丁字段 → 只读事实 → 成员（同一组内仍按 label）
          sortText: `${String(item.priority ?? (owners ? 40 : 100)).padStart(3, '0')}${item.label}`,
          range,
        })
      }
      return { suggestions }
    },
  })
}

/** 仅测试用：让用例在多次注册之间复位（生产代码不需要） */
export function resetCompletionsForTest(): void {
  registered.clear()
}
