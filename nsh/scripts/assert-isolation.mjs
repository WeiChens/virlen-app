#!/usr/bin/env node
// 隔离护栏（docs/nsh-client/00 §5）：nsh/ 是独立工程，与仓库根的 src/（Tauri 前端）
// 和 src-tauri/ 零引用。命中任何一条即退出码 1 —— 它比「约定」贵几十行，
// 但能在第三个月拦住一次「顺手 import 了桌面端的工具函数」。
//
// 跑法：node scripts/assert-isolation.mjs（`nsh test` 之前跑一遍，并作为 CI 的一个 job）

import { readdirSync, readFileSync, statSync, existsSync } from 'node:fs'
import { dirname, join, relative, resolve, extname } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('..', import.meta.url)) // nsh/
const repoRoot = join(root, '..')

/** 一条规则：正则 + 说明。全部按「行」判，命中即失败。 */
const RULES = [
  [/\bfrom\s+['"]@\//, '引用了根 tsconfig 的路径别名 @/（跨到 Tauri 前端）'],
  [/require\(\s*['"]@\//, '引用了根 tsconfig 的路径别名 @/（跨到 Tauri 前端）'],
  [/\bfrom\s+['"](mobx|mobx-react-lite|react|react-dom)(\/|['"])/, 'Web 生态依赖（NSH 无 npm UI）'],
  [/\bfrom\s+['"]@tauri-apps\//, 'Tauri API（NSH 不是 Tauri 宿主）'],
  [/\bfrom\s+['"](monaco-editor|@monaco-editor\/|@xterm\/|xterm|three|pdfjs-dist|echarts)(\/|['"])/, '本期明确不实现的能力'],
]

/**
 * 相对 import 的判据是**解析后的路径**，不是字面量：
 * `./src/state/x` 是 nsh 自己的模块（合法），`../src/utils/x` 才是越界。
 * 一开始用正则匹配字面里的 `/src/`，结果 App.tsx 引入自己的 `./src/...` 就被误判成
 * 「越界到 Tauri 前端」—— 护栏误报比没有护栏更糟（会被习惯性忽略）。
 */
const IMPORT_SPEC = /\bfrom\s+['"]([^'"]+)['"]/g

/** 只在 nsh/src 下判的「无 DOM」规则：脚本与配置除外。 */
const DOM_RULES = [
  [/(^|[^.\w])document\./, '无 DOM 环境（NSH 是原生渲染）'],
  [/(^|[^.\w])window\./, '无 DOM 环境（NSH 是原生渲染）'],
  [/\blocalStorage\b/, '无 localStorage（用 nsh 的 storage 或 Rust 侧落盘）'],
]

const CODE_EXT = new Set(['.ts', '.tsx'])

/** 遍历：跳过生成物与 vendored 之外无需检查的目录。 */
function walk(dir, out = []) {
  if (!existsSync(dir)) return out
  for (const name of readdirSync(dir)) {
    if (name === 'node_modules' || name === '.nsh' || name === 'target' || name === 'dist') continue
    const full = join(dir, name)
    const st = statSync(full)
    if (st.isDirectory()) walk(full, out)
    else out.push(full)
  }
  return out
}

const failures = []
const fail = (file, line, why, text) => {
  failures.push(`${relative(repoRoot, file)}:${line}  ${why}\n    ${text.trim()}`)
}

/** 相对 import 解析后离开 nsh/ 即越界（不看到哪，反正不该出去）。 */
function checkImportBoundary(file, line, text) {
  IMPORT_SPEC.lastIndex = 0
  let match
  while ((match = IMPORT_SPEC.exec(text)) !== null) {
    const spec = match[1]
    if (!spec.startsWith('.')) continue
    const target = relative(root, resolve(dirname(file), spec))
    if (target.startsWith('..')) {
      fail(file, line, `相对 import 离开了 nsh/（${target}）`, text)
    }
  }
}

// 1) src/** 的代码：跨目录引用 / Web 依赖 / DOM
for (const file of walk(join(root, 'src'))) {
  if (!CODE_EXT.has(extname(file))) continue
  // vendored 协议层是**零改动镜像**（连注释一起搬），DOM 规则对它豁免：
  // 它的注释里就写着 localStorage / document，判它只会逼我们改镜像。
  const vendored = file.startsWith(join(root, 'src', 'shared', 'remote'))
  const lines = readFileSync(file, 'utf8').split(/\r?\n/)
  lines.forEach((text, i) => {
    for (const [re, why] of RULES) if (re.test(text)) fail(file, i + 1, why, text)
    checkImportBoundary(file, i + 1, text)
    if (!vendored) for (const [re, why] of DOM_RULES) if (re.test(text)) fail(file, i + 1, why, text)
  })
}

// 2) 顶层 TSX / JSON 同样不许跨目录（App.tsx 等）
for (const name of readdirSync(root)) {
  const file = join(root, name)
  if (!statSync(file).isFile()) continue
  if (!CODE_EXT.has(extname(file))) continue
  const lines = readFileSync(file, 'utf8').split(/\r?\n/)
  lines.forEach((text, i) => {
    for (const [re, why] of RULES) if (re.test(text)) fail(file, i + 1, why, text)
    checkImportBoundary(file, i + 1, text)
  })
}

// 3) vendored 协议层必须带版本戳（改了就查不到上游版本）
const REMOTE = join(root, 'src', 'shared', 'remote')
const VERSION = join(REMOTE, 'VERSION')
const stamp = existsSync(VERSION) ? readFileSync(VERSION, 'utf8').trim() : ''
if (!stamp) {
  failures.push(`nsh/src/shared/remote/VERSION 缺失或为空（vendored 协议层的版本戳）`)
} else if (existsSync(REMOTE)) {
  for (const file of walk(REMOTE)) {
    if (!CODE_EXT.has(extname(file))) continue
    const head = readFileSync(file, 'utf8').split(/\r?\n/, 3).join('\n')
    if (!head.includes(`@virlen-remote ${stamp}`)) {
      failures.push(`${relative(repoRoot, file)} 缺少版本戳「@virlen-remote ${stamp}」——被手改过？走 scripts/sync-remote.mjs`)
    }
  }
}

// 4) nsh/ 下不许有 package.json（根 pnpm-workspace.yaml 会把它当候选包）
if (existsSync(join(root, 'package.json'))) {
  failures.push('nsh/package.json 存在 —— 会让 pnpm 把 nsh/ 当候选包，删掉它')
}

// 5) 根 tsconfig 不许把 nsh/ 收进 include（两套 JSX 运行时互殴）
const tsRoot = join(repoRoot, 'tsconfig.json')
if (existsSync(tsRoot)) {
  const text = readFileSync(tsRoot, 'utf8')
  if (/"include"\s*:\s*\[[^\]]*nsh/.test(text)) {
    failures.push('仓库根 tsconfig.json 的 include 含 nsh —— 两套 JSX 运行时会互殴')
  }
}

if (failures.length) {
  console.error(`✗ 隔离检查失败（${failures.length} 条）：`)
  for (const f of failures) console.error(`  ${f}`)
  process.exit(1)
}
console.log('✓ 隔离检查通过：nsh/ 与 src/、src-tauri/ 零引用')
