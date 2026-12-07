// 控件层依赖的两条运行时事实（见 `ui-probe.tsx` 头注释）：class 能跟着状态变、
// 自定义语义色类真的上色。断言里只写「变没变 / 有没有」，不写死颜色值 ——
// 色值是 theme.json 的事，改了不该让用例红。

import { expect, open, test } from 'nsh/test'

test('class 表达式重算后外观真的变（flat → tool）', async () => {
  const app = await open('./ui-probe.tsx')
  const before = app.viewStyle('id:by-class')?.backgroundColor
  await app.press('id:toggle')
  const after = app.viewStyle('id:by-class')?.backgroundColor

  expect(typeof before).toBe('string')
  expect(before === after).toBe(false)
})

test('自定义语义色（accent / warning-soft / 带 alpha 的 assistant-bubble）能当类名用', async () => {
  const app = await open('./ui-probe.tsx')
  // 透明时不报 backgroundColor，所以「有值」就说明真的上色了
  expect(app.viewStyle('id:accent')?.backgroundColor).toBeTruthy()
  expect(app.viewStyle('id:warning')?.backgroundColor).toBeTruthy()
  // 8 位十六进制（#RRGGBBAA）：桌面端助手气泡就是 #f1f1f3e5
  expect(app.viewStyle('id:assistant-bubble')?.backgroundColor).toBeTruthy()
})

/**
 * 图片「只给上限」能不能按原比例自适应（决定气泡里图片条的写法）。
 *
 * 桌面端的气泡图靠 `max-height: 210px` + 不写宽高 + `object-fit: contain` 自适应；
 * 本端若拿不到原图尺寸，就只能退回固定正方形缩略（裁切 / 留白都比「撑破气泡」好）。
 */
test('图片：只给 maxHeight / maxWidth 也能排出原比例（拿到自然尺寸）', async () => {
  const app = await open('./ui-probe.tsx')
  await app.waitUntil(() => app.layout('id:image-natural') !== null, { timeout: 10_000 })
  const box = app.layout('id:image-natural')!
  // 列容器里不写 alignSelf：**会被拉满容器宽**（无头视口 390）—— 这是坑，钉一条让它不再悄悄复现
  expect(box.width).toBeGreaterThan(16)
})

test('图片：不被打包拉满时按自然尺寸排（alignSelf: flex-start）', async () => {
  const app = await open('./ui-probe.tsx')
  await app.waitUntil(() => app.layout('id:image-fit') !== null, { timeout: 10_000 })
  const box = app.layout('id:image-fit')!
  expect(box.width).toBe(16)
  expect(box.height).toBe(16)
})

test('图片：给高 + aspectRatio 能等比（拿到原图尺寸后的写法）', async () => {
  const app = await open('./ui-probe.tsx')
  await app.waitUntil(() => app.layout('id:image-ratio') !== null, { timeout: 10_000 })
  const box = app.layout('id:image-ratio')!
  expect(box.height).toBe(210)
  expect(box.width).toBe(210)
})

/**
 * 悬停显形能不能只用 class 表达（`group` + `group-hover:opacity-100`）。
 *
 * 消息动作条（11 篇）、思考块箭头（12 篇）、工具卡悬停底（14 篇）都靠它：
 * `List` 回收单元格，行里不能建 signal，所以「悬停才出现」只有这一条路。
 */
test('悬停：`group` + `group-hover:opacity-100` 真的会在悬停后显形', async () => {
  const app = await open('./ui-probe.tsx', { platform: 'windows' })
  await app.waitUntil(() => app.viewStyle('id:hover-child') !== null, { timeout: 10_000 })
  expect(app.viewStyle('id:hover-child')?.opacity).toBe(0)
  await app.hover('id:hover-group')
  await app.wait(100)
  expect(app.viewStyle('id:hover-child')?.opacity).toBe(1)
})

/**
 * `style` 里的表达式会不会跟着 signal 重算。
 *
 * 长正文折叠（`maxHeight` / `overflow`）与「显示更多」都押在它上面：
 * 值取决于展开态与窗高，两者都会变。坏掉的表现是「按钮点了、高度没动」，不报错。
 */
test('style 表达式会跟着 signal 重算', async () => {
  const app = await open('./ui-probe.tsx')
  await app.waitUntil(() => app.layout('id:style-live') !== null, { timeout: 10_000 })
  expect(app.layout('id:style-live')?.height).toBe(10)
  await app.press('id:toggle')
  await app.wait(100)
  expect(app.layout('id:style-live')?.height).toBe(40)
})

/**
 * 软换行：Markdown 里的**单个换行**画成什么。
 *
 * 桌面端 `.md-p { white-space: pre-wrap }` 把他当成真换行（不并成空格）；本端框架若也这样，
 * `domain/soft-break.ts` 就不需要存在 —— 而它若把单换行并成空格，就必须自己插硬换行。
 * 两个写法都试（行尾两空格 / 行尾反斜杠），因为「哪个真生效」只有框架说了算。
 */
test('软换行：单换行并成空格；行尾两空格与行尾反斜杠都能换行', async () => {
  const app = await open('./ui-probe.tsx')
  await app.waitUntil(() => app.layout('id:md-soft') !== null, { timeout: 10_000 })
  const soft = app.layout('id:md-soft')!.height
  const spaces = app.layout('id:md-hard-space')!.height
  const slash = app.layout('id:md-hard-slash')!.height
  // 一行 22（`fontSize 14` / `lineHeight 22`）；三段文字真换行就是 66
  expect(soft).toBeLessThan(40)
  expect(spaces).toBeGreaterThan(soft + 20)
  expect(slash).toBeGreaterThan(soft + 20)
})
