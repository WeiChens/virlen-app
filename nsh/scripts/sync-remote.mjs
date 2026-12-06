#!/usr/bin/env node
// 把 virlen-remote 的协议层同步到 nsh/src/shared/remote/（vendored，勿手改）。
//
// 唯一源是 npm 包本身（仓库根 package.json 的 `virlen-remote`），不是 /src ——
// 桌面端也是引这个包。所以升级方式只有一条：改根 package.json 的版本 → pnpm install
// → 跑本脚本 → `nsh check`。
//
// 搬什么、为什么（docs/nsh-client/01 §5）：
//   protocol/*        全量。它自成闭环（只互相 import），与传输无关。
//   transport/types   唯一的字节通道接口。
//   transport/memory  假链路，nsh test 用它（nsh/ 没有 package.json，拿不到 devDependency）。
//   transport/ice     纯逻辑（sanitize/parse/format）。fetchIceServers 在这里用不到
//                     （ICE 由 Rust 取），但留着不碍事：它默认取全局 fetch，NSH 有。
//
// 不搬：rtc（浏览器 RTCPeerConnection）、signaling（浏览器 EventSource）、
//       broadcast（BroadcastChannel）、link-kind（依赖 getStats 的 RTC 类型）、
//       transfer-tier（它 `import type { LinkKind } from './link-kind'` —— 少了 link-kind
//       就编译不过；链路档位是二期，届时连同 LinkKind 的类型一起搬）、
//       testing/mock-host（依赖 BroadcastTransport，本端用 MemoryTransport 自建假 host）。

import { readFileSync, writeFileSync, mkdirSync, rmSync, copyFileSync, readdirSync, existsSync } from 'node:fs'
import { join, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('..', import.meta.url)) // nsh/
const repoRoot = join(root, '..')
const pkgDir = join(repoRoot, 'node_modules', 'virlen-remote')
const srcDir = join(pkgDir, 'src')
const outDir = join(root, 'src', 'shared', 'remote')

if (!existsSync(srcDir)) {
  console.error(`✗ 找不到 ${srcDir}\n  先在仓库根跑 pnpm install（virlen-remote 是依赖，不是 vendored 目录）`)
  process.exit(1)
}

const version = JSON.parse(readFileSync(join(pkgDir, 'package.json'), 'utf8')).version
const stamp =
  `// @virlen-remote ${version} —— vendored 快照，勿手改。\n` +
  `// 同步：node scripts/sync-remote.mjs（唯一源 = npm 包 virlen-remote）\n\n`

/** 每个目标文件：从上游拷一份，文件头加版本戳。 */
function copyStamped(rel) {
  const from = join(srcDir, rel)
  const to = join(outDir, rel)
  mkdirSync(dirname(to), { recursive: true })
  writeFileSync(to, stamp + readFileSync(from, 'utf8'))
  return rel
}

const copied = []

// protocol/ 全量：每次先清空，避免上游删掉的文件在这里残留成「幽灵实现」
const protocolOut = join(outDir, 'protocol')
rmSync(protocolOut, { recursive: true, force: true })
for (const name of readdirSync(join(srcDir, 'protocol'))) {
  if (!name.endsWith('.ts')) continue
  copied.push(copyStamped(join('protocol', name)))
}

// transport/ 白名单
const transportOut = join(outDir, 'transport')
rmSync(transportOut, { recursive: true, force: true })
for (const name of ['types.ts', 'ice.ts', 'memory.ts']) {
  copied.push(copyStamped(join('transport', name)))
}

// 版本戳单独落一份：隔离护栏按它校验每个文件的头
writeFileSync(join(outDir, 'VERSION'), `${version}\n`)

// index.ts 是手写的 barrel（不是从上游拷的）：上游 index.ts 会把 rtc/signaling/broadcast
// 一并导出，在这里就是编译错误。按需增加导出，别照抄。
copyFileSync(join(root, 'scripts', 'remote-index.template.txt'), join(outDir, 'index.ts'))
// barrel 也要带戳（护栏按 VERSION 校验）；模板首行就是占位符
const barrelPath = join(outDir, 'index.ts')
writeFileSync(barrelPath, readFileSync(barrelPath, 'utf8').replace('__STAMP__', stamp.trimEnd()))

console.log(`✓ vendored virlen-remote@${version} → src/shared/remote（${copied.length} 个文件）`)
