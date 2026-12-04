/**
 * Monaco 的 **TypeScript 语言服务**（按需加载）—— hook 脚本编辑器的「真红线」。
 *
 * ## 为什么要单独一个模块
 * `setupMonaco.ts` 是**精简**构建：只有 Monarch 高亮，没有语言服务 worker。而 hook 脚本现在写的是
 * TS，用户需要的是「`req.sesionId` 立刻标红」这种语义诊断 —— 那只能靠 TS 自己的语言服务。
 *
 * 代价与取舍（都是量过的）：
 * - 主线程只多 `register.js`(~8KB) + `tsMode.js`(~4KB) + `languageFeatures.js`(~29KB)；
 * - 重的 `typescriptServices.js`(8.8MB) + `lib.js`(3.1MB) 全在 **worker** 里
 *   （`workerManager.js` 用 `new Worker(new URL('ts.worker.js', import.meta.url))` 起，
 *   Vite 会把它 emit 成独立 chunk），所以**只有真的打开 hook 编辑器才会下载/启动它**。
 *
 * ## 三条纪律
 * 1. **懒加载**：`import()` 而不是顶层 import —— 否则打开应用就多一个 12MB 的 chunk 预热。
 * 2. **必须手动 `setupTypeScript`**（⚠️ 最容易静默失效的一步，见下）。
 * 3. **按需开启**：语言服务的 `diagnosticsOptions` 是**全局**的（一个 TS 程序管所有 TS 模型），
 *    所以默认全关；只有 hook 编辑器挂载期间才打开（引用计数，关掉就复位）。否则预览里那些
 *    「有 import 但没有 tsconfig」的 `.ts` 文件会满屏红线。
 * 4. **JS 模式的 provider 全关**：hook 脚本一律用 `typescript` 语言；若放任 `javascriptDefaults`
 *    注册一整套 provider，任何 `.js` 模型的一次补全都会把 12MB 的 worker 拉起来。
 *
 * ## ⚠️ 为什么必须手动 `setupTypeScript`
 *
 * `register.js` 里只有这一处调用：
 *
 * ```js
 * languages.onLanguage('typescript', () => getMode().then((m) => m.setupTypeScript(typescriptDefaults)))
 * ```
 *
 * 而 `onLanguage` 的实现（`standaloneLanguages.js`）是：
 *
 * ```js
 * languageService.onDidRequestRichLanguageFeatures((id) => {
 *   if (id === languageId) { disposable.dispose(); callback() }   // ← 只触发一次
 * })
 * ```
 *
 * 而 `LanguageService.requestRichLanguageFeatures` 里有一道
 * `if (!this._requestedRichLanguages.has(languageId))` —— **同一语言整个进程只 fire 一次**。
 *
 * 本模块是**懒加载**的：`import()` 执行到 `register.js` 并注册 `onLanguage` 时，
 * `CodeEditor` 早把 typescript 模型建出来了（那次创建已把 `typescript` 标记为已请求富特性）。
 * 于是 `onLanguage` **永远不会再触发** → `setupTypeScript` 从不执行 → provider 一个都没注册：
 * 补全不弹、悬浮无内容、**一条红线也没有**，而且控制台一句错都不报。
 *
 * 判断依据就在 `tsMode.js`：`getTypeScriptWorker()` 会直接 reject `"TypeScript not registered!"`。
 * 所以这里自己接管这个顺序：**先体检 worker，通过了才调 `setupTypeScript`**（理由见下）。
 *
 * ## ⚠️ 为什么体检必须排在注册之前（用户报过两次「补全面板不弹」的真凶）
 *
 * monaco 聚合各 provider 的写法是（`editor/contrib/suggest/browser/suggest.js:188`）：
 *
 * ```js
 * for (const providerGroup of registry.orderedGroups(model)) {
 *   await Promise.all(providerGroup.map(async (provider) => { try { … } catch { onUnexpectedExternalError(err) } }));
 *   if (didAddResult) break;
 * }
 * ```
 *
 * 两个致命细节：
 *  ① 同一语言上调 `registerCompletionItemProvider` 的 provider **score 全是 10**
 *    （`languageSelector.js` 里只有 `exclusive` 能突破）→ TS 的 `SuggestAdapter` 与自有补全表
 *    **必然同组**，靠「谁更具体」排不开；
 *  ② `Promise.all` 只在**抛错**时被 catch 兜住 —— **永不 resolve 的 Promise 会把整组一起吊死**，
 *    连同一组里已经算好的自有补全表也拿不回来，且控制台**一句错都没有**。
 *
 * 而 worker 真的会永不回话：`editorWorkerService.js` 里 `await proxy.$ping()` **没有超时**，
 * worker 脚本被拦 / 404 / 起不来时它既不 resolve 也不 reject。
 *
 * 所以「注册 TS provider + 用 yieldTo 兜底」这个组合是错的：TS 一挂，兜底表被拖着一起交白卷
 *（`?hang=1` 预览台可复现：面板 visible 但 rows=0，控制台干净）。
 * 正确做法是**把注册做成有条件的**：worker 体检不过就一个 provider 都不注册，
 * 补全面板就只剩自有补全表 —— 那条路是同步的，永远算得出来。
 *
 * ⚠️ 声明注入用 `addExtraLib(..., 'file:///virlen-hooks.d.ts')`：文件名**必须**以 `.d.ts` 结尾，
 *    否则 TS 把它当实现文件，`declare const virlen` 之类的全局声明不生效（而且会在每个模型里报重复）。
 * ⚠️ 类型里没有 `virlen` 之外的宿主 API：QuickJS 里没有 fs / 定时器 / DOM（见 `domain/hooks/script-types.ts`）。
 */
import { monaco } from './setupMonaco'
import { HOOK_SCRIPT_DTS, HOOK_SCRIPT_DTS_FILE } from '@/domain/hooks/script-types'

/** 语言服务模块导出的两个 defaults（`monaco.languages.typescript` 在精简构建里不存在） */
interface LanguageServiceDefaults {
  addExtraLib(content: string, filePath?: string): { dispose(): void }
  setCompilerOptions(options: Record<string, unknown>): void
  setDiagnosticsOptions(options: Record<string, unknown>): void
  setModeConfiguration(configuration: Record<string, boolean>): void
}

interface TsModule {
  typescriptDefaults: LanguageServiceDefaults
  javascriptDefaults: LanguageServiceDefaults
}

/**
 * 编译选项。
 *
 * `strict: true` 是刻意的：脚本要「强类型」，隐式 any 就该报出来。
 * 但要配套三件事，否则正常写法也会被标红：`noUnusedLocals/Parameters` 关掉、
 * `skipLibCheck` 打开、`allowNonTsExtensions` 打开（模型 URI 没有 `.ts` 后缀）。
 */
const COMPILER_OPTIONS: Record<string, unknown> = {
  allowNonTsExtensions: true,
  target: 99, // ESNext（QuickJS 支持 ES2020+，不做降级）
  module: 99, // ESNext
  strict: true,
  noImplicitAny: true,
  strictNullChecks: true,
  noUnusedLocals: false,
  noUnusedParameters: false,
  skipLibCheck: true,
  // 脚本没有模块系统：不让 TS 去磁盘找 node_modules（worker 里也没有 fs）
  types: [],
}

/** 诊断全关（默认态：`hooks` 编辑器没打开时，别的 `.ts` 模型不该被这套规则管） */
const DIAGNOSTICS_OFF: Record<string, unknown> = {
  noSemanticValidation: true,
  noSyntaxValidation: true,
  noSuggestionDiagnostics: true,
  onlyVisible: false,
}

/** 诊断打开（只看可见模型：一个 hook 编辑器在屏幕上，没必要扫全程序的模型） */
const DIAGNOSTICS_ON: Record<string, unknown> = {
  noSemanticValidation: false,
  noSyntaxValidation: false,
  // 「这个变量没被使用」这类建议不是错误，标红只会让人以为脚本有问题
  noSuggestionDiagnostics: true,
  onlyVisible: true,
}

/** JS 模式一整套 provider 全关（见文件头第 3 条） */
const JS_MODE_OFF: Record<string, boolean> = {
  completionItems: false,
  hovers: false,
  documentSymbols: false,
  definitions: false,
  references: false,
  documentHighlights: false,
  rename: false,
  diagnostics: false,
  documentRangeFormattingEdits: false,
  signatureHelp: false,
  onTypeFormattingEdits: false,
  codeActions: false,
  inlayHints: false,
}

let loading: Promise<TsModule> | null = null
let ready: TsModule | null = null
/** 有几个 hook 编辑器正在用（引用计数：最后一个卸载时才关诊断） */
let holders = 0
/** 是否已经手动 setup 过 provider（`tsMode.setupTypeScript` 只能跑一次，见 `settleTypeScriptMode`） */
let modeSettled = false

/**
 * worker 体检的**死线**（ms）。
 *
 * 为什么必须有：worker 起不来时 `editorWorkerService` 里的 `await proxy.$ping()` **没有超时**，
 * 那个 Promise 会永远 pending —— 不是 reject，`try/catch` 一个字都抓不到。
 * 唯一能发现它的办法是自己下一个超时。
 *
 * 给 6s 而不给 2s：首次体检要等 worker 把 8MB 的 `typescriptServices.js` 读进来，
 * 慢机器上 3–5s 很常见，卡太紧会把**能用的**环境下判成 broken（那就白丢红线了）。
 */
const WORKER_PROBE_TIMEOUT_MS = 6000

/**
 * 体检最多试几次（每次 `acquireTsTypeCheck` 算一次机会）。
 *
 * 为什么要重试：体检现在决定「TS 的 provider 注不注册」。如果一台慢机器首次冷启动超时，
 * 一次性判死就等于这个会话永远没有红线 —— 用户关掉再打开编辑器就该再给一次机会。
 * 但不能无限试：一条真的挂死的 worker 每试一次都要白等 `WORKER_PROBE_TIMEOUT_MS`。
 */
const MAX_PROBE_ATTEMPTS = 2

/**
 * 语言服务**真能用**吗（不只是模块加载完）。
 *
 * 三态：`'pending'` 还在体检 → `'ok'` worker 通了 → `'broken'` 起不来/超时。
 * `isTsTypeCheckReady()` 只有在 `'ok'` 时才为 true。
 */
type TsHealth = 'pending' | 'ok' | 'broken'
let health: TsHealth = 'pending'
/** 正在跑的体检（并发 acquire 共用一次，不重复起 worker） */
let probing: Promise<void> | null = null
/** 体检尝试过的次数 */
let probeAttempts = 0

/** `tsMode.setupTypeScript` 的类型（动态 import，只拿用得到的那一个） */
type SetupTypeScript = (defaults: LanguageServiceDefaults) => void

/**
 * 把 TS 的 provider 接上。**只在 worker 体检通过后调**（`ensureLanguageService`）。
 *
 * 两件事必须同时成立才调它：
 *  ① `register.js` 靠 `languages.onLanguage('typescript')` 跑 `setupTypeScript`，而那个事件
 *    在同一语言上**只 fire 一次**（`_requestedRichLanguages` 是永不清空的 Set）—— 我们懒加载时
 *    它早被 `CodeEditor` 的首次建模消耗掉了。不手动调，补全 / 悬浮 / 诊断全是空的，而且**不报错**。
 *  ② 但注册了就得能用：worker 永不回话时，TS 的 `SuggestAdapter` 会让整组 provider 的
 *    `Promise.all` 永不完成，自有补全表也一起死（文件头有完整推导）。
 *
 * 幂等性由 `modeSettled` 自己保证（重复注册会多出一整套 provider）。
 */
async function settleTypeScriptMode(ts: TsModule): Promise<void> {
  if (modeSettled) return
  modeSettled = true
  const mode = (await import(
    'monaco-editor/languages/features/typescript/tsMode.js'
  )) as unknown as { setupTypeScript: SetupTypeScript }
  mode.setupTypeScript(ts.typescriptDefaults)
}

/** `tsMode.WorkerManager` 的实例形状（只列用得到的两个方法） */
interface TsWorkerManager {
  /** 握手 + 同步给定模型，返回**已完成握手**的服务代理 */
  getLanguageServiceWorker(...resources: unknown[]): Promise<TsWorkerService>
  dispose(): void
}

/** worker 里的 TS 语言服务代理（只列体检用到的那一个方法） */
interface TsWorkerService {
  getCompletionsAtPosition(uri: string, offset: number): Promise<unknown>
}

/** `getTypeScriptWorker()` 返回的那个「传模型 uri 拿服务」的客户端 */
interface TsWorkerClient {
  (uri: unknown): Promise<TsWorkerService>
}

/**
 * setup 之后**预热** provider 自己那条 client。
 *
 * 为什么要预热：体检用的是另一个临时 WorkerManager（用完就 dispose），provider 这条 client
 * 还是冷的 —— 然后第一次补全 / 悬浮 / 红线都要等 worker 把 8MB 的 `typescriptServices.js`
 * 读进来（实测 1–3s）。预热就是把这段等待挤到用户还没动手之前。
 *
 * 不 await、不抛：这只是优化，预热失败不影响任何功能（下面那层才是真正的判据）。
 */
function warmUpTypeScript(): void {
  void (async (): Promise<void> => {
    const mode = (await import(
      'monaco-editor/languages/features/typescript/tsMode.js'
    )) as unknown as { getTypeScriptWorker(): Promise<TsWorkerClient> }
    const client = await mode.getTypeScriptWorker()
    const model = monaco.editor.createModel('const warm = 1\n', TS_LANGUAGE_ID)
    try {
      const service = await client(model.uri)
      await service.getCompletionsAtPosition(model.uri.toString(), 10)
    } finally {
      model.dispose()
    }
  })().catch((): void => undefined)
}

/**
 * 探一次 worker：真的让它算一次补全。
 *
 * 实现上**自己 new 一个 `WorkerManager`**（`tsMode.js` 导出了它），而不是先 `setupTypeScript`
 * 再问 `getTypeScriptWorker()` —— 因为在体检结果出来之前，**一个 provider 都不能注册**
 *（理由见文件头「为什么体检必须排在注册之前」）。这个 manager 是临时的，用完就 dispose
 *（它会 terminate 掉自己起的 worker）。
 *
 * 任何异常 / 超时都判 `'broken'`（不抛）。
 */
async function probeWorker(ts: TsModule): Promise<TsHealth> {
  const mode = (await import(
    'monaco-editor/languages/features/typescript/tsMode.js'
  )) as unknown as {
    WorkerManager: new (
      modeId: string,
      defaults: LanguageServiceDefaults,
    ) => TsWorkerManager
  }
  // 造一份真模型：worker 要把它同步过去才算得出补全
  const model = monaco.editor.createModel('const probe = 1\n', TS_LANGUAGE_ID)
  const manager = new mode.WorkerManager(TS_LANGUAGE_ID, ts.typescriptDefaults)
  let timer: ReturnType<typeof setTimeout> | null = null
  /** 超时后让出：worker 可能永远不回，不能等它 */
  const timeout = new Promise<TsHealth>((resolve) => {
    timer = setTimeout(() => resolve('broken'), WORKER_PROBE_TIMEOUT_MS)
  })
  const work = (async (): Promise<TsHealth> => {
    const service = await manager.getLanguageServiceWorker(model.uri)
    await service.getCompletionsAtPosition(model.uri.toString(), 10)
    return 'ok'
  })()
  try {
    return await Promise.race([work, timeout])
  } catch (e) {
    console.warn('[monaco] TypeScript worker 不可用，补全只用内置补全表（也没有红线）:', e)
    return 'broken'
  } finally {
    if (timer) clearTimeout(timer)
    // work 若在超时后才 reject，别让它变成 unhandled rejection
    void work.catch((): void => undefined)
    model.dispose()
    manager.dispose()
  }
}

/**
 * 体检 + **按结果决定要不要注册 TS 的 provider**。
 *
 * 幂等：并发 acquire 共用一次体检；已经 `'ok'` 并 setup 过就直接返回。
 * `'broken'` 时保留重试机会（`MAX_PROBE_ATTEMPTS`），因为下次打开编辑器可能是另一台机器状态
 *（首次冷启动慢 / 临时被拦）。
 */
async function ensureLanguageService(ts: TsModule): Promise<void> {
  if (modeSettled) return
  if (probing) return probing
  probing = (async (): Promise<void> => {
    probeAttempts += 1
    const result = await probeWorker(ts)
    if (result !== 'ok') {
      health = 'broken'
      return
    }
    // ⚠️ 只有体检通过才注册：否则 TS 的 `SuggestAdapter` 会永挂，把自有补全表一起拖死
    await settleTypeScriptMode(ts)
    // provider 那条 client 还是冷的，马上去暖（不 await：不拖输入，也不拖红线）
    warmUpTypeScript()
    /**
     * ⚠️ `health` 必须在**注册完成之后**才置 `ok`。
     *
     * 否则有一个可以稳定复现的空面板竞态：health 先变 ok → 外面那些「等 ready 再触发补全」
     * 的代码（预览台探针 / 用户手速）立刻开弹 → 但 `setupTypeScript` 里还有一次动态 import
     * 没跑完，TS 的 provider 尚未注册，而自有补全表已经因为「ok 就让位」交白卷 → 0 条。
     */
    health = 'ok'
  })()
  try {
    await probing
  } finally {
    // ok → 不再体检；broken → 允许下一次 acquire 重试
    if (health !== 'ok' || probeAttempts >= MAX_PROBE_ATTEMPTS) {
      probing = null
    }
  }
}

/** 模块加载 + 一次性配置（幂等：并发 acquire 只加载一次） */
function loadLanguageService(): Promise<TsModule> {
  if (!loading) {
    loading = import('monaco-editor/languages/features/typescript/register.js').then(
      async (module) => {
        const ts = module as unknown as TsModule
        // 顺序有讲究：先关 JS 的 provider（`onLanguage` 的 setup 可能马上就跑），再配 TS。
        ts.javascriptDefaults.setModeConfiguration(JS_MODE_OFF)
        ts.typescriptDefaults.setCompilerOptions(COMPILER_OPTIONS)
        ts.typescriptDefaults.setDiagnosticsOptions(DIAGNOSTICS_OFF)
        // 注入 hook API 的全局声明：`virlen.*` / 六个入口 / 快照与补丁形状
        ts.typescriptDefaults.addExtraLib(HOOK_SCRIPT_DTS, HOOK_SCRIPT_DTS_FILE)
        // ⚠️ 这里**不能** setup：体检没过就装 provider，TS 那个永不返回的补全
        //    会把自有补全表一起拖死（见文件头）。setup 在 `ensureLanguageService` 里按体检结果做。
        ready = ts
        return ts
      },
    )
  }
  return loading
}

/**
 * 开始使用类型检查（hook 编辑器挂载时调）。可重入。
 *
 * 失败不抛：语言服务加载不出来（离线 / worker 被拦）时，编辑器仍要能正常写字 ——
 * 那时候退化成「只有高亮 + 自有补全」，与改造前一致。
 *
 * ⚠️ 返回值是「模块加载成功」，**不代表补全/红线能用**：那看 `isTsTypeCheckReady()`
 *    （要等 worker 体检通过）。体检不过时本函数仍返回 true —— 这种情形下 TS 的 provider
 *    一个都不会注册，界面只是安静地退化成「高亮 + 自有补全表」，不报错也不卡输入。
 */
export async function acquireTsTypeCheck(): Promise<boolean> {
  holders += 1
  try {
    const ts = await loadLanguageService()
    if (holders > 0) {
      ts.typescriptDefaults.setDiagnosticsOptions(DIAGNOSTICS_ON)
    }
    /**
     * 体检 + 按结果注册 provider。
     *
     * 这里是 **await** 的（以前是 `void`）：注册与否取决于体检结果，不再只是「可以晚点得到答案」。
     * 调用方（`CodeEditor`）走的是 `void acquireTsTypeCheck()`，所以不阻塞输入；
     * 体检期间（`'pending'`）TS 一个 provider 都没注册，补全面板由自有补全表盖章。
     */
    await ensureLanguageService(ts)
    return true
  } catch (e) {
    // 只吞掉「加载失败」：编辑器不该因为诊断能力不可用而白屏
    console.warn('[monaco] TypeScript 语言服务加载失败，脚本仍可编辑，但没有类型诊断:', e)
    health = 'broken'
    return false
  }
}

/** 结束使用（卸载时调）。引用计数归零 → 关掉全局诊断，避免影响其它 TS 模型 */
export function releaseTsTypeCheck(): void {
  holders = Math.max(0, holders - 1)
  if (holders === 0 && ready) {
    ready.typescriptDefaults.setDiagnosticsOptions(DIAGNOSTICS_OFF)
  }
}

/** 仅测试用：复位加载状态、体检状态与引用计数 */
export function resetTsTypeCheckForTest(): void {
  holders = 0
  ready = null
  loading = null
  modeSettled = false
  health = 'pending'
  probing = null
  probeAttempts = 0
}

/** 当前有几个使用方（仅测试用） */
export function tsTypeCheckHoldersForTest(): number {
  return holders
}

/** 当前健康状态（仅测试用） */
export function tsTypeCheckHealthForTest(): TsHealth {
  return health
}

/**
 * 语言服务**真能用**吗 —— 自有补全表要不要让位就看它。
 *
 * 三态里只有 `'ok'` 算数：
 * - `'pending'`（体检中）：**不让**。此时 TS 的 provider 还没注册，让位就等于面板空着。
 * - `'broken'`（worker 起不来 / 超时）：**不让**，TS 的 provider 根本不会被注册（见
 *   `ensureLanguageService`），全靠自有表。
 *
 * ⚠️ 不要改回「模块加载好就算 ready」：那正是那个 bug 的形状 ——
 *    模块加载是同步能成功的，worker 却可能永远不回应。
 * ⚠️ 也不要改成「只要不是 broken 就让位」：`'pending'` 时 TS 还没注册，让位 = 面板空。
 */
export function isTsTypeCheckReady(): boolean {
  return ready !== null && health === 'ok'
}

/**
 * 语言服务模块是否已加载完（不判断 worker 是否可用）。
 *
 * 给「只在服务就绪时才做额外的活」这类场景用；**不要**拿它做 `yieldTo` 的判据。
 */
export function isTsTypeCheckLoaded(): boolean {
  return ready !== null
}

/** Monaco 的 TS 语言服务的语言 id（hook 脚本用的就是这个） */
export const TS_LANGUAGE_ID = 'typescript'

/**
 * 一批标记里有几处**错误**（Warning / Hint 不算）。
 *
 * 为什么要单独一个函数：`@monaco-editor/react` 的 `onValidate` 回调会在每次变化时给一批标记，
 * 而界面只想要一个数（“3 处类型错误”）—— 把 `MarkerSeverity` 的魔法数字留在这一处。
 */
export function countErrorMarkers(markers: readonly { severity: number }[] | null): number {
  if (!markers) return 0
  return markers.filter((marker) => marker.severity === monaco.MarkerSeverity.Error).length
}
