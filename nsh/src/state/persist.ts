// 数据根（`process.dataDir`）下的 JSON 读写。
//
// 为什么是「写 .tmp 再改名」而不是直接 `writeFile`：设备记录里存着授权凭证（grant），
// 写到一半崩溃会留下半截 JSON —— 下次解析失败就等于用户从未配对过，而电脑端那边
// 还挂着「已绑定」记录。宁可丢一次原子性，也不能让文件半截。
//
// `dataDir` 为 null（web 目标没有可写目录）时退化为进程内内存：功能不因此变差，
// 只是重启后要重新配对。一期只保证桌面 + Android（见 docs/nsh-client/02 §8）。

import { mkdir, readFile, rename, unlink, writeFile } from 'fs/promises'

/** 内存兜底：只在没有 dataDir 时使用（键 = `dir/name` 的拼接，保证多份互不覆盖）。 */
const memory = new Map<string, unknown>()

function memoryKey(dir: string | null, name: string): string {
  return `${dir ?? ''}/${name}`
}

/**
 * 读一个 JSON 文件。
 *
 * 不存在 / 解析失败一律返回 `null`（调用方按「没有」处理）：
 * 这条路径上的每一处都没有「报错重试」的语义 —— 设备记录坏了就得重新配对，
 * 把异常抛到界面上只会让人看到一个看不懂的堆栈。
 */
export async function readJson<T>(dir: string | null, name: string): Promise<T | null> {
  if (!dir) {
    return (memory.get(memoryKey(dir, name)) as T | undefined) ?? null
  }
  try {
    const text = await readFile(`${dir}/${name}`, 'utf8')
    return JSON.parse(text) as T
  } catch {
    return null
  }
}

/** 写一个 JSON 文件（先 `.tmp` 再改名）。失败向上抛：写不进去是配置问题，不该静默。 */
export async function writeJson(dir: string | null, name: string, value: unknown): Promise<void> {
  if (!dir) {
    memory.set(memoryKey(dir, name), value)
    return
  }
  const target = `${dir}/${name}`
  const tmp = `${target}.tmp`
  await mkdir(dir, { recursive: true })
  await writeFile(tmp, JSON.stringify(value, null, 2))
  // Windows 上 `rename` 不能覆盖已存在的文件（POSIX 可以）：先删目标。
  // 删完到改名之间有一个极短的空窗，但那时旧值已无用（新值就在 .tmp 里）。
  await unlink(target).catch(() => {})
  await rename(tmp, target)
}
