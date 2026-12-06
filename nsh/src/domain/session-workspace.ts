// 「最近用过的目录」—— 工作目录面板下拉的那一列（纯函数，不碰信号）。
//
// 数据只来自 `sessions()` 的回包（每个会话记着自己的 `workspace`）：本端不读盘、不猜路径，
// 也不去扫用户主目录 —— 列出来的每一项都是「这台机器的库里有会话真的用过它」。
//
// 为什么不写进 store：它没有任何状态，只是把一份数组投影成另一份；写成纯函数才能在无头
// 环境用最小形状的假数据钉住排序与去重（真目录长什么样与本函数无关）。

/** 下拉里的一项：一个目录 + 它是不是端级默认（默认目录不重复出现在「用过」列表里）。 */
export interface WorkspaceOption {
  path: string
  isDefault: boolean
}

/** 路径比较用的键：统一分隔符 + 去尾分隔符 + 小写（Windows / macOS 默认大小写不敏感，与 Rust `canonical_path_key` 同口径）。 */
function keyOf(path: string): string {
  return path.trim().replace(/\\/g, '/').replace(/\/+$/, '').toLowerCase()
}

/** 一次列几项：一屏能扫完，再多就该自己敲路径了。 */
const DEFAULT_LIMIT = 6

/**
 * 最近用过的目录：按 `sessions()` 的顺序（Rust 侧已按 `updated_at` 降序）。
 *
 * - 当前会话自己的目录不列（它就在上面「当前」那一行，再列一次只是噪音；`currentId` 按会话跳，
 *   `current` 按目录去重 —— 两者都要，因为面板里既有 id 也有那一行显示的值）；
 * - 端级默认目录单独一项并标 `isDefault`（选它就是回到「新会话也用它」），不重复出现；
 * - 同一个目录被多个会话用过只出现一次（大小写 / 分隔符 / 尾分隔符不同也算同一个）。
 */
export function recentWorkspaces(
  sessions: readonly { id: string; workspace?: string | null }[],
  options: {
    currentId?: string | null
    current?: string | null
    fallback?: string | null
    limit?: number
  } = {},
): WorkspaceOption[] {
  const limit = options.limit ?? DEFAULT_LIMIT
  const fallback = (options.fallback ?? '').trim()
  const current = (options.current ?? '').trim()
  const seen = new Set<string>()
  if (current) seen.add(keyOf(current))
  if (fallback) seen.add(keyOf(fallback))
  const used: WorkspaceOption[] = []
  for (const session of sessions) {
    if (options.currentId && session.id === options.currentId) continue
    const path = (session.workspace ?? '').trim()
    if (!path) continue
    const key = keyOf(path)
    if (seen.has(key)) continue
    seen.add(key)
    used.push({ path, isDefault: false })
    if (used.length >= limit) break
  }
  return fallback ? [{ path: fallback, isDefault: true }, ...used] : used
}
