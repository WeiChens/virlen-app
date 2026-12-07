// 工作区文件树的状态：哪些目录展开了、哪些拉回来了、哪个读失败。
//
// 为什么不放在 `HostSidebar` 里用 `signal()`：一处 `signal()` 能活过重渲染（框架按调用点保留），
// 但 `new` 出来的对象留不住 —— 展开态 / 已拉回来的目录每次重渲染都会清零。
// 所以这棵树挂在 `HostStore` 上（进程内一份），由它建一次。
//
// 只读、懒加载：`toggle` 才去拉孩子；拉失败把原生原话记在那个路径上（不是全局一条错误条 ——
// 用户要的是「哪个目录读不出来」，而不是「文件树坏了」）。

import { signal } from 'nsh'
import { normalizeRelPath, treeRows, type FileEntry, type TreeRow } from '../domain/file-tree'

/** 拉一个目录的结果：原生 `list_files` 的回包投影（失败带原话）。 */
export type FileListResult =
  | { ok: true; entries: readonly FileEntry[]; total: number | null }
  | { ok: false; error: string }

/** 目录内容的读取口（生产 = 原生 `list_files`，测试 = 替身）。 */
export type FileListReader = (sessionId: string, path: string) => Promise<FileListResult>

export class FileTreeState {
  private readonly nodes = signal<Record<string, readonly FileEntry[]>>({})
  /** 展开的目录（relPath；`''` = 根） */
  private readonly expanded = signal<ReadonlySet<string>>(new Set<string>())
  private readonly loading = signal<ReadonlySet<string>>(new Set<string>())
  private readonly failed = signal<Record<string, string>>({})
  /** 被截断的目录 → 总条数（原生一次最多回 500 条） */
  private readonly totals = signal<Record<string, number>>({})
  /** 这棵树属于哪个会话：换会话整棵树重来（上一个目录的路径在这棵里没有意义） */
  private owner: string | null = null
  /** 在飞的请求（同一目录点两下不该发两次） */
  private readonly inFlight = new Set<string>()

  constructor(private readonly read: FileListReader) {}

  /**
   * 把树绑到一个会话上。换了会话 → 展开态 / 缓存全清。
   *
   * 不做「同一个会话就不动」的短路之外的事：这里每次都算一遍，是因为调用点是 `effect`。
   */
  bind(sessionId: string | null): void {
    if (this.owner === sessionId) return
    this.owner = sessionId
    this.nodes.set({})
    this.expanded.set(new Set<string>())
    this.loading.set(new Set<string>())
    this.failed.set({})
    this.totals.set({})
    this.inFlight.clear()
  }

  /** 当前绑定的会话（`null` = 没有会话，树不画）。 */
  session(): string | null {
    return this.owner
  }

  isExpanded(path: string): boolean {
    return this.expanded().has(normalizeRelPath(path))
  }

  isLoading(path: string): boolean {
    return this.loading().has(normalizeRelPath(path))
  }

  errorOf(path: string): string | undefined {
    return this.failed()[normalizeRelPath(path)]
  }

  entriesOf(path: string): readonly FileEntry[] | undefined {
    return this.nodes()[normalizeRelPath(path)]
  }

  /** 目录里的总条数（只有被截断时才知道）。 */
  totalOf(path: string): number | null {
    return this.totals()[normalizeRelPath(path)] ?? null
  }

  /** 拍平后的行（`List` 直接吃它）。 */
  rows(): TreeRow[] {
    return treeRows({
      entriesOf: (path) => this.entriesOf(path),
      isExpanded: (path) => this.isExpanded(path),
      isLoading: (path) => this.isLoading(path),
      errorOf: (path) => this.errorOf(path),
    })
  }

  /** 点一行：目录在「展开」与「收起」之间切（收起不清缓存，再展开不再读盘）。 */
  async toggle(path: string): Promise<void> {
    const key = normalizeRelPath(path)
    if (this.expanded().has(key)) {
      const next = new Set(this.expanded())
      next.delete(key)
      this.expanded.set(next)
      return
    }
    const next = new Set(this.expanded())
    next.add(key)
    this.expanded.set(next)
    await this.ensure(key)
  }

  /** 确保一个目录已经拉过（已拉过 / 正在拉 → 直接返回）。 */
  async ensure(path: string): Promise<void> {
    const key = normalizeRelPath(path)
    if (this.nodes()[key] !== undefined || this.inFlight.has(key)) return
    await this.fetch(key)
  }

  /** 重新读一个目录（原生侧可能刚新增了文件；失败的那一行也靠它重试）。 */
  async reload(path: string): Promise<void> {
    const key = normalizeRelPath(path)
    if (this.inFlight.has(key)) return
    this.nodes.set(omitKey(this.nodes(), key))
    this.failed.set(omitKey(this.failed(), key))
    await this.fetch(key)
  }

  private async fetch(key: string): Promise<void> {
    const owner = this.owner
    if (!owner) return
    this.inFlight.add(key)
    this.loading.set(withSet(this.loading(), key, true))
    const result = await this.read(owner, key)
    this.inFlight.delete(key)
    // 期间换了会话：这份回包属于上一棵树，不能写进新的
    if (this.owner !== owner) return
    this.loading.set(withSet(this.loading(), key, false))
    if (!result.ok) {
      this.failed.set({ ...omitKey(this.failed(), key), [key]: result.error })
      return
    }
    this.failed.set(omitKey(this.failed(), key))
    this.nodes.set({ ...this.nodes(), [key]: result.entries })
    this.totals.set(
      result.total === null
        ? omitKey(this.totals(), key)
        : { ...this.totals(), [key]: result.total },
    )
  }
}

/** 去掉一个键（新建对象：signal 靠引用比较判断变化）。 */
function omitKey<T>(source: Record<string, T>, key: string): Record<string, T> {
  const out: Record<string, T> = {}
  for (const [name, value] of Object.entries(source)) {
    if (name !== key) out[name] = value
  }
  return out
}

/** 在集合里加 / 删一项（新建 Set：同上）。 */
function withSet(
  source: ReadonlySet<string>,
  key: string,
  present: boolean,
): ReadonlySet<string> {
  const next = new Set(source)
  if (present) next.add(key)
  else next.delete(key)
  return next
}
