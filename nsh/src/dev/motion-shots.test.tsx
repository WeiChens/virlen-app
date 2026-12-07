// 动画类动效的真窗口校验（B7 遗留第 4 条）：**两帧像素不同**才算动画真的在跑。
//
// 为什么需要这份文件：无头宿主不画东西，几何断言也看不出「有没有动」——
// `keyframes` / `AnimatedValue` 在无头里只是把终值写上去。凡是要证明「真机上一帧一帧在动」的，
// 只能落在有显示后端的宿主上，所以这份文件**只在 `--target windows` 时有意义**（不进 CI）。
//
// 用法（在 `nsh/` 下）：
//
//   nsh test src/dev/motion-shots.test.tsx --target windows
//
// 每一段都配一条**静止对照**：先证明「不动的时候两帧逐字节相同」，再说「动的时候不同」——
// 否则任何噪声（光标闪烁、屏幕重绘）都能让断言通过，那样的用例等于没写。
//
// 覆盖的两段 + 一条静止对照（其余几段的缺口见文件尾）：波浪字「AI 正在…」/ 流式思考竖线的呼吸。
// ⚠️ **一次性入场动效拍不到**：`waitFor` / `press` 这些步骤都要等 app 静下来才返回，
// 所以 Toast 的入场（140ms 淡入 + y 位移）在第一帧已经是落定态 —— 实测「两帧不同」为 false。
// 这类只能靠真窗口的肉眼或录屏，截图逐帧采样做不到（不是没试）。

import { expect, open, test } from 'nsh/test'

const DIR = 'tmp-shots'

type App = Awaited<ReturnType<typeof open>>

async function openDesktop() {
  const app = await open('./host-shell-harness.tsx', { width: 1200, height: 800 })
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  return app
}

/**
 * 把焦点从输入框挪开并把画面稳下来。
 *
 * ⚠️ **必须**挪：输入框有焦点时光标在闪（约 0.53s 一轮）——那是逐帧变化，
 * 不摘掉它，静止对照永远过不去，而「两帧不同」也就失去意义（闪一下就满足）。
 * 用 `Tab` 而不是点别处：`List` 不可点，而按一颗按钮会改变画面。
 */
async function idle(app: App): Promise<void> {
  await app.keyboard.press('tab')
  await app.wait(200)
}

function sameBytes(a: Uint8Array, b: Uint8Array): boolean {
  if (a.length !== b.length) return false
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return false
  return true
}

/**
 * 隔 `gap` 毫秒拍两帧，问「像素变了吗」。
 *
 * 返回 `null` 表示这台宿主不画图（无头）：调用方跳过断言，不让一份只在真机有意义的文件
 * 在无头门禁里假红。`app.screenshot` 在 headless 下抛 "needs a real platform"。
 */
async function framesDiffer(app: App, name: string, gap: number): Promise<boolean | null> {
  let first: Uint8Array
  try {
    first = await app.screenshot(`${DIR}-motion-${name}-a.png`)
  } catch (error) {
    if (!String(error).includes('needs a real platform')) throw error
    return null
  }
  await app.wait(gap)
  const second = await app.screenshot(`${DIR}-motion-${name}-b.png`)
  return !sameBytes(first, second)
}

test('动效 · 静止对照：不动的时候两帧逐字节相同', async () => {
  const app = await openDesktop()
  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })
  await idle(app)
  const differs = await framesDiffer(app, 'idle', 400)
  if (differs === null) return
  // 不同 = 这份校验的前提不成立（有别的逐帧变化，比如光标），后面几条「在动」会变成假通过
  expect(differs).toBe(false)
}, 60_000)

test('动效 · 波浪字：跑起来就在跳，停下就静', async () => {
  const app = await openDesktop()
  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })
  await idle(app)

  // 「排队」这条脚本不给 run-end：这一轮就停在进行中（波浪字与侧栏忙点都挂着）
  await app.type('id:host-input', '先排队别结束')
  await app.keyboard.press('Enter')
  await app.waitFor('id:host-working', { timeout: 20_000 })
  await idle(app)

  const moving = await framesDiffer(app, 'wave', 260)
  if (moving === null) return
  expect(moving).toBe(true)

  // 停掉这一轮：波浪字撤掉，画面回到静止（同一条用例里再验一次「不动就相同」）
  await app.press('id:host-stop')
  await app.waitUntil(() => app.count('id:host-working') === 0, { timeout: 10_000 })
  await idle(app)
  expect(await framesDiffer(app, 'wave-stopped', 400)).toBe(false)
}, 90_000)

test('动效 · 思考竖线：流式思考期间在呼吸', async () => {
  const app = await openDesktop()
  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })
  await idle(app)

  // 「流式」脚本每 ~1s 推一段 reasoning：思考块的竖线走 `pulse` 循环
  await app.type('id:host-input', '流式来一段')
  await app.keyboard.press('Enter')
  await app.waitUntil(() => app.texts().join('\n').includes('先读一下这段日志'), { timeout: 20_000 })
  await idle(app)

  const moving = await framesDiffer(app, 'thinking', 260)
  if (moving === null) return
  expect(moving).toBe(true)
}, 90_000)

// 没覆盖到的几段（缺口写在这里，别以为「都验过了」）：
// - **转圈**（`SPIN_*`，只用在重试图标）：真引擎的「模型请求失败重试」在本替身里没有入口；
// - **状态点脉冲**（工具进行中）：替身的工具结果一次性到，没有「pending 工具」这一态；
// - **侧栏「在忙」圆点**（脉冲 + 涟漪）：与波浪字同一个触发（`working`），但圆点在侧栏 6pt 大小，
//   两帧差几个像素也算「不同」—— 它能过的原因会与波浪字混在一起，单独立一条反而看不出是谁在动；
// - **Toast 入场 / logo 入场 / 展开淡入**（一次性）：见文件头的「拍不到」。
