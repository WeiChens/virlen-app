// 工作区文件树的纯逻辑（domain）：路径归一化 / 排序 / 图标 / 把展开态拍平成行。
//
// 三条口径与桌面端同一套（共享包 `virlen-remote` 的 `protocol/files.ts`），不另定一份：
// - `normalizeRelPath`：**相对根**归一化，`..` 弹到根就停 —— 文件树永远出不了工作目录；
// - `compareFileEntries`：目录在前，名字按 `localeCompare('en')` 不区分大小写，平手再比原串；
// - 500 条上限只在原生侧截（回包带 `truncated` / `total`），这里负责把「被截了」说清楚。
//
// 为什么行是**拍平的数组**：侧栏用一个 `List` 画（虚拟化 + 统一回收），嵌套结构得先摊平；
// 摊平只依赖「哪些目录展开了 / 哪些拉回来了」，所以这一层不需要任何框架能力，能直接单测。
//
// 只读、懒加载：展开一个目录才去拉它的孩子。整棵树不预拉 —— `node_modules` 这种目录
// 一级就有几百项，为了画三行去搬几百项不划算。

import type { IconName } from '../ui/icon'

/** 一条目录项（原生 `list_files` 回包的投影，与桌面端 `FileEntryDTO` 同字段名）。 */
export interface FileEntry {
  name: string
  isDir: boolean
  /** 字节；目录恒 0 */
  size: number
  /** 修改时刻（毫秒）；读不到就不带 */
  mtimeMs?: number
}

/** 与桌面端 `FILE_LIST_MAX_ENTRIES` 同档（界面用它说「只显示前 N 项」）。 */
export const FILE_LIST_MAX_ENTRIES = 500

/** 相对路径归一化：`\` → `/`，吃掉空段与 `.`，`..` 弹一级（到根就停）。 */
export function normalizeRelPath(input: string): string {
  const raw = (input ?? '').replace(/\\/g, '/')
  const out: string[] = []
  for (const segment of raw.split('/')) {
    if (!segment || segment === '.') continue
    if (segment === '..') {
      out.pop()
      continue
    }
    out.push(segment)
  }
  return out.join('/')
}

/** 拼一个相对路径（空目录段 = 根）。 */
export function joinRelPath(dir: string, name: string): string {
  return normalizeRelPath(`${dir ?? ''}/${name ?? ''}`)
}

/** 取末段名（根目录 → `''`）：侧栏头部的「工作目录叫什么是它算的」。 */
export function baseNameOfPath(path: string): string {
  const normalized = normalizeRelPath(path)
  const idx = normalized.lastIndexOf('/')
  return idx < 0 ? normalized : normalized.slice(idx + 1)
}

/**
 * 目录条目的排序（与共享包同实现）。
 *
 * 不区分大小写是为了 `README` 与 `archive` 挨着，而不是全大写跑到最前；平手再比原串，
 * 是为了「同一份目录两次列出来顺序一样」（`localeCompare` 对大小写不敏感时可能给 0）。
 */
export function compareFileEntries(
  a: { name: string; isDir: boolean },
  b: { name: string; isDir: boolean },
): number {
  if (a.isDir !== b.isDir) return a.isDir ? -1 : 1
  const byLocale = a.name.localeCompare(b.name, 'en', { sensitivity: 'base' })
  if (byLocale !== 0) return byLocale
  return a.name < b.name ? -1 : a.name > b.name ? 1 : 0
}

export function sortFileEntries(entries: readonly FileEntry[]): FileEntry[] {
  return [...entries].sort(compareFileEntries)
}

/** 扩展名（小写、不含点）；没有扩展名 → `''`。 */
export function extOfFile(name: string): string {
  const idx = name.lastIndexOf('.')
  return idx <= 0 || idx === name.length - 1 ? '' : name.slice(idx + 1).toLowerCase()
}

/**
 * 图标：目录 / 代码文本 / 其它。
 *
 * 桌面端按扩展名分了 60+ 个图标族（`FileTypeIcon`，13.7 KB），本端只有 4 类可用的图标资源，
 * 硬凑会更难认 —— 所以只区分「能不能一眼判定是代码」这一档，其余统一 `file`。
 */
const CODE_EXTS = new Set([
  'c',
  'cpp',
  'cs',
  'css',
  'go',
  'h',
  'html',
  'java',
  'js',
  'json',
  'jsx',
  'kt',
  'lua',
  'md',
  'php',
  'ps1',
  'py',
  'rb',
  'rs',
  'scss',
  'sh',
  'sql',
  'swift',
  'toml',
  'ts',
  'tsx',
  'vue',
  'xml',
  'yaml',
  'yml',
])

export function fileIconOf(name: string, isDir: boolean): IconName {
  if (isDir) return 'folder'
  return CODE_EXTS.has(extOfFile(name)) ? 'code' : 'file'
}

/** 一行：一条目录项，或一条状态（读取中 / 空目录 / 出错）。 */
export interface TreeRowEntry {
  kind: 'entry'
  /** 相对工作目录的路径（根 → `''`） */
  path: string
  name: string
  /** 缩进层级（根本身为 0） */
  depth: number
  isDir: boolean
  expanded: boolean
}

export interface TreeRowStatus {
  kind: 'status'
  /** 状态属于哪个目录（根 → `''`） */
  path: string
  depth: number
  status: 'loading' | 'empty' | 'error'
  /** 只有 `error` 带（原生给的原话，界面直接显示） */
  message?: string
}

export type TreeRow = TreeRowEntry | TreeRowStatus

/** 拍平一棵树要问外部的四件事（都不带框架状态，测试里给纯函数即可）。 */
export interface TreeViewState {
  /** 已拉回来的目录内容；`undefined` = 还没拉 */
  entriesOf: (path: string) => readonly FileEntry[] | undefined
  isExpanded: (path: string) => boolean
  isLoading: (path: string) => boolean
  errorOf: (path: string) => string | undefined
}

/**
 * 把展开态拍平成行。
 *
 * 空目录 / 读失败也要占一行：一行都不画的话，用户看到的是「点了没反应」——
 * 这三种状态必须都说一句（文案在组件层，这一层只给状态码）。
 */
export function treeRows(state: TreeViewState): TreeRow[] {
  const out: TreeRow[] = []
  walk('', 0, out, state)
  return out
}

function walk(dir: string, depth: number, out: TreeRow[], state: TreeViewState): void {
  const error = state.errorOf(dir)
  if (error) {
    out.push({ kind: 'status', path: dir, depth, status: 'error', message: error })
    return
  }
  const entries = state.entriesOf(dir)
  if (!entries) {
    // 展开了但还没回来：先说「正在读取」，别让它看起来是空目录
    if (state.isExpanded(dir) || state.isLoading(dir)) {
      out.push({ kind: 'status', path: dir, depth, status: 'loading' })
    }
    return
  }
  if (entries.length === 0) {
    out.push({ kind: 'status', path: dir, depth, status: 'empty' })
    return
  }
  for (const entry of sortFileEntries(entries)) {
    const path = joinRelPath(dir, entry.name)
    const expanded = entry.isDir && state.isExpanded(path)
    out.push({
      kind: 'entry',
      path,
      name: entry.name,
      depth,
      isDir: entry.isDir,
      expanded,
    })
    if (expanded) walk(path, depth + 1, out, state)
  }
}
