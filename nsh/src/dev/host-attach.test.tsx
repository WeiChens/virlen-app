// 输入区除「+ 按钮」之外的两条加图入口：粘贴 与 拖拽（B7 遗留项的落地）。
//
// 三条路要分开验，因为它们拿到的数据完全不同：
// - 剪贴板里的图**带字节**（截图、网页上复制的图）→ `File.arrayBuffer()`；
// - 文件管理器里复制的文件 / 从资源管理器拖进来的文件**只有路径** → 原生模块
//   `attach_image_path` 按路径读。这条在测试宿主里也能真跑，因为读文件的是 Rust，
//   而不是 JS 的 `fs/promises`（那条会被 `capabilities.fs.read` 拒）。
// - 非图片：整批跳过但报一次名字，不能静默消失。
//
// 拖拽这条故意用**不存在的路径**：`nsh test` 的 app VM 里拿不到工程绝对路径
//（`process.cwd` 不是函数），而「读取失败」正好把 onFileDrop 接线 / 原生读取 /
// 错误回传三段都验到。成功的读取路径由 `state/host.test.ts` 钉住。

import { expect, open, test } from 'nsh/test'

/** 桌面尺寸与平台（同 `nsh.json` 的宿主窗口）；`platform` 是 `dropFiles` 的前置（无头默认是手机）。 */
const DESKTOP = { width: 1200, height: 800, platform: 'windows' as const }

test('输入区：粘贴带字节的图片 → 待发缩略图；拖拽按路径读；非图片只提示', async () => {
  const app = await open('./host-harness.tsx', DESKTOP)

  await app.waitFor('id:host-new-session', { timeout: 30_000 })
  await app.press('id:host-new-session')
  await app.waitFor('id:host-input', { timeout: 10_000 })
  const texts = (): string => app.texts().join('\n')

  // ① 剪贴板截图那种形态：`files` 是路径（相对 nsh 目录），平台读成带字节的 `File`
  await app.paste('id:host-input', { files: ['src/dev/fixtures/dot.png'] })
  await app.waitFor('id:host-pending-images', { timeout: 10_000 })
  expect(app.count('id:host-image-remove')).toBe(1)
  // 「+ 按钮」右上角的数量角标（桌面端 `.image-badge`）：有图时按钮换主色描边 + 浅底，
  // 角标告诉用户「已经挂了几张」（本端鼠标常悬停不到那颗按钮）
  expect(app.count('id:host-image-count')).toBe(1)

  // ② 拖拽：`onFileDrop` 在原生平台只给 `uris`（文档：别处 `files` 是空的）→ 按路径读
  await app.dropFiles('id:host-input', ['file:///C:/__nsh_attach_probe__/missing.png'])
  const dropDeadline = Date.now() + 20_000
  while (!texts().includes('读不到这个文件') && Date.now() < dropDeadline) await app.wait(100)
  expect(texts()).toContain('读不到这个文件')
  // 读失败不该往待发里塞一条空的
  expect(app.count('id:host-image-remove')).toBe(1)

  // ③ 文件管理器复制的一个非图片：判定不是图片 → 报一句，同样不多一条待发
  await app.paste('id:host-input', { uris: ['file:///C:/tmp/readme.txt'] })
  const pasteDeadline = Date.now() + 10_000
  while (!texts().includes('只支持图片') && Date.now() < pasteDeadline) await app.wait(100)
  expect(texts()).toContain('只支持图片')
  expect(texts()).toContain('readme.txt')
  expect(app.count('id:host-image-remove')).toBe(1)
}, 120_000)
