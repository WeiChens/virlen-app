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

test('侧栏：搜索只留匹配行、组标题跟着走', async () => {
  const app = await open('./host-shell-harness.tsx')
  await app.waitFor('id:host-session-list', { timeout: 30_000 })

  const texts = (): string => app.texts().join('\n')
  // 分组标题：今天 / 更早（两条会话跨两个档）
  expect(texts()).toContain('今天')
  expect(texts()).toContain('更早')

  // 搜工作目录（用户常按「哪个项目」找会话）
  await app.type('id:host-session-search', 'virlen')
  await app.wait(200)
  expect(texts()).toContain('会话二')
  expect(texts()).not.toContain('会话一')

  // 搜不到 → 说「没有匹配」，而不是「还没有会话」（两者不是一个事实）
  await app.clear('id:host-session-search')
  await app.type('id:host-session-search', '没有这个')
  await app.wait(200)
  expect(texts()).toContain('没有匹配的会话')
}, 60_000)

test('侧栏：重命名 → 标题真的换；删除 → 两段确认后行消失并回欢迎态', async () => {
  const app = await open('./host-shell-harness.tsx')
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  const texts = (): string => app.texts().join('\n')

  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })

  // 重命名：输入框在主区顶部（不在行内，避开回收与重插两个坑）
  await app.press('id:host-session-rename')
  await app.waitFor('id:host-rename-input', { timeout: 10_000 })
  await app.clear('id:host-rename-input')
  await app.type('id:host-rename-input', '改名后的会话')
  await app.press('id:host-rename-save')

  const deadline = Date.now() + 10_000
  while (!texts().includes('改名后的会话') && Date.now() < deadline) {
    await app.wait(50)
  }
  expect(texts()).toContain('改名后的会话')
  // 改名条自己收起来（不留一条空输入行在顶部）
  expect(app.shows('id:host-rename-bar')).toBe(false)

  // 删除两段式：第一次点只变文案
  await app.press('id:host-session-delete')
  await app.wait(100)
  expect(texts()).toContain('再点一次删除')
  expect(texts()).toContain('改名后的会话')

  await app.press('id:host-session-delete')
  const gone = Date.now() + 10_000
  while (texts().includes('改名后的会话') && Date.now() < gone) {
    await app.wait(50)
  }
  expect(texts()).not.toContain('改名后的会话')
  // 删的是当前会话 → 回到欢迎态（不是留在一条已不存在的会话上）
  expect(texts()).toContain('新对话')
}, 60_000)

test('侧栏：置顶进最上面一组；归档行消失，可被「显示已归档」找回', async () => {
  const app = await open('./host-shell-harness.tsx')
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  const texts = (): string => app.texts().join('\n')

  // 会话一是 30 天前的（在「更多」组里）：置顶后应该跑到最上面一组
  await app.press('text:会话一')
  await app.waitFor('id:host-session-pin', { timeout: 10_000 })
  await app.press('id:host-session-pin')

  const pinned = Date.now() + 10_000
  while (!texts().includes('取消置顶') && Date.now() < pinned) {
    await app.wait(50)
  }
  expect(texts()).toContain('取消置顶')
  expect(texts()).toContain('置顶')

  // 归档：默认收起来（行消失），并且出现「显示已归档（1）」开关
  await app.press('id:host-session-archive')
  const archived = Date.now() + 10_000
  while (texts().includes('会话一') && Date.now() < archived) {
    await app.wait(50)
  }
  expect(texts()).not.toContain('会话一')
  expect(texts()).toContain('显示已归档（1）')

  await app.press('id:host-session-archived-toggle')
  const shown = Date.now() + 10_000
  while (!texts().includes('会话一') && Date.now() < shown) {
    await app.wait(50)
  }
  expect(texts()).toContain('会话一')
  expect(texts()).toContain('已归档')
}, 60_000)
