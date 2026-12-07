// 工作区文件树的纯逻辑（口径见 `domain/file-tree.ts` 文件头）。
//
// 这里钉三件事：**出不了工作目录**（`..` 弹到根就停）、**顺序稳定**（目录在前 + 定序）、
// **状态各说一句**（空目录 / 读取中 / 读失败都要占一行，点了没反应是最糟的）。

import { expect, test } from 'nsh/test'
import {
  baseNameOfPath,
  compareFileEntries,
  extOfFile,
  fileIconOf,
  FILE_LIST_MAX_ENTRIES,
  joinRelPath,
  normalizeRelPath,
  sortFileEntries,
  treeRows,
  type FileEntry,
} from './file-tree'

test('相对路径归一化：反斜杠 / 点段 / `..` 弹到根就停', () => {
  expect(normalizeRelPath('')).toBe('')
  expect(normalizeRelPath('/')).toBe('')
  expect(normalizeRelPath('src\\dev\\shots.tsx')).toBe('src/dev/shots.tsx')
  expect(normalizeRelPath('./src//dev/')).toBe('src/dev')
  expect(normalizeRelPath('src/dev/../app.tsx')).toBe('src/app.tsx')
  // 根之上没有东西：`..` 弹到根就停 —— 文件树永远出不了工作目录（原生侧同一语义）
  expect(normalizeRelPath('../../etc/passwd')).toBe('etc/passwd')
  expect(joinRelPath('src/dev', 'a.ts')).toBe('src/dev/a.ts')
  expect(joinRelPath('', 'a.ts')).toBe('a.ts')
})

test('排序：目录在前、名字不区分大小写、平手比原串', () => {
  const sorted = sortFileEntries([
    { name: 'b.txt', isDir: false, size: 1 },
    { name: 'A.md', isDir: false, size: 1 },
    { name: 'src', isDir: true, size: 0 },
    { name: 'Docs', isDir: true, size: 0 },
  ]).map((entry) => entry.name)
  expect(sorted).toEqual(['Docs', 'src', 'A.md', 'b.txt'])
  // 只差大小写也要定序：否则同一个目录两次列出来的顺序会变（平手时比原串）
  expect(compareFileEntries({ name: 'a', isDir: false }, { name: 'A', isDir: false })).toBe(1)
})

test('图标与名字：目录 / 代码 / 其它三档，工作目录末段就是头部那个名字', () => {
  expect(fileIconOf('src', true)).toBe('folder')
  expect(fileIconOf('main.rs', false)).toBe('code')
  expect(fileIconOf('TOKENS.TS', false)).toBe('code')
  expect(fileIconOf('photo.png', false)).toBe('file')
  // 点开头且只有一个点的名字不算扩展名（`.gitignore` 是普通文件）
  expect(fileIconOf('.gitignore', false)).toBe('file')
  expect(extOfFile('a.b.c')).toBe('c')
  expect(extOfFile('noext')).toBe('')
  expect(extOfFile('trailing.')).toBe('')

  expect(baseNameOfPath('E:\\code\\virlen')).toBe('virlen')
  expect(baseNameOfPath('E:\\code\\virlen\\')).toBe('virlen')
  expect(baseNameOfPath('')).toBe('')
  // 上限与桌面端 `FILE_LIST_MAX_ENTRIES` 同档（只用来算「只显示前 N 项」）
  expect(FILE_LIST_MAX_ENTRIES).toBe(500)
})

const ROOT: FileEntry[] = [
  { name: 'src', isDir: true, size: 0 },
  { name: 'broken', isDir: true, size: 0 },
  { name: 'empty', isDir: true, size: 0 },
  { name: 'README.md', isDir: false, size: 12 },
]

test('拍平：展开才出孩子、空目录 / 读取中 / 读失败各占一行、缩进按层算', () => {
  const entries = new Map<string, readonly FileEntry[]>([
    ['', ROOT],
    ['src', [{ name: 'ui', isDir: true, size: 0 }, { name: 'a.ts', isDir: false, size: 1 }]],
    ['empty', []],
  ])
  const expanded = new Set<string>()
  const loading = new Set<string>()
  const rows = (): string[] =>
    treeRows({
      entriesOf: (path) => entries.get(path),
      isExpanded: (path) => expanded.has(path),
      isLoading: (path) => loading.has(path),
      errorOf: (path) => (path === 'broken' ? '目录不存在：/broken' : undefined),
    }).map((row) =>
      row.kind === 'entry'
        ? `${row.depth}:${row.path}${row.expanded ? '+' : ''}`
        : `${row.depth}:${row.status}`,
    )

  // 目录在前（`broken` / `empty` / `src` 按名字排），文件在后
  expect(rows()).toEqual(['0:broken', '0:empty', '0:src', '0:README.md'])

  expanded.add('src')
  expect(rows()).toEqual([
    '0:broken',
    '0:empty',
    '0:src+',
    '1:src/ui',
    '1:src/a.ts',
    '0:README.md',
  ])

  // 读失败：原生原话占一行（不让它看起来像空目录）
  expanded.add('broken')
  expect(rows()).toContain('1:error')
  // 空目录：说「空的」
  expanded.add('empty')
  expect(rows()).toContain('1:empty')

  // 展开了但还没回来：先说「正在读取」
  expanded.add('src/ui')
  loading.add('src/ui')
  expect(rows()).toContain('2:loading')
})
