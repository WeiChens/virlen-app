// @vitest-environment jsdom
/**
 * 补全面板**真的能弹**（jsdom 里真建一个 Monaco 实例跑一遍）。
 *
 * 为什么要有这条重活：补全的失败方式全是静默的 —— 选项不对、贡献没注册、DI 单例晚注册，
 * 表现都只是「按 Ctrl+Space 什么都没发生」，而且错误只以异步 `[createInstance] ... depends on
 * UNKNOWN service` 的形式打在控制台。源码级/单元级断言（`hook-completions.test.ts`）抓不到这类回归。
 *
 * ⚠️ 守的是一个真踩过的坑：`SuggestController` 依赖 DI 单例 `ISuggestMemories`，它由
 *    `monaco/editor/contrib/suggest/browser/suggestMemory.js` 注册，必须早于 `StandaloneServices`
 *    首次初始化（`setupMonaco` 里的 `defineTheme` 就会触发）。这行已挂在 `setupMonaco` 顶部，
 *    谁把它挪走，这条用例立刻变红。
 *
 * 环境的坑：jsdom 没有布局与 canvas，Monaco 建实例前要补 CSS.escape / ResizeObserver / 量宽，
 * canvas 要给一个空实现的 2D context（否则异步抛 `fillStyle of null`，被 vitest 记成 unhandled error）。
 */
import { afterAll, beforeAll, expect, it } from 'vitest'
import type * as MonacoNs from 'monaco-editor'

let monaco: typeof import('@/monaco/setupMonaco').monaco
let editor: MonacoNs.editor.IStandaloneCodeEditor | null = null
let container: HTMLDivElement | null = null

/** 空实现的 2D context：Monaco 只是画装饰，用例不关心像素 */
const STUB_CONTEXT = {
  fillStyle: '',
  strokeStyle: '',
  lineWidth: 1,
  font: '',
  globalAlpha: 1,
  save() {},
  restore() {},
  clearRect() {},
  fillRect() {},
  strokeRect() {},
  fillText() {},
  strokeText() {},
  measureText: (text: string) => ({ width: text.length * 6 }),
  beginPath() {},
  closePath() {},
  moveTo() {},
  lineTo() {},
  stroke() {},
  fill() {},
  arc() {},
  rect() {},
  translate() {},
  scale() {},
  setTransform() {},
  createLinearGradient: () => ({ addColorStop() {} }),
  createImageData: (width: number, height: number) => ({
    width,
    height,
    data: new Uint8ClampedArray(Math.max(4, width * height * 4)),
  }),
  // Monaco 的光标绘制会读写像素：`data` 必须是真数组（它调 .set），空数组不够
  getImageData: (_x: number, _y: number, width: number, height: number) => ({
    width,
    height,
    data: new Uint8ClampedArray(Math.max(4, width * height * 4)),
  }),
  putImageData() {},
  drawImage() {},
  setLineDash() {},
  clip() {},
  ellipse() {},
  bezierCurveTo() {},
  quadraticCurveTo() {},
  roundRect() {},
  resetTransform() {},
}

// hookTimeout 放宽：全量并发下光转译 + 加载 monaco 就可能超 10s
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
  HTMLCanvasElement.prototype.getContext = (() => STUB_CONTEXT) as never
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

  // 必须先加载 setupMonaco（注册主题与服务），再加载补全表（注册 provider）
  ;({ monaco } = await import('@/monaco/setupMonaco'))
  await import('@/ui/pages/Settings/hook-completions')
}, 60_000)

afterAll(() => {
  editor?.dispose()
  container?.remove()
})

const rows = () =>
  Array.from(document.querySelectorAll('.suggest-widget .monaco-list-row')).map((node) =>
    (node.textContent || '').trim(),
  )

it('在 req. 之后触发补全，面板里出现 req 的成员', async () => {
  container = document.createElement('div')
  document.body.appendChild(container)
  editor = monaco.editor.create(container, {
    value: 'function onRequest(req) {\n  req.\n}',
    language: 'javascript',
    // 与 CodeEditor 的 `suggest` 分支同一组选项（那边改了口径这里也要跟）
    quickSuggestions: { other: true, comments: false, strings: false },
    suggestOnTriggerCharacters: true,
    wordBasedSuggestions: 'off',
    automaticLayout: false,
  })
  expect(editor.getModel()?.getLanguageId()).toBe('javascript')
  // 贡献注册成功才拿得到这个 action
  const trigger = editor.getAction('editor.action.triggerSuggest')
  expect(trigger).toBeTruthy()

  editor.setPosition({ lineNumber: 2, column: 7 })
  editor.focus()
  await trigger!.run()
  await new Promise((resolve) => setTimeout(resolve, 300))

  const labels = rows()
  expect(document.querySelector('.suggest-widget')).not.toBeNull()
  expect(labels.join(' | ')).toContain('sessionId')
  expect(labels.join(' | ')).toContain('messageCount')
  // ⚠️ `messages` 已不在契约内（快照只给条数，见 hooks/input.rs）：补全绝不能建议用户
  //    写一个引擎会忽略、而且体积随上下文膨胀的字段。
  expect(labels.some((label) => label.startsWith('messages'))).toBe(false)
  // 成员位置不该再出现顶层补丁字段（那会插出一条错的属性访问）
  expect(labels.some((label) => label.startsWith('onRequest'))).toBe(false)
}, 60_000)

/** 在给定文本 / 光标处唤起一次补全，返回面板里的行文本 */
async function suggestFor(text: string, position: { lineNumber: number; column: number }) {
  const target = editor ??
    monaco.editor.create(container ?? document.body.appendChild(document.createElement('div')), {
      language: 'javascript',
      quickSuggestions: { other: true, comments: false, strings: false },
      suggestOnTriggerCharacters: true,
      wordBasedSuggestions: 'off',
      automaticLayout: false,
    })
  editor = target
  target.setValue(text)
  target.setPosition(position)
  target.focus()
  await target.getAction('editor.action.triggerSuggest')!.run()
  await new Promise((resolve) => setTimeout(resolve, 300))
  return rows().join(' | ')
}

it('多级成员：`res.response.` 之后能补到正文 text（以前只到 toolCallCount）', async () => {
  const shown = await suggestFor('function onResponse(res) {\n  res.response.\n}', {
    lineNumber: 2,
    column: 16,
  })
  expect(shown).toContain('text')
  expect(shown).toContain('toolCallCount')
  expect(shown).toContain('usage')
}, 60_000)

it('注释里唤补全：一项都不弹（真 Monarch 分词，不是测试桩）', async () => {
  const shown = await suggestFor('// req.\nfunction onRequest() {\n}', {
    lineNumber: 1,
    column: 8,
  })
  expect(shown).toBe('')
}, 60_000)
