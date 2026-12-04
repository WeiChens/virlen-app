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
   * 「成员」补全：**只在 `<qualifier>.` 之后列出**（如 `req.` 之后才提示 `sessionId`），
   * 且 `insertText` 只写裸名 —— 成员位置上前缀已经敲过了。
   *
   * 可以是数组：同一个字段在多个入口的参数上都有（如 `sessionId` 在 `req.` / `msg.` /
   * `call.` 上含义相同），列一份就够，不必每个参数名抄一遍。
   *
   * 反过来，一旦光标落在 `<qualifier>.` 后面，不带 qualifier 的项也不再列出
   *（否则打完 `req.` 还会看到 `onRequest` / 补丁字段，纯噪音）。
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

/** 光标处在 `<name>.<word>` 的成员位置时返回 `name`（否则 null） */
function memberAccessOf(text: string): string | null {
  const matched = /([A-Za-z_$][\w$]*)\s*\.\s*\w*$/.exec(text)
  return matched ? matched[1] : null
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
      // 插入范围 = 光标前的当前单词（Monaco 会替换掉这段，不能从整行开头算）
      const word = model.getWordUntilPosition(position)
      const range: MonacoNs.IRange = {
        startLineNumber: position.lineNumber,
        endLineNumber: position.lineNumber,
        startColumn: word.startColumn,
        endColumn: word.endColumn,
      }
      const before = model.getLineContent(position.lineNumber).slice(0, position.column - 1)
      const all = registration.items()
      // 只有「认得的对象」后面才收紧范围：`foo.` 不属于本表，照旧列出顶层项
      const knownQualifiers = new Set<string>()
      for (const item of all) {
        for (const name of qualifiersOf(item) ?? []) knownQualifiers.add(name)
      }
      const access = memberAccessOf(before)
      const accessing = access && knownQualifiers.has(access) ? access : null

      const suggestions: MonacoNs.languages.CompletionItem[] = []
      for (const item of all) {
        // 成员项只在它所属的对象后面出现；顶点项在成员位置不出现（否则纯噪音）
        const owners = qualifiersOf(item)
        if (owners ? !owners.includes(accessing ?? '') : accessing !== null) continue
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
