#!/usr/bin/env node
// 把 theme.json 生成成一份 TS 常量：src/theme/base-theme.ts。
//
// 为什么需要这份副本：`setTheme()` 是**整份替换**（不是合并）——
// 只传 `{ cssVars: { light: { primary } } }` 的话，theme.json 里其余自定义 token
// （`card` / `sidebar` / `tool` / `assistant-bubble` …）会一起掉回 shadcn 默认值，
// 界面看着像「主题色生效了，别的颜色全变了」。所以改主题色必须交上**全量**。
//
// 唯一源仍是 theme.json：本脚本只做搬运，`src/theme/base-theme.test.ts` 对拍防漂移
// （改了 theme.json 忘了跑本脚本，那条用例会红）。
//
// 跑法：node scripts/gen-theme.mjs（在 nsh/ 下）
//       node scripts/gen-theme.mjs --check（只校验有没有漂移，不一致就退 1 —— 门禁里跑这个）

import { readFileSync, writeFileSync, mkdirSync, existsSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('..', import.meta.url)) // nsh/
const source = join(root, 'theme.json')
const target = join(root, 'src', 'theme', 'base-theme.ts')

const parsed = JSON.parse(readFileSync(source, 'utf8'))
const cssVars = parsed?.cssVars
if (!cssVars || typeof cssVars !== 'object') {
  console.error('theme.json 里没有 cssVars')
  process.exit(1)
}
for (const group of ['theme', 'light', 'dark']) {
  const values = cssVars[group]
  if (!values || typeof values !== 'object') {
    console.error(`theme.json 缺少 cssVars.${group}`)
    process.exit(1)
  }
}

/** 整份按 JSON 的 2 空格缩进输出：键原序、diff 只显改过的那一行。 */
const body = JSON.stringify({ cssVars }, null, 2)
const file = `// 由 scripts/gen-theme.mjs 从 theme.json 生成 —— 不要手改，改 theme.json 再跑脚本。
//
// 为什么要这份副本：nsh 的 setTheme() 是整份替换，改主题色时必须连同 theme.json 的
// 其余 token 一起交上去（只传 primary 会让 card / sidebar / tool 这些自定义色掉回默认）。
// 对拍见 base-theme.test.ts：theme.json 改了而这份没重新生成，那条用例会红。

import type { Theme } from 'nsh'

export const BASE_THEME: Theme = ${body}
`

mkdirSync(dirname(target), { recursive: true })

// `--check`：只比对不写 —— 改了 theme.json 忘了重跑生成，门禁在这一步红
if (process.argv.includes('--check')) {
  const current = existsSync(target) ? readFileSync(target, 'utf8') : ''
  if (current !== file) {
    console.error('src/theme/base-theme.ts 与 theme.json 不一致：跑 node scripts/gen-theme.mjs')
    process.exit(1)
  }
  console.log('base-theme.ts is up to date')
  process.exit(0)
}

writeFileSync(target, file, 'utf8')
console.log(`wrote ${target}`)
