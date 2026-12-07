// 文件树状态（`state/file-tree.ts`）：展开才拉、收起不清缓存、换会话整棵重来。
//
// 这一层不碰框架也不碰原生：读取口是注入的，所以「在飞去重 / 回包晚到 / 重读」这些
// 时序问题可以在无头里精确钉住（真列盘由 `host.rs` 的单测钉）。

import { expect, test } from 'nsh/test'
import type { FileEntry } from '../domain/file-tree'
import { FileTreeState, type FileListResult } from './file-tree'

const ROOT: FileEntry[] = [
  { name: 'src', isDir: true, size: 0 },
  { name: 'broken', isDir: true, size: 0 },
  { name: 'README.md', isDir: false, size: 12 },
]

/** 替身读取口：记下每次请求；`broken` 一律报错，根目录报「被截断」（total = 1200）。 */
function fakeReader(): {
  calls: { sessionId: string; path: string }[]
  read: (sessionId: string, path: string) => Promise<FileListResult>
} {
  const calls: { sessionId: string; path: string }[] = []
  return {
    calls,
    read: async (sessionId, path) => {
      calls.push({ sessionId, path })
      if (path === 'broken') return { ok: false, error: '目录不存在：/broken' }
      if (path === '') return { ok: true, entries: ROOT, total: 1200 }
      if (path === 'src') {
        return { ok: true, entries: [{ name: 'app.tsx', isDir: false, size: 1 }], total: null }
      }
      return { ok: true, entries: [], total: null }
    },
  }
}

test('文件树状态：展开才拉、收起不清缓存、读失败只算那一个目录', async () => {
  const fake = fakeReader()
  const tree = new FileTreeState(fake.read)
  tree.bind('s1')
  await tree.ensure('')
  expect(fake.calls.length).toBe(1)
  // 根被原生侧截断：总条数记得住，界面上说「只显示前 500 项」
  expect(tree.totalOf('')).toBe(1200)
  expect(tree.rows().filter((row) => row.kind === 'entry').length).toBe(3)

  await tree.toggle('src')
  expect(fake.calls.length).toBe(2)
  expect(tree.isExpanded('src')).toBe(true)
  expect(tree.entriesOf('src')?.length).toBe(1)

  // 收起：行少了，但缓存还在（再展开不读盘）
  await tree.toggle('src')
  expect(tree.isExpanded('src')).toBe(false)
  expect(tree.entriesOf('src')?.length).toBe(1)
  await tree.toggle('src')
  expect(fake.calls.length).toBe(2)

  // 读不到：错误记在**那个路径**上，不影响根（不是一条全局错误条）
  await tree.toggle('broken')
  expect(tree.errorOf('broken')).toBe('目录不存在：/broken')
  expect(tree.errorOf('')).toBe(undefined)

  // 换会话：展开态与缓存全清（上一棵树的路径在这棵里没有意义）
  tree.bind('s2')
  expect(tree.isExpanded('src')).toBe(false)
  expect(tree.entriesOf('')).toBe(undefined)
  expect(tree.totalOf('')).toBe(null)
})

test('文件树状态：在飞的请求不重发、重读会真重发、晚到的回包不污染新树', async () => {
  const fake = fakeReader()
  const tree = new FileTreeState(fake.read)
  tree.bind('s1')
  // 点得快（两下并发）：在飞的那次没回来就不再发一次
  await Promise.all([tree.ensure(''), tree.ensure('')])
  expect(fake.calls.length).toBe(1)

  await tree.reload('')
  expect(fake.calls.length).toBe(2)
  expect(tree.entriesOf('')?.length).toBe(3)

  // 换会话期间回来的回包属于上一棵树：不能写进新的
  const tree2 = new FileTreeState(
    () =>
      new Promise<FileListResult>((resolve) => {
        setTimeout(() => resolve({ ok: true, entries: ROOT, total: null }), 50)
      }),
  )
  tree2.bind('s1')
  const pending = tree2.ensure('')
  tree2.bind('s2')
  await pending
  expect(tree2.entriesOf('')).toBe(undefined)
})
