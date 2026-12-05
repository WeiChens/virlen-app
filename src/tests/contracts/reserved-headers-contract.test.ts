// @vitest-environment node
/**
 * 保留请求头名单的**跨语言对账**。
 *
 * 名单有两处实现，一处是权威源、一处是镜像：
 *  - 权威：`src-tauri/virlen-core/src/agent/provider/mod.rs::RESERVED_HEADERS`
 *    （`apply_extra_headers` 合并插件额外头时只读它）；
 *  - 镜像：`src/infrastructure/provider/reserved-headers.ts`（桥接协议 gemini 在 TS 侧自己发请求，
 *    必须在那边同样剔一遍）。
 *
 * 分叉的后果很具体：插件在 gemini 路径上改 `Authorization` / `x-api-key` 就能把用户的密钥
 * 送到第三方端点（§8 红线）。所以这里直接读 Rust 源文件比对，而不是靠人记住。
 */
import { describe, expect, it } from 'vitest'
import RUST_PROVIDER_SOURCE from '../../../src-tauri/virlen-core/src/agent/provider/mod.rs?raw'
import {
  RESERVED_HEADERS,
  isReservedHeader,
} from '@/infrastructure/provider/reserved-headers'

/** 从 Rust 源里抓 `RESERVED_HEADERS` 的字符串项（唯一权威源） */
function rustReservedHeaders(): string[] {
  const block = /const RESERVED_HEADERS:\s*&\[&str\]\s*=\s*&\[([\s\S]*?)\];/.exec(
    RUST_PROVIDER_SOURCE,
  )
  expect(block, 'Rust 侧找不到 RESERVED_HEADERS（改名了？同步改本测试）').not.toBeNull()
  return [...block![1].matchAll(/"([^"]+)"/g)].map((m) => m[1])
}

describe('保留请求头名单', () => {
  it('TS 镜像与 Rust 权威源逐项一致', () => {
    const rust = rustReservedHeaders()
    expect(rust.length).toBeGreaterThan(0)
    // 两边都不能是空集：空集等于「全都放行」，是最危险的形态
    expect([...RESERVED_HEADERS].sort()).toEqual([...rust].sort())
  })

  it('判定大小写不敏感，且会 trim（与 Rust `to_ascii_lowercase` + `trim` 同口径）', () => {
    for (const name of RESERVED_HEADERS) {
      expect(isReservedHeader(name)).toBe(true)
      expect(isReservedHeader(name.toUpperCase())).toBe(true)
      expect(isReservedHeader(`  ${name}  `)).toBe(true)
    }
  })

  it('插件常用的自定义头不会被误杀', () => {
    for (const allowed of ['x-org', 'x-opencode-session', 'anthropic-beta', 'user-agent']) {
      expect(isReservedHeader(allowed)).toBe(false)
    }
  })
})
