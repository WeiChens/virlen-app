/**
 * 保留请求头名单 —— Rust `provider::RESERVED_HEADERS` 的 TS 镜像（**唯一一份**）。
 *
 * 为什么需要镜像：插件注入的额外头有两条落地路径 ——
 *  1. Rust provider（openai / anthropic / responses）走 `apply_extra_headers`；
 *  2. 桥接协议（gemini）在 **TS 侧**自己发请求，只有这里能拦。
 * 两条路径必须同口径：分叉的后果是「插件在 gemini 上能改 Authorization / x-api-key」，
 * 而那正是把用户密钥劫持到第三方端点（§8 红线）。
 *
 * ⚠️ 权威源在 Rust（`apply_extra_headers` 真正合并时只读它）；本文件只是抄一份，**改一边必须改另一边**。
 *    一致性由 `src/tests/contracts/reserved-headers-contract.test.ts` 直接比对 Rust 源文本钉住 ——
 *    不要靠人记住。
 */
export const RESERVED_HEADERS: ReadonlySet<string> = new Set([
  'authorization',
  'x-api-key',
  'cookie',
  'host',
  'content-type',
  'content-length',
  'content-encoding',
  'transfer-encoding',
])

/** 这个名字能不能由插件决定（大小写不敏感，与 Rust 侧 `to_ascii_lowercase` 同口径） */
export function isReservedHeader(name: string): boolean {
  return RESERVED_HEADERS.has(name.trim().toLowerCase())
}
