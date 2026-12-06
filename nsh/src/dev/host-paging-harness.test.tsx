// 历史分页的 UI 面：开会话只画尾部窗口 → 滚到顶自动补一页（顶部那枚按钮是同一动作的手动入口）
// → 到底后入口收起。
//
// 引擎是替身（见 host-paging-harness.tsx 文件头）：真引擎在无头环境是空库，没有第二页可翻。

import { expect, open, test } from 'nsh/test'

/** 桌面尺寸（1200×800，同 `nsh.json`）：本机模式是桌面端本身，手机宽下侧栏一占主区就没了。 */
async function openDesktop() {
  return open('./host-paging-harness.tsx', { width: 1200, height: 800 })
}

test('历史分页：只画尾部窗口；滚到顶自动补一页，到底后入口收起', async () => {
  const app = await openDesktop()
  await app.waitFor('text:长会话', { timeout: 30_000 })
  await app.press('text:长会话')
  await app.waitFor('text:最新的回复', { timeout: 10_000 })

  const texts = (): string => app.texts().join('\n')
  // 开会话只回一页：更早的那两条还没上屏
  expect(texts()).not.toContain('很早的一条')

  // 滚到顶：`List` 的 `onLoadMoreAtStart` 自动补一页（用户不必先去找按钮）。
  // 那枚按钮只在「自动没触发」时兜底（也是「上面还有」的可见提示），所以不在这里点它。
  await app.scroll('id:host-messages', -6000)
  await app.waitFor('text:很早的一条', { timeout: 10_000 })

  // 前插：更早的在上，原本的第一条还在它下面（滚动位置由 maintainVisibleContentPosition 保住）
  expect(texts().indexOf('很早的一条')).toBeLessThan(texts().indexOf('填充第 1 条'))
  // 到底了：入口自己收起来（留着只会让用户反复点一个永远没结果的东西）
  await app.waitUntil(() => !app.shows('id:host-load-older'), { timeout: 10_000 })
}, 60_000)
