// 侧栏的工作区文件树（B10 / 19 D1）：只读 + 懒加载 —— 点了会发生什么。
//
// 替身引擎按夹具回包（`host-shell-harness.tsx` 的 `FILE_TREE`）：真列盘的排序 / `..` /
// 三条错误文案由 `host.rs` 的单测钉，这里验的是**界面接线**：
// 没会话不画、展开才拉、空目录与读失败各说一句、折叠整块能收起来。

import { expect, open, test } from 'nsh/test'

test('文件树：点会话才出现，展开才拉孩子，空目录与读失败各说一句', async () => {
  const app = await open('./host-shell-harness.tsx', {
    width: 1200,
    height: 800,
    platform: 'windows',
  })
  await app.waitFor('text:会话二', { timeout: 30_000 })
  const texts = (): string => app.texts().join('\n')

  // 树是会话级的：还没选会话就整块不画（那时也没有工作目录可说）
  expect(app.count('id:host-file-tree')).toBe(0)

  await app.press('text:会话二')
  await app.waitFor('id:host-file-tree', { timeout: 10_000 })
  // 头部是工作目录的末段（`E:\code\virlen` → `virlen`）
  await app.waitFor('text:virlen', { timeout: 10_000 })
  expect(texts()).toContain('README.md')
  expect(texts()).toContain('package.json')
  // 还没展开：孩子不该在屏上（懒加载的意义就在这）
  expect(texts()).not.toContain('shots.test.tsx')
  expect(texts()).not.toContain('app.tsx')

  // 展开 src：孩子出来（目录在前）
  await app.press('id:host-file-src')
  await app.waitFor('text:app.tsx', { timeout: 10_000 })
  expect(texts()).toContain('dev')

  // 再展开一层：孙目录的孩子也出得来（缩进不影响点击）
  await app.press('text:dev')
  await app.waitFor('text:shots.test.tsx', { timeout: 10_000 })

  // 读不到的目录：原生原话上屏，且不该把整棵树搞没
  await app.press('id:host-file-broken')
  await app.waitFor('text:目录不存在：/broken', { timeout: 10_000 })
  expect(app.count('id:host-file-src')).toBe(1)

  // 空目录：说「空的」，而不是什么都不出
  await app.press('id:host-file-docs')
  await app.waitFor('text:这个目录是空的', { timeout: 10_000 })

  // 折叠整块：列表收起来（头部还在，点一下还能再展开）
  await app.press('id:host-file-tree-head')
  expect(app.count('id:host-file-tree-list')).toBe(0)
  await app.press('id:host-file-tree-head')
  await app.waitFor('id:host-file-tree-list', { timeout: 10_000 })
  // 展开的目录记得住（折叠整块不该把展开态清掉）
  expect(texts()).toContain('shots.test.tsx')
}, 120_000)
