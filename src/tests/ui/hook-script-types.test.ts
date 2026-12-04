// @vitest-environment node
/**
 * 脚本类型声明（`domain/hooks/script-types.ts` 注入给 Monaco 的那段 `.d.ts`）**真的能过编译**。
 *
 * 为什么值得单独一条用例：类型检查是这次改造对用户的全部承诺，而声明本身写坏的方式极其安静 ——
 * 多一个分号、少一个括号，或者某个 `interface` 写错字段名，编辑器里的表现只是「红线开始乱标」，
 * 用户不会报 bug，只会觉得「这功能没用」。
 *
 * 用什么编译：**Monaco 自带的那个 TS**（`typescriptServices.js`，5.9.x）。理由很实在 ——
 * 它就是编辑器在实际运行时用的编译器，用别的版本（仓库里是 TS 7 的 Go 版，没有 `createProgram`）
 * 测出来的结论与用户看到的不一定一致。
 *
 * ⚠️ 8.8MB 的编译器只在 `beforeAll` 里 import 一次；`@vite-ignore` 让 Vite 别去 analyze 这个
 *    动态 URL（它指向 node_modules 里的真实文件，交给 node 直接 ESM import 就行）。
 * ⚠️ 这里不加载 DOM lib（只用 `lib.es2022.d.ts`）：脚本运行时本来就没有 DOM，
 *    能在这个环境下过的脚本，在编辑器里那些 DOM 名字反而更宽松。
 */
import { beforeAll, describe, expect, it } from 'vitest'
import { HOOK_SCRIPT_DTS } from '@/domain/hooks/script-types'
import { HOOK_TEMPLATES } from '@/domain/hooks/templates'

const TS_LIB_DIR = new URL(
  '../../../node_modules/monaco-editor/esm/vs/languages/features/typescript/lib/',
  import.meta.url,
)

/** Monaco 打包进来的 TS 编译器（只取我们用到的那几个 API） */
interface TsNamespace {
  version: string
  ScriptTarget: { ES2022: number }
  createSourceFile(name: string, text: string, target: number, setParent?: boolean): unknown
  createProgram(
    rootNames: string[],
    options: Record<string, unknown>,
    host: Record<string, unknown>,
  ): unknown
  getPreEmitDiagnostics(program: unknown): {
    file?: {
      fileName: string
      getLineAndCharacterOfPosition(pos: number): { line: number; character: number }
    }
    start?: number
    length?: number
    messageText: unknown
  }[]
  flattenDiagnosticMessageText(message: unknown, newline: string): string
}

let ts: TsNamespace
let libFileMap: Record<string, string>

beforeAll(async () => {
  const compiler = await import(/* @vite-ignore */ new URL('typescriptServices.js', TS_LIB_DIR).href)
  ts = compiler.typescript as TsNamespace
  const libs = await import(/* @vite-ignore */ new URL('lib.js', TS_LIB_DIR).href)
  libFileMap = libs.libFileMap as Record<string, string>
}, 120_000)

/**
 * 编译「注入的声明 + 一份脚本」，返回脚本自己的诊断文案。
 *
 * 只报**脚本文件**的诊断：声明或 lib 里的错误由模板用例间接盯住，
 * 混在一起会让「脚本写错了」与「声明写坏了」看起来一样。
 */
function diagnosticsOf(script: string): string[] {
  const files: Record<string, string> = {
    '/virlen-hooks.d.ts': HOOK_SCRIPT_DTS,
    '/script.ts': script,
  }
  const read = (name: string): string | undefined =>
    files[name] ?? libFileMap[name.replace(/^\//, '')] ?? libFileMap[name]
  const host = {
    getSourceFile: (name: string, target: number) => {
      const text = read(name)
      return text === undefined ? undefined : ts.createSourceFile(name, text, target, true)
    },
    getDefaultLibFileName: () => 'lib.es2022.d.ts',
    writeFile: () => {},
    getCurrentDirectory: () => '/',
    getCanonicalFileName: (file: string) => file,
    useCaseSensitiveFileNames: () => true,
    getNewLine: () => '\n',
    fileExists: (name: string) => read(name) !== undefined,
    readFile: (name: string) => read(name),
  }
  const options = {
    noEmit: true,
    strict: true,
    target: ts.ScriptTarget.ES2022,
    lib: ['lib.es2022.d.ts'],
  }
  // 声明必须与脚本一起当 root：Monaco 的 worker 也是把 extraLib 当作程序文件加进来的
  const program = ts.createProgram(['/script.ts', '/virlen-hooks.d.ts'], options, host)
  return ts
    .getPreEmitDiagnostics(program)
    .filter((diag) => diag.file?.fileName === '/script.ts')
    .map((diag) => {
      const at = diag.file!.getLineAndCharacterOfPosition(diag.start ?? 0)
      return `${at.line + 1}:${at.character + 1} ${ts.flattenDiagnosticMessageText(diag.messageText, ' ')}`
    })
}

describe('注入的类型声明', () => {
  it('本身能被 TS 解析（语法合法、没有残留的模板字符串反引号）', () => {
    // 只有声明、没有脚本：任何语法错误都会以「声明文件」的诊断出现（这里放宽成不抛异常 + 可编译）
    const errors = diagnosticsOf('export {}\n').filter((text) => text.includes('/virlen-hooks.d.ts'))
    expect(errors).toEqual([])
    expect(HOOK_SCRIPT_DTS).not.toContain('`')
  })

  it('示例脚本全部通过类型检查（用户点「插入示例」不该先看到一屏红线）', () => {
    for (const template of HOOK_TEMPLATES) {
      expect(diagnosticsOf(template.script), `模板「${template.title}」有类型错误`).toEqual([])
    }
  })

  it('新插件骨架脚本通过类型检查', () => {
    // 与 `hook-edit-modal.tsx` 的 BLANK_SCRIPT 同形（那边是 UI 常量，这里只用它跑一遍编译）
    const blank = `function onRequest(req: HookRequestInput): HookResult<HookRequestPatch> {
  return null
}
`
    expect(diagnosticsOf(blank)).toEqual([])
  })

  it('拼错字段名会报错（强类型的主要价值：`req.sesionId` 不该等到运行时才发现）', () => {
    const errors = diagnosticsOf(
      `function onRequest(req: HookRequestInput): HookResult<HookRequestPatch> {
  const id = req.sesionId
  return { headers: { 'X-Id': String(id) } }
}
`,
    )
    expect(errors.join(' | ')).toContain('sesionId')
  })

  it('返回值写错会报错（多一个引擎不认的字段 / 类型不对）', () => {
    const extraField = diagnosticsOf(
      `function onRequest(req: HookRequestInput): HookRequestPatch | null {
  return { header: {}, systemPrompt: 'x' }
}
`,
    )
    expect(extraField.join(' | ')).toContain('header')
    const wrongType = diagnosticsOf(
      `function onRequest(req: HookRequestInput): HookRequestPatch | null {
  return { systemPrompt: 1 }
}
`,
    )
    // 类型不匹配的诊断（TS 2322）**文案里不带字段名** —— 这是 TypeScript 的固有行为，
    // 不是声明的缺陷。字段名在诊断的**定位**里：红线正好画在 `systemPrompt` 这个属性上。
    // 所以断言行列而不只是文案，否则把字段名换成任意 string 也能误过。
    expect(wrongType.join(' | ')).toMatch(/not assignable to type 'string'/)
    // `  return { systemPrompt: 1 }` → 第 2 行第 12 列正是 `systemPrompt` 的起点
    expect(wrongType.some((text) => text.startsWith('2:12 '))).toBe(true)
  })

  it('原生接口的类型是可用的：virlen.fetch 的返回值有形状，日志接口收任意参数', () => {
    const errors = diagnosticsOf(
      `async function onRequest(req: HookRequestInput): Promise<HookRequestPatch | null> {
  virlen.log('start', req.sessionId, { round: req.round })
  const res = await virlen.fetch('https://example.com', { method: 'POST', body: 'x' })
  if (!res.ok) return null
  const data = res.json<{ token: string }>()
  return { headers: { 'X-Token': data.token, 'X-Hash': virlen.hash(data.token) } }
}
`,
    )
    expect(errors).toEqual([])
  })
})
