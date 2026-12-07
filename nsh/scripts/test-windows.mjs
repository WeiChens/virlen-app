#!/usr/bin/env node
// 真机门禁：跑指定的用例文件（`nsh test <file> --target windows`），把**已知的真机环境差异**
// 从红里摘出去，剩下的任何红都非零退出。
//
// 为什么不默认全量：真机全量 253 条要 3m29s，而且其中 5 个文件（测引擎 / store 的）**注定红**
// —— 测试文件的 bundle 拿不到原生模块，只有 app 的 bundle 注册（见 NATIVE_ONLY 与 docs/nsh-client/08 §8.35）。
// 于是这里不给默认值：**说清要跑哪个文件**，脚本只跑那一个。
//
// 常用（在仓库根跑）：
//   node nsh/scripts/test-windows.mjs src/dev/shots.test.tsx              截图批（~15s，改任何界面前先跑）
//   node nsh/scripts/test-windows.mjs src/dev/host-shell-harness.test.tsx 界面总门禁（~1m50s，33 条）
//   node nsh/scripts/test-windows.mjs src/dev/host-attach.test.tsx        输入区加图（~10s）
//   node nsh/scripts/test-windows.mjs --all                               全量（~3m30s，发布前跑一次）
//
// ⚠️ 要显示后端，故不进 CI。改完界面自己挑最贴近的那个文件跑，别每次都 --all。

import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('..', import.meta.url)) // nsh/
const TIMEOUT_MS = 20 * 60 * 1000

/**
 * 真机验不了的文件（**只在这一个错误上豁免**）：**测试文件自己的 import 图里**有原生模块。
 * 判据不是「这个文件测什么」而是「它 import 了谁」：`App.test.tsx` 只看 App.tsx 的依赖树，
 * 那棵树里没有 `state/host.ts`（所以它能跑）；而下面这四份直接 / 间接 import 了它 ——
 * `new HostEngine(…)` 要构造函数值，那条 import 也不能改成 `import type`。
 *
 * 这些用例只能在无头跑（headless runner 链接了 crate）。显式传它们进来会被直接拒绝（不跑，省时间）；
 * `--all` 时按豁免处理。
 */
const NATIVE_ONLY = new Set([
  'src/dev/core-spike.test.tsx',
  'src/state/connection.test.ts',
  'src/state/host.test.ts',
  'tests/rtc-transport.test.ts',
])

const NATIVE_ERROR = "could not load module 'virlen-nsh-native'"

/**
 * 单条用例豁免：`<文件> › <用例名>`。
 *
 * 三条都是「真机这个环境里前提不成立」，而**无头是它们的门禁**。理由要能判断「这条豁免还成不成立」；
 * 理由一说虚就该删掉它 —— 豁免比红更危险，红会被看见。
 */
const CASE_SKIP = new Map([
  [
    'App.test.tsx › 重复点按不会起两条线程',
    '前提是「两次 press 落在同一轮（5 行 × 120ms = 600ms）内」；真机 press 间隔更长，第二轮因此是' +
      '**合法**开始（`stop_flag` 已被上一轮清空），出 10 行不是缺陷。这个时序在真机控制不了',
  ],
  [
    'App.test.tsx › 关闭 → 藏到托盘不退出；再次启动 → 窗口回来',
    '真机测试宿主里托盘起不来（`Tray.set` 抛错）→ `shell.ts::closeRequested` 按设计走 `quit()`：' +
      '托盘没起来就不能只隐藏窗口（否则没有召回路径）。产品行为正确，是这条用例的前提不成立',
  ],
  [
    'src/dev/sessions-harness.test.tsx › 中文输入法：组合中的拼音不算正文，结束后 Enter 才发',
    '`app.compose` 文档：「Headless and on macOS for now」—— Windows 真机不支持，报 ERR_NSH_TEST_UNSUPPORTED',
  ],
])

const stripAnsi = (text) => text.replace(/\u001b\[[0-9;]*m/g, '')
const normalize = (path) => path.replace(/\\/g, '/').replace(/^\.\//, '')
const FILE_ERROR = /^error (\S+\.test\.tsx?): (.+)$/
const CASE_FAIL = /^[✗✘] (\S+\.test\.tsx?) › (.+)$/
const DURATION = /\s+\(\d+(?:\.\d+)?(?:ms|s)\)$/

const args = process.argv.slice(2)
const all = args.includes('--all')
const explicit = args.filter((arg) => !arg.startsWith('-')).map(normalize)

if (!all && explicit.length === 0) {
  console.error('✗ 说清要跑哪个文件（不默认全量：全量 3m29s，其中 5 个文件注定红）。')
  console.error('')
  console.error('  node nsh/scripts/test-windows.mjs <file>…     只跑这些（推荐）')
  console.error('  node nsh/scripts/test-windows.mjs --all       全量（发布前）')
  console.error('')
  console.error('  常用：src/dev/shots.test.tsx（截图批）/ src/dev/host-shell-harness.test.tsx（界面总门禁）')
  process.exit(2)
}

/**
 * 显式指定的文件如果真机验不了，直接说清并不跑 —— 跑完再豁免是纯浪费。
 * （`--all` 不算显式：它要的是「全量里除了已知的都绿」。）
 */
if (!all) {
  const blocked = explicit.filter((file) =>
    [...NATIVE_ONLY].some((known) => file === known || file.endsWith(`/${known}`)),
  )
  if (blocked.length > 0) {
    console.error(`✗ 这些文件真机跑不了（测试文件的 bundle 拿不到原生模块，见 08 §8.35）：${blocked.join(', ')}`)
    console.error('  它们的门禁是无头：nsh test <file>（不带 --target）。')
    process.exit(2)
  }
}

/** 跑一个目标：一次 `nsh test`（`--all` 时不带 PATH = 全量）。 */
function run(target) {
  const argv = target ? ['test', target, '--target', 'windows'] : ['test', '--target', 'windows']
  const result = spawnSync('nsh', argv, {
    cwd: root,
    encoding: 'utf8',
    timeout: TIMEOUT_MS,
    maxBuffer: 32 * 1024 * 1024,
  })
  if (result.error) {
    const hint =
      result.error.code === 'EPERM'
        ? '  EPERM 是沙箱拦的（Node → nsh → 真窗口是孙进程 + 管道 stdio），不是 nsh 的问题。'
        : ''
    console.error(`✗ 起不来 nsh（${target ?? '全量'}）：${result.error.message}`)
    if (hint) console.error(hint)
    console.error('  检查 PATH 里有没有 nsh，或在 nsh/ 目录下手跑一次 `nsh test --target windows`。')
    process.exit(2)
  }
  return stripAnsi(`${result.stdout ?? ''}${result.stderr ?? ''}`).split(/\r?\n/)
}

/** 从一次输出里抽出失败条目与汇总。bundle 失败行没有归属文件（下一行才有）。 */
function parse(lines) {
  const failures = []
  let summary = null
  let current = null
  for (const raw of lines) {
    const text = raw.trimEnd()
    const caseMatch = text.match(CASE_FAIL)
    if (caseMatch) {
      current = {
        file: normalize(caseMatch[1]),
        caseName: caseMatch[2].replace(DURATION, ''),
        message: text.trim(),
        detail: [],
      }
      failures.push(current)
      continue
    }
    if (/^[✓✗✘] /.test(text) || text.startsWith('error ')) current = null
    // 失败用例的缩进详情（`not …` / `at <anonymous>` / `on screen: …`）挂在它自己名下
    if (current && /^\s{2,}\S/.test(raw)) {
      current.detail.push(text.trim())
      continue
    }
    const fileMatch = text.match(FILE_ERROR)
    if (fileMatch) {
      failures.push({ file: normalize(fileMatch[1]), message: fileMatch[2].trim(), detail: [] })
      continue
    }
    if (text.startsWith('error bundle failed: ')) {
      failures.push({
        file: null,
        message: text.slice('error bundle failed: '.length).trim(),
        detail: [],
      })
      continue
    }
    // 汇总行两种前缀：全部过是 `✓ N tests: …`，有红是 `error N tests: …`
    const summaryMatch = text.match(/^(?:✓ |error )(\d+) tests?: (\d+) passed, (\d+) failed/)
    if (summaryMatch) summary = { total: Number(summaryMatch[1]), failed: Number(summaryMatch[3]) }
  }
  return { failures, summary }
}

/** 已知豁免：用例名在 `CASE_SKIP` 里，或「原生模块加载不了」且文件在 `NATIVE_ONLY` 里。 */
const skipReason = (item) => {
  if (item.caseName) return CASE_SKIP.get(`${item.file} › ${item.caseName}`)
  if (item.message.includes(NATIVE_ERROR)) {
    if (item.file === null || NATIVE_ONLY.has(item.file)) return '测试文件拿不到原生模块'
  }
  return undefined
}

const targets = all ? [null] : explicit
const known = []
const real = []

for (const target of targets) {
  console.log(`▶ ${target ?? '全量（--all）'}`)
  const started = Date.now()
  const { failures, summary } = parse(run(target))
  const seconds = ((Date.now() - started) / 1000).toFixed(1)
  const total = summary ? `${summary.total} 条：${summary.total - summary.failed} 过 / ${summary.failed} 红` : '无汇总行'
  console.log(`  ${total}（${seconds}s）`)
  for (const item of failures) {
    const reason = skipReason(item)
    if (reason === undefined) real.push(item)
    else known.push({ ...item, reason })
  }
}

if (real.length > 0) {
  console.error(`✗ 真机门禁失败：${real.length} 条红`)
  for (const item of real) {
    const name = item.caseName ? `${item.file} › ${item.caseName}` : (item.file ?? '(无归属文件)')
    console.error(`  ${name}`)
    console.error(`    ${item.message}`)
    for (const line of item.detail.slice(0, 6)) console.error(`    ${line.slice(0, 400)}`)
  }
  const unlisted = real.filter((item) => !item.caseName && item.message.includes(NATIVE_ERROR))
  if (unlisted.length > 0) {
    console.error('')
    console.error('  上面这些是「原生模块加载不了」但不在 NATIVE_ONLY 里。')
    console.error('  先确认它测的是引擎 / store（而不是界面），再加进本文件的 NATIVE_ONLY 并写理由；')
    console.error("  界面用例不该有这个问题 —— 改回 `open('./xxx-harness.tsx')` 的形态。")
  }
  process.exit(1)
}

console.log(`✓ 真机门禁通过（豁免 ${known.length} 条已知环境差异）`)
for (const item of known) {
  console.log(`  · ${item.caseName ?? item.file ?? '(无归属文件)'}`)
  console.log(`    ${item.reason}`)
}
