// @vitest-environment node
/**
 * CodeEditor 的高度链条：`.code-editor` → `.code-editor-surface` → Monaco 的 `<section>`。
 *
 * `<section>` 的 height 是 `@monaco-editor/react` 的**内联**样式，取自组件的 `height` 属性
 *（文件面板传的是 `"100%"`）。中间那层 `.code-editor-surface` 若不给高度，百分比按 auto 算，
 * 编辑器就被压成 0 高：**整块空白、控制台一声不响**（2026-12 全屏编辑那次改动踩过）。
 *
 * 这里不渲染（jsdom 里没有 Monaco），直接对源码做两条结构断言 —— 同 `code-editor-find.test.ts`。
 */
import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'

const COMPONENT = 'src/ui/components/code-editor/CodeEditor.tsx'
const SCSS = 'src/ui/components/code-editor/style.scss'
const PANEL = 'src/ui/pages/chat/components/workspace-file/index.tsx'

/** 取某个选择器的第一条规则体（够用：本文件的规则都不嵌套同名选择器） */
function ruleBody(scss: string, selector: string): string {
  const at = scss.indexOf(`${selector} {`)
  expect(at, `找不到 ${selector} 规则`).toBeGreaterThan(-1)
  return scss.slice(at, scss.indexOf('}', at))
}

it('编辑器高度仍由调用方透传给 Monaco（全屏才是 100%）', () => {
  expect(readFileSync(COMPONENT, 'utf8')).toContain(
    "height={fullscreen ? '100%' : height}",
  )
})

it('.code-editor-surface 把高度原样传下去（漏了 = 文件面板的编辑器塌成 0 高、全空白）', () => {
  expect(ruleBody(readFileSync(SCSS, 'utf8'), '.code-editor-surface')).toMatch(
    /^\s*height:\s*100%;/m,
  )
})

it('文件面板正是靠百分比撑满的那一类调用方（父级 flex 有确定高度）', () => {
  const src = readFileSync(PANEL, 'utf8')
  expect(src).toContain('height="100%"')
  // 高度链条的起点：`.wfp-editor` 在这一层被撑满，`.code-editor` 才拿到确定高度
  expect(readFileSync('src/ui/pages/chat/components/workspace-file/style.scss', 'utf8')).toMatch(
    /\.wfp-editor[\s\S]{0,400}\.code-editor\s*\{[\s\S]{0,200}height:\s*100%;/,
  )
})
