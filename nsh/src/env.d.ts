// NSH TSX 环境与 Web 类型的一处差异，补在类型空间，**不动 vendored 协议层**。
//
// NSH 的 `nsh/globals.d.ts` 只有 `declare const Crypto: unknown`（一个**值**），
// 而上游协议层拿 `Crypto` 当**类型**用：
//   protocol/ids.ts:      (globalThis as { crypto?: Crypto }).crypto?.randomUUID()
//   protocol/identity.ts: (globalThis as { crypto?: Crypto }).crypto?.getRandomValues(..)
//
// 运行时没问题 —— NSH 的 `crypto` 是 llrt 的 Crypto，两个方法都有；缺的只是类型。
// 值与类型分属两个命名空间，同名不冲突。
interface Crypto {
  randomUUID(): string
  getRandomValues<T extends ArrayBufferView>(array: T): T
}
