// @vitest-environment jsdom
/**
 * **worker 体检不过时，TS 的 provider 一个都不能注册** —— 守「补全面板一定有建议」这条不变式。
 *
 * ## 为什么这是「面板不弹」的关键
 * monaco 聚合补全 provider 的写法是（`editor/contrib/suggest/browser/suggest.js:188`）：
 *
 * ```js
 * for (const providerGroup of registry.orderedGroups(model)) {
 *   await Promise.all(providerGroup.map(async (p) => { try { … } catch { onUnexpectedExternalError(err) } }))
 *   if (didAddResult) break
 * }
 * ```
 *
 * 同一语言上注册的 provider **score 全是 10**（`languageSelector.js`：只有 `exclusive` 能突破），
 * 所以 TS 的 `SuggestAdapter` 与自有补全表**必然同组**；而 `Promise.all` 只在**抛错**时被兜住，
 * **永不 resolve 的 Promise 会把整组吊死** —— 连自有表已经算好的建议也一起交白卷，
 * 控制台一句错都不报。worker 真的会这样：`editorWorkerService.js` 的 `await proxy.$ping()`
 * **没有超时**，worker 起不来时既不 resolve 也不 reject。
 *
 * 所以不变式是：**体检不过 → 不调 `setupTypeScript` → TS 的 provider 根本不存在**，
 * 补全面板就只剩自有补全表（同步、永远算得出来）。
 *
 * ## 怎么守
 * 唯一可观测的证据在 `tsMode.js`：`setupMode` 执行时才把 `typeScriptWorker` 赋值；
 * 没执行过的话 `getTypeScriptWorker()` 直接 reject `"TypeScript not registered!"`。
 * 这个赋值是同步的，jsdom 里也能验（不需要真跑 Worker）。
 *
 * ⚠️ 只能验到这一步：jsdom 没有真 Worker（`ts.worker` 起不来 → 体检必然超时 → `'broken'`），
 *    「体检通过 → 注册 + TS 给补全」那一半靠 `.tmp/preview` 预览台在真浏览器里验
 *    （正常模式 rows=10 且带 `HookRequestInput.x: T` 详情；`?hang=1` rows=0 的话就是回归）。
 */
import { beforeAll, expect, it } from 'vitest'

beforeAll(async () => {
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
  /**
   * jsdom 没有 `Worker`。Monaco 建模型 / 加载语言服务时会**懒建 worker**
   *（`setupMonaco` 的 `getWorker`），不桩就会向外抛一个异步 `ReferenceError`，
   * 被 vitest 记成 unhandled error（单独跑也能让命令 exit 1）。
   * 这里给的空壳**不会回消息** —— 正是「worker 起不来」这个故障形态本身。
   */
  ;(globalThis as any).Worker = class {
    onmessage: ((event: MessageEvent) => void) | null = null
    onerror: ((event: unknown) => void) | null = null
    constructor() {}
    postMessage() {}
    terminate() {}
    addEventListener() {}
    removeEventListener() {}
  }
  // `tsMode.js` 间接引到的模块在加载时会摸这两个（jsdom 没实现）
  ;(document as any).queryCommandSupported = () => false
  ;(document as any).queryCommandEnabled = () => false
  ;(document as any).execCommand = () => false
  // Monaco 用 offsetWidth / clientWidth 算布局，jsdom 恒为 0
  for (const [prop, value] of [
    ['offsetWidth', 600],
    ['offsetHeight', 300],
    ['clientWidth', 600],
    ['clientHeight', 300],
  ] as const) {
    Object.defineProperty(HTMLElement.prototype, prop, {
      configurable: true,
      get: () => value,
    })
  }
}, 60_000)

it('worker 体检不过时 TS 的 provider 不注册（面板交给自有补全表）', async () => {
  // 1. 先建一个 typescript 模型 —— 这一步正是「消耗掉 onLanguage 唯一一次触发」的动作，
  //    必须排在 acquire 之前，否则用例验不到真实时序。
  const { monaco } = await import('@/monaco/setupMonaco')
  const model = monaco.editor.createModel('const a = 1', 'typescript')
  expect(model.getLanguageId()).toBe('typescript')

  // 2. 懒加载语言服务（真实场景就是打开 hook 编辑器）
  const {
    acquireTsTypeCheck,
    isTsTypeCheckLoaded,
    isTsTypeCheckReady,
    releaseTsTypeCheck,
    tsTypeCheckHealthForTest,
  } = await import('@/monaco/tsService')
  try {
    // 模块加载成功（返回值只代表这个）
    expect(await acquireTsTypeCheck()).toBe(true)
    expect(isTsTypeCheckLoaded()).toBe(true)

    /**
     * 3. 决定性断言：体检不过 → `setupTypeScript` 没跑 → `typeScriptWorker` 没赋值。
     *
     * 这就是「面板一定弹」的保证：TS 连 provider 都不存在，`Promise.all` 里没有那个
     * 永不 resolve 的成员，自有补全表算多少就显示多少。
     *
     * ⚠️ 不要为了「让用例好看」把它改成 resolves —— 那是把事故重新装回去。
     */
    expect(tsTypeCheckHealthForTest()).toBe('broken')
    expect(isTsTypeCheckReady()).toBe(false)

    const mode = (await import(
      'monaco-editor/languages/features/typescript/tsMode.js'
    )) as unknown as { getTypeScriptWorker(): Promise<unknown> }
    await expect(mode.getTypeScriptWorker()).rejects.toBe('TypeScript not registered!')
  } finally {
    releaseTsTypeCheck()
    model.dispose()
  }
}, 60_000)
