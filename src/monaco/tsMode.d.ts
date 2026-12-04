/**
 * Monaco 的 `tsMode.js` 缺类型声明 —— 这里只补**本仓库用得到**的那几个导出。
 *
 * 为什么要单独一个 `.d.ts`：`declare module '…' { … }` 写在 `.ts` 里会被当成模块**增强**，
 * 而这个模块在磁盘上是「存在但无类型」的裸 `.js`，TS 直接拒（TS2665
 * 「resolves to an untyped module … which cannot be augmented」）。只有环境声明
 * （ambient，即 `.d.ts` 且文件里没有顶层 import/export）才能为它建一份新声明。
 *
 * ⚠️ 故意**不**照抄整个模块（它导出十几个 Adapter）：一份没人维护的镜像比没有更容易骗人，
 *    真要别的成员时从 `monaco-editor/languages/features/typescript/register.js` 拿，
 *    或在这里按需补一两行。
 */
declare module 'monaco-editor/languages/features/typescript/tsMode.js' {
  /** 把 TS 的 provider 接到指定 defaults 上（只在 worker 体检通过后调，见 `tsService.ts`） */
  export function setupTypeScript(defaults: unknown): void
  /** `setupTypeScript` 没跑过时 reject `"TypeScript not registered!"`（守卫用例的判据） */
  export function getTypeScriptWorker(): Promise<unknown>

  /**
   * 一个拥有自己 worker 的语言服务管理器。
   *
   * 为什么需要它：体检必须在 `setupTypeScript` **之前**做（注册了 provider 才体检就晚了 ——
   * 体检不过时那个 provider 已经拆不掉，见 `tsService.ts` 文件头）。而 `WorkerManager`
   * 是唯一能「只起 worker、不注册 provider」的入口（`setupMode` 内部就是先 new 它）。
   */
  export class WorkerManager {
    constructor(modeId: string, defaults: unknown)
    /** 握手 + 同步模型；worker 起不来时**永不 resolve**（调用方必须自己加超时） */
    getLanguageServiceWorker(
      ...resources: unknown[]
    ): Promise<{
      getCompletionsAtPosition(uri: string, offset: number): Promise<unknown>
    }>
    /** terminate 自己起的 worker */
    dispose(): void
  }
}
