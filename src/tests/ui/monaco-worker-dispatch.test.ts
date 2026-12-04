// @vitest-environment jsdom
/**
 * **worker 按 label 分发** —— 守「Ctrl+Space 完全没反应」这个 bug 的根因。
 *
 * ## 守的是什么
 *
 * `setupMonaco.ts` 里有一段 `MonacoEnvironment.getWorker`。它早期是这样写的：
 *
 * ```ts
 * getWorker: () => new EditorWorker()      // ← 不管 label 是什么，都返回通用 worker
 * ```
 *
 * 而 monaco 的语言服务 worker 是走 label 取 worker 的（`internal/common/workers.js`）：
 *
 * ```js
 * if (typeof monacoEnvironment.getWorker === 'function') {
 *     return monacoEnvironment.getWorker('workerMain.js', label)
 * }
 * ```
 *
 * TS 的 label 是 `'typescript'`。于是 TypeScript 语言服务拿到的是一个**通用** editor worker
 * —— 它里面没有 `TypeScriptWorker`，`editorWorkerService.js` 里那句
 *
 * ```js
 * await proxy.$ping()          // ← 没有超时
 * ```
 *
 * 于是永远 pending。紧接着：`SuggestAdapter.provideCompletionItems` 的 `await this._worker(...)`
 * 也永远 pending，而 `suggest.js` 对 provider 是 `try { … } catch { onUnexpectedExternalError(err) }`
 * —— **Promise 不 reject，catch 一个字都抓不到**。结果就是补全一条建议都没有、面板根本不出现、
 * 控制台安静如鸡。
 *
 * 加上 `hook-completions` 的 `yieldTo: isTsTypeCheckReady`（当时判的是「模块加载完」），
 * 自有补全表也主动让了位 → 用户眼里就是「按 Ctrl+Space 没反应」。
 *
 * ## 怎么守
 *
 * 直接调 `MonacoEnvironment.getWorker`，断言：
 * - `'typescript'` / `'javascript'` → 拿到的是 TS worker（构造函数不同）；
 * - 其它 label → 通用 editor worker；
 * - 同一个 label 每次都给**新实例**（monaco 会自己管生命周期，复用同一个实例会串台）。
 *
 * ⚠️ 这里只能验「分发给对了」。真 worker 跑不跑得起来要浏览器环境（§ 手工验证），
 *    jsdom 里没有真 Worker。
 */
import { beforeAll, beforeEach, expect, it, vi } from 'vitest'

/**
 * 两个 worker 桩：`?worker` 导入在测试里由下面这两个 class 顶替。
 *
 * 用「记录构造次数」的桩而不是真 worker：本用例只关心**选型**，不关心 worker 内部。
 */
const constructed = vi.hoisted(() => ({ editor: 0, typescript: 0 }))
/** 每个用例开始时的计数快照（见 `beforeEach`） */
let baseline = { editor: 0, typescript: 0 }

/**
 * 调一次 `getWorker`，返回「这次调用新增了几个 worker」。
 *
 * 为什么不直接看总计数：`setupMonaco` 会启发一次性服务，它们可能在后台懒起 worker
 *（比如主题服务摸字体），总数不稳定。本用例只关心**这一调**选对了哪种。
 */
function construct(env: MonacoEnvironmentLike, label: string): {
  worker: unknown
  typescript: number
  editor: number
} {
  const before = { ...constructed }
  const worker = env.getWorker('workerMain.js', label)
  return {
    worker,
    typescript: constructed.typescript - before.typescript,
    editor: constructed.editor - before.editor,
  }
}

vi.mock('monaco-editor/editor/editor.worker.js?worker', () => ({
  default: class EditorWorkerStub {
    constructor() {
      constructed.editor += 1
    }
  },
}))

vi.mock('monaco-editor/languages/features/typescript/ts.worker.js?worker', () => ({
  default: class TsWorkerStub {
    constructor() {
      constructed.typescript += 1
    }
  },
}))

interface MonacoEnvironmentLike {
  getWorker(workerId: string, label: string): unknown
}

/**
 * jsdom 里加载 Monaco 的前置条件（与 `monaco-suggest-widget.test.tsx` 同一套）。
 *
 * 不补就是 `Cannot read properties of undefined (reading 'escape')`（`CSS.escape` 不存在），
 * 或者 async 抛 `Worker is not defined` 被 vitest 记成 unhandled error。
 */
beforeAll(() => {
  const css = (globalThis as any).CSS ?? ((globalThis as any).CSS = {})
  if (!css.escape) css.escape = (value: string) => value
  ;(globalThis as any).ResizeObserver = class {
    observe() {}
    unobserve() {}
    disconnect() {}
  }
  ;(globalThis as any).matchMedia = () => ({
    matches: false,
    addEventListener() {},
    removeEventListener() {},
    addListener() {},
    removeListener() {},
  })
  ;(HTMLElement.prototype as any).scrollIntoView = () => {}
  // 本用例不建编辑器，但 setupMonaco 会初始化一批服务，它们会摸这几个
  ;(document as any).queryCommandSupported = () => false
  ;(document as any).queryCommandEnabled = () => false
  ;(document as any).execCommand = () => false
})

/** 取 setupMonaco 装上去的那个 MonacoEnvironment */
async function environment(): Promise<MonacoEnvironmentLike> {
  // setupMonaco 会在加载时往 globalThis 写 MonacoEnvironment（并注册主题 / 语言）
  await import('@/monaco/setupMonaco')
  const env = (globalThis as unknown as { MonacoEnvironment?: MonacoEnvironmentLike })
    .MonacoEnvironment
  expect(env).toBeTruthy()
  return env!
}

beforeEach(() => {
  // `setupMonaco` 是模块级单例：不清计数（后台可能自己起过 worker），只记个快照
  baseline = { ...constructed }
})

it('typescript 的 label 必须拿到 TS worker，不是通用 editor worker', async () => {
  const env = await environment()

  const result = construct(env, 'typescript')
  expect(result.worker).toBeTruthy()
  // 决定性断言：拿到了 TS worker（通用 worker 里没有 TypeScriptWorker，会导致补全永久卡住）
  expect(result.typescript).toBe(1)
  expect(result.editor).toBe(0)
}, 60_000)

it('javascript 的 label 同样给 TS worker（同一份语言服务）', async () => {
  const env = await environment()

  const result = construct(env, 'javascript')
  expect(result.typescript).toBe(1)
  expect(result.editor).toBe(0)
}, 60_000)

it('其它 label 仍然给通用 editor worker（差异计算等）', async () => {
  const env = await environment()

  const result = construct(env, 'editorWorkerService')
  expect(result.editor).toBe(1)
  expect(result.typescript).toBe(0)
}, 60_000)

it('同一个 label 每次都给新实例（不能复用同一个 worker 对象）', async () => {
  const env = await environment()

  const first = construct(env, 'typescript')
  const second = construct(env, 'typescript')
  expect(first.worker).not.toBe(second.worker)
  // 两次都真的 new 了：monaco 自己管生命周期，复用实例会串台
  expect(first.typescript + second.typescript).toBe(2)
}, 60_000)
