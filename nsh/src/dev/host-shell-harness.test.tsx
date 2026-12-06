// 桌面骨架的 UI 面：侧栏列出会话、点一行 → 工具栏标题与消息区都换成那一行。
//
// 引擎是替身（见 host-shell-harness.tsx 文件头）：真引擎在无头环境是空库，点不出两条会话。

import { expect, open, test } from 'nsh/test'

test('桌面骨架：侧栏两条会话 → 点一下标题与消息都换', async () => {
  const app = await open('./host-shell-harness.tsx')
  await app.waitFor('text:会话二', { timeout: 30_000 })

  const texts = (): string => app.texts().join('\n')
  // 还没选会话：工具栏是「新对话」，消息区是欢迎态
  expect(texts()).toContain('新对话')

  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })

  await app.press('text:会话一')
  await app.waitFor('text:这是会话一的消息', { timeout: 10_000 })
  // 换过去之后，上一段不该还留在消息区（List 会回收单元格，串行就是这里坏）
  expect(texts()).not.toContain('这是会话二的消息')
}, 60_000)
