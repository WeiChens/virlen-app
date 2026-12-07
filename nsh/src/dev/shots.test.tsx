// 真机截图批（B6 遗留第 1 条：截图与人眼对拍）。
//
// 为什么单独一份文件：**无头跑不出图**（`app.screenshot` 在 headless 下不画东西），
// 只有 `--target windows` 之类的真平台开发宿主才有画面，而那些宿主需要显示后端，
// 不进 CI。所以这里不做像素断言 —— 几何与语义断言在 `host-shell-harness.test.tsx`。
//
// 用法（在 `nsh/` 下）：
//
//   nsh test src/dev/shots.test.tsx --target windows
//
// 产物落在当前目录（`nsh/`）的 `tmp-shots-*.png`（已进 `.gitignore`）：看观感、与桌面端同屏对拍。
// 不能自己建 `tmp-shots/` 目录：测试里的 `fs.mkdir` 要 `capabilities.fs.write`（未授权），
// 而 `app.screenshot(path)` 的写盘是宿主做的，不受那条限制。
// 新加一项就要能回答「这张图能看出什么代码里看不出的东西」，否则别加（基线在 `DESIGN.md`）。

import { expect, open, test } from 'nsh/test'

const DIR = 'tmp-shots'

type App = Awaited<ReturnType<typeof open>>

/**
 * 真平台守卫：headless 宿主不画东西，`app.screenshot` 会直接拒绝（"needs a real platform"）。
 * 那不是失败 —— 这份文件在无头环境只跑一遍导航（开抽屉 / 切分组 / 开检索面板），
 * 截图留给 `--target`。其余错误照招（不能把自己的错当成「无头很正常」吞掉）。
 */
async function shot(app: App, name: string): Promise<void> {
  try {
    await app.screenshot(`${DIR}-${name}.png`)
  } catch (error) {
    if (!String(error).includes('needs a real platform')) throw error
  }
}

async function openDesktop() {
  const app = await open('./host-shell-harness.tsx', { width: 1200, height: 800 })
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  return app
}

/** 等一等过渡（抽屉 / 弹簧 / 悬停），图里才是落定态。 */
const SETTLED = 350

test('截图：设置 · 数据与配置（左列 / 吸顶标题 / 行 / 保存条）', async () => {
  const app = await openDesktop()
  await app.press('id:host-settings')
  await app.waitFor('id:host-settings-drawer', { timeout: 10_000 })
  await app.wait(SETTLED)
  await shot(app, 'settings-data')
}, 60_000)

// 开关（Switch 底座的滑块位置就是这里第一次被看出来的）、分段控件、数字框、保存条计数
test('截图：设置 · 聊天（真开关 / 数字框 / 行分隔）', async () => {
  const app = await openDesktop()
  await app.press('id:host-settings')
  await app.waitFor('id:host-settings-drawer', { timeout: 10_000 })
  await app.press('id:host-settings-nav-chat')
  await app.waitFor('id:host-settings-hide-thinking', { timeout: 10_000 })
  await app.wait(SETTLED)
  await shot(app, 'settings-chat')
}, 60_000)

// 三段文字 + 展开的工具卡（含 edit_file 的 diff）+ 思考块收起态 + 动作条
test('截图：消息流（气泡 / 思考 / 工具卡 / diff）', async () => {
  const app = await openDesktop()
  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })
  await app.wait(SETTLED)
  await shot(app, 'messages')
}, 60_000)

// 浮层层级与遮罩色（U7 一直只能靠「理论上」判断的那一层）
test('截图：检索面板（浮层压在消息区之上）', async () => {
  const app = await openDesktop()
  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })
  await app.keyboard.press('Control+p')
  await app.wait(SETTLED)
  await shot(app, 'search-panel')
}, 60_000)

// 代码块全屏：`Dialog` 里重画一遍（不是把树上那块「提升」上来）
test('截图：代码块全屏（只读重画 + 语言标）', async () => {
  const app = await openDesktop()
  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })
  // harness 的尾条是一条 Markdown 排版样例（含 rust 代码块）
  await app.waitFor('label:全屏查看', { timeout: 10_000 })
  // 代码块右上角那颗（内置 copy 之外的第二颗，id 是应用自己的）
  await app.press('label:全屏查看')
  await app.waitFor('id:host-code-viewer', { timeout: 10_000 })
  expect(app.count('id:host-code-viewer')).toBe(1)
  await app.wait(SETTLED)
  await shot(app, 'code-viewer')
}, 90_000)

// 清单工具卡（`todo_write`）：折叠行说「更新了 N 项」→ 展开是勾选清单
test('截图：todo_write 清单（展开态）', async () => {
  const app = await openDesktop()
  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })
  await app.press('text:更新了 3 项任务')
  await app.waitFor('id:host-tool-todos', { timeout: 10_000 })
  expect(app.count('id:host-tool-todos')).toBe(1)
  await app.wait(SETTLED)
  await shot(app, 'todo-card')
}, 60_000)

// 滚动条：`mode: 'scrolling'` → 只有刚滚过的那一下看得见（真机上量 6pt 宽 / 圆角 3）
test('截图：滚动条（滚动中出现）', async () => {
  const app = await openDesktop()
  await app.press('text:会话二')
  await app.waitFor('id:host-messages', { timeout: 10_000 })
  await app.scroll('id:host-messages', -320)
  // `idle` 是 1200ms：滚完立刻拍，否则它已经淡出了
  await app.wait(150)
  await shot(app, 'scrollbar')
}, 60_000)

// 右侧锚点列表：两条以上用户消息才出现（一个点没有「跳」的意义）
test('截图：锚点列表（多条用户消息才出现）', async () => {
  const app = await openDesktop()
  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })
  await app.type('id:host-input', '第二轮提问')
  await app.keyboard.press('Enter')
  await app.waitFor('id:host-anchors', { timeout: 20_000 })
  expect(app.count('id:host-anchors')).toBe(1)
  await app.wait(SETTLED)
  await shot(app, 'anchors')
}, 90_000)

// 带 ANSI 的命令输出（B9）：颜色只能靠这张图看 —— span 是 `<Text>` 的子元素，
// 不是可查询视图（无头里 `id:host-ansi-t5` 查得到外壳，查不到每一段的颜色）。
// 图里要能同时看到：黄色警告、蓝色箭头、绿色 Compiling、红色 error，且没有 `[1m` 这种字面量。
test('截图：命令输出 · ANSI 颜色（警告 / 编译 / 报错 + 进度重画）', async () => {
  const app = await openDesktop()
  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })
  await app.press('id:host-tool-t5')
  await app.waitFor('id:host-ansi-t5', { timeout: 10_000 })
  expect(app.count('id:host-ansi-t5')).toBe(1)
  await app.wait(SETTLED)
  await shot(app, 'ansi-output')
}, 60_000)

// 思考块（12 篇）：收起时箭头根本不该出现（桌面端悬停才显）、展开后是常显的 ▾，
// 思考正文整块 40% 不透明 —— 这三件在无头里只能量到 `opacity` 与位置，"看着够不够淡" 只能看图。
test('截图：思考块（收起态 / 展开态）', async () => {
  const app = await openDesktop()
  await app.press('text:会话二')
  await app.waitFor('text:思考过程', { timeout: 10_000 })
  // 列表默认停在最新一条，思考块在上面：先往回滚一段。
  // **不碰标题行**：一碰鼠标就悬在那一行上，收起态那张图里会出现本该悬停才有的 ▸。
  await app.scroll('id:host-messages', -2000)
  await app.wait(SETTLED)
  await shot(app, 'reasoning-collapsed')
  await app.press('text:思考过程')
  await app.waitUntil(
    () => app.texts().join('\n').includes('再决定要不要改文件'),
    { timeout: 10_000 },
  )
  await app.wait(SETTLED)
  await shot(app, 'reasoning-expanded')
}, 60_000)

// 流式思考：竖线在呼吸、末尾一颗 7×20 的光标。"光标是不是跟在最后一行后面" 以及"减一级不透明的灰字
// 在深背景下还读得出来吗" 都只能真窗口看（本端没有运行期切深色的通道，见 DESIGN.md 偏差）。
test('截图：流式思考中（末尾光标）', async () => {
  const app = await openDesktop()
  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })
  // harness 的「流式」脚本：第一拍只推思考（约 1s），第二拍才给正文
  await app.type('id:host-input', '流式来一段')
  await app.keyboard.press('Enter')
  await app.waitUntil(
    () => app.texts().join('\n').includes('先读一下这段日志'),
    { timeout: 20_000 },
  )
  await app.wait(120)
  await shot(app, 'reasoning-streaming')
}, 90_000)

// 侧栏文件树（B10 / 19 D1）：展开两层 + 空目录 + 读失败一行，四件事在一张图里都能看见
// （图标 / 缩进 / 「这个目录是空的」/ 红色的「目录不存在：/broken」）。
test('截图：侧栏文件树（展开两层 + 空目录 + 读失败）', async () => {
  const app = await openDesktop()
  await app.press('text:会话二')
  await app.waitFor('id:host-file-tree', { timeout: 10_000 })
  await app.waitFor('text:README.md', { timeout: 10_000 })
  await app.press('id:host-file-src')
  await app.waitFor('text:app.tsx', { timeout: 10_000 })
  await app.press('text:dev')
  await app.waitFor('text:shots.test.tsx', { timeout: 10_000 })
  await app.press('id:host-file-broken')
  await app.waitFor('text:目录不存在：/broken', { timeout: 10_000 })
  await app.press('id:host-file-docs')
  await app.waitFor('text:这个目录是空的', { timeout: 10_000 })
  await app.wait(SETTLED)
  await shot(app, 'file-tree')
}, 60_000)

// 输入区（B11 对齐）：容器描边常驻 / 图片缩略条在容器**内** / 「+」按钮有描边 + 右上角数量角标。
// 这三件全是颜色与位置，无头里 query 得到节点但看不到差别，只能真机看图。
test('截图：输入区有图（角标 + 缩略条在容器内）', async () => {
  const app = await openDesktop()
  await app.press('text:会话二')
  await app.waitFor('id:host-input', { timeout: 10_000 })
  // 真机上 `paste` 把夹具图读成带字节的 `File`（同 host-attach 用例的第一条）
  await app.paste('id:host-input', { files: ['src/dev/fixtures/dot.png'] })
  await app.waitFor('id:host-pending-images', { timeout: 10_000 })
  expect(app.count('id:host-image-count')).toBe(1)
  await app.wait(SETTLED)
  await shot(app, 'composer-image')
}, 60_000)
