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

test('自定义语义色（accent / warning-soft）能当类名用', async () => {
  const app = await open('./ui-probe.tsx')
  // 透明时不报 backgroundColor，所以「有值」就说明真的上色了
  expect(app.viewStyle('id:accent')?.backgroundColor).toBeTruthy()
  expect(app.viewStyle('id:warning')?.backgroundColor).toBeTruthy()
})
