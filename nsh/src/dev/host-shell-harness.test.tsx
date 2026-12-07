// 桌面骨架的 UI 面：侧栏列出会话、点一行 → 工具栏标题与消息区都换成那一行。
//
// 引擎是替身（见 host-shell-harness.tsx 文件头）：真引擎在无头环境是空库，点不出两条会话。

import { expect, open, test } from 'nsh/test'

/**
 * 开屏就是桌面尺寸（1200×800，同 `nsh.json`）。
 *
 * 无头引擎默认给的是手机尺寸（390×844）：本机模式是**桌面端本身**，在 390 宽下
 * 侧栏 260 一占，主区只剩 130 —— 工具栏里的标题被挤成 0 宽、直接从树上消失，
 * 测出来的失败与真窗口无关。尺寸在 `open` 时给，免得多一次先按手机宽的布局。
 *
 * `height` 只在「短窗下会不会溢出」那类用例里给（设置左列要滚、消息区一屏装不下）。
 */
async function openDesktop(
  options: {
    storage?: Record<string, string>
    platform?: 'windows'
    height?: number
    scheme?: 'dark'
  } = {},
) {
  const app = await open('./host-shell-harness.tsx', {
    width: 1200,
    height: options.height ?? 800,
    storage: options.storage ?? null,
    // 无头默认是 iOS：要模拟**右键**（桌面才有鼠标）的用例必须报成桌面平台
    platform: options.platform ?? null,
    // 系统外观（默认跟随系统）：深色档只靠这一条，不需要去点设置
    colorScheme: options.scheme ?? null,
  })
  return app
}

/**
 * 像素断言：**±1pt 容差**（真机专用，无头下取到的本来就是整数）。
 *
 * 真机（`nsh test --target windows`）给的布局是「设备像素 ÷ DPR」的浮点数：同一个 45
 * 在 150% 缩放下量到 44.66666793823242。差这一个点看不出任何视觉差异，但 `toBe` 会红在
 * 舍入上 —— 而这样一红，整套真机用例就没人看了。
 *
 * 容差不影响判据：样式错的时候差的是 3pt 以上（间距档是 4 / 8 / 12）。
 */
function expectPt(actual: number | undefined, expected: number, tolerance = 1): void {
  const value = actual ?? Number.NaN
  expect(value).toBeGreaterThanOrEqual(expected - tolerance)
  expect(value).toBeLessThanOrEqual(expected + tolerance)
}

test('桌面骨架：侧栏两条会话 → 点一下标题与消息都换', async () => {
  const app = await openDesktop()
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
  const app = await openDesktop()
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

test('侧栏：重命名 → 标题真的换；删除 → 菜单确认后行消失并回欢迎态', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  const texts = (): string => app.texts().join('\n')

  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })

  // 动作在会话行的右键菜单里（无头跑不了右键，底部的「会话操作」是同一份菜单）
  await app.press('id:host-session-actions')
  await app.waitFor('text:重命名', { timeout: 10_000 })
  await app.press('text:重命名')
  // 输入框在主区顶部（不在行内，避开回收与重插两个坑）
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

  // 删除不可逆：菜单项只是叫出确认框，真删在那一层之后
  await app.press('id:host-session-actions')
  await app.waitFor('text:删除', { timeout: 10_000 })
  await app.press('text:删除')
  await app.waitFor('id:host-delete-confirm', { timeout: 10_000 })
  expect(texts()).toContain('改名后的会话')

  await app.press('id:host-delete-confirm')
  const gone = Date.now() + 10_000
  while (texts().includes('改名后的会话') && Date.now() < gone) {
    await app.wait(50)
  }
  expect(texts()).not.toContain('改名后的会话')
  // 删的是当前会话 → 回到欢迎态（不是留在一条已不存在的会话上）
  expect(texts()).toContain('新对话')
}, 60_000)

test('侧栏：宽度与收起态从存储读回；开关能收起 / 叫回', async () => {
  // 预置一份偏好：既让用例不依赖上一条留下的状态，也验证「启动时按上一次的宽度排」
  const app = await openDesktop({
    storage: {
      'host.sidebar': JSON.stringify({ sidebarWidth: 320, sidebarCollapsed: false }),
    },
  })
  await app.waitFor('id:host-sidebar', { timeout: 30_000 })

  // 判据用 `layout`（`null` = 没排上）而不是 `shows` / `texts`：面板 `visible={false}` 时
  // 子视图仍在树上，且 `texts()` 会滞后一帧左右才不再报它们（会随机假阳）
  const shown = (): boolean => app.layout('id:host-sidebar') !== null

  // 启动就按 320 排（不是默认 260）—— 宽度是持久化的
  await app.waitUntil(() => app.layout('id:host-main')?.x === 320, { timeout: 10_000 })

  expect(shown()).toBe(true)
  await app.press('id:host-sidebar-toggle')
  await app.waitUntil(() => !shown(), { timeout: 10_000 })
  // 收起 = 真不占位置；主区与那颗开关必须在（否则没路把它叫回来）
  expect(app.shows('id:host-main')).toBe(true)
  // 收起态是落盘的（`Storage` 的 `host.sidebar`）：重启后不该又展开
  expect(JSON.parse(app.storage()['host.sidebar'] ?? '{}').sidebarCollapsed).toBe(true)

  await app.press('id:host-sidebar-toggle')
  await app.waitUntil(() => shown(), { timeout: 10_000 })
  expect(JSON.parse(app.storage()['host.sidebar'] ?? '{}').sidebarCollapsed).toBe(false)
  // 展开后回到 320（收起不写宽度 0）
  expect(app.layout('id:host-main')?.x).toBe(320)
}, 60_000)

test('侧栏：置顶进最上面一组；归档行消失，可被「显示已归档」找回', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  const texts = (): string => app.texts().join('\n')

  // 会话一是 30 天前的（在「更早」组里）：置顶后应该跑到最上面一组
  await app.press('text:会话一')
  await app.waitFor('id:host-session-actions', { timeout: 10_000 })
  await app.press('id:host-session-actions')
  await app.waitFor('text:置顶', { timeout: 10_000 })
  await app.press('text:置顶')

  // 置顶组的标题与行都在最上面（不在底部再按一次按钮，菜单里就是这条动作）
  const pinned = Date.now() + 10_000
  while (!texts().includes('置顶') && Date.now() < pinned) {
    await app.wait(50)
  }
  expect(app.texts().indexOf('置顶')).toBeLessThan(app.texts().indexOf('会话一'))
  expect(app.texts().indexOf('会话一')).toBeLessThan(app.texts().indexOf('今天'))

  // 归档：默认收起来（行消失），并且出现「显示已归档（1）」开关
  await app.press('id:host-session-actions')
  await app.waitFor('text:归档', { timeout: 10_000 })
  await app.press('text:归档')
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

test('侧栏：会话行右键就弹同一份菜单（不用先选中）', async () => {
  const app = await openDesktop({ platform: 'windows' })
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  const texts = (): string => app.texts().join('\n')

  // 右键**不经**选中：动作属于那一行（底部那颗「会话操作」只是同一份菜单的第二入口）
  await app.rightClick('text:会话一')
  await app.waitFor('text:置顶', { timeout: 10_000 })
  expect(texts()).toContain('重命名')
  expect(texts()).toContain('删除')

  // 菜单里选了哪条就作用在哪条：置顶会话一后它进「置顶」组
  await app.press('text:置顶')
  const pinned = Date.now() + 10_000
  while (!texts().includes('置顶') && Date.now() < pinned) {
    await app.wait(50)
  }
  expect(app.texts().indexOf('置顶')).toBeLessThan(app.texts().indexOf('会话一'))
}, 60_000)

test('消息检索：搜得到就跳得过去（并回到对话区）', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  const texts = (): string => app.texts().join('\n')

  await app.press('id:host-search')
  await app.waitFor('id:host-search-input', { timeout: 10_000 })
  // 还没输入：说「输入关键词后按回车」，而不是「没有匹配」（两个不同的事实）
  expect(texts()).toContain('输入关键词后按回车')

  await app.type('id:host-search-input', '时间')
  await app.submit('id:host-search-input')
  await app.waitFor('id:host-search-list', { timeout: 10_000 })
  expect(texts()).toContain('命中：时间')
  // 命中行要说清「在哪条会话里」
  expect(texts()).toContain('会话二')
  expect(texts()).toContain('会话一')

  // 点第一条（两条命中文本相同：按出现顺序取第 0 条 = 会话二那条）
  await app.press('text:命中：时间 >> nth=0')
  await app.waitUntil(() => app.layout('id:host-search-panel') === null, { timeout: 10_000 })
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })
}, 60_000)

test('消息气泡：带图的历史消息会显示成真图', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  await app.press('text:会话一')
  await app.waitFor('text:这是会话一的消息', { timeout: 10_000 })

  // 图由 `readAttachment` 异步拉回：拉到之前是占位，拉到之后才是 `<Image>`
  await app.waitFor('id:host-message-image', { timeout: 10_000 })
  expect(app.layout('id:host-message-image')).not.toBeNull()
  // 正文照旧在（有图不能把文本吞了）
  expect(app.texts().join('\n')).toContain('这张图是什么')
}, 60_000)

test('消息检索：角色分段换结果、加载更多是追加而不是替换', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  const lines = (): string[] => app.texts()

  await app.press('id:host-search')
  await app.waitFor('id:host-search-input', { timeout: 10_000 })
  await app.type('id:host-search-input', '时间')
  await app.submit('id:host-search-input')
  await app.waitFor('id:host-search-list', { timeout: 10_000 })

  // 第一页两条（我 / AI）；引擎说还有 → 底部那颗按钮在位
  expect(lines()).toContain('命中：时间')
  expect(lines()).toContain('命中：时间（会话一）')
  await app.waitFor('id:host-search-more', { timeout: 10_000 })

  // 加载更多：工具那条进来，前两条还在（替换而不是追加就会只剩一条）
  await app.press('id:host-search-more-button')
  await app.waitFor('text:命中：时间（工具）', { timeout: 10_000 })
  expect(lines()).toContain('命中：时间')
  expect(lines()).toContain('命中：时间（会话一）')
  // 第二页没有更多 → 按钮收起（不是永远显示「还有更多」）
  await app.waitUntil(() => app.layout('id:host-search-more') === null, { timeout: 10_000 })

  // 换角色即重查：只剩工具那条
  await app.press('id:host-search-role-tool')
  await app.waitUntil(() => !lines().includes('命中：时间（会话一）'), { timeout: 10_000 })
  expect(lines()).toContain('命中：时间（工具）')
  expect(lines()).not.toContain('命中：时间')
}, 60_000)

test('快捷键：输入框里也生效（切侧栏不丢草稿）', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  const shown = (): boolean => app.layout('id:host-sidebar') !== null
  expect(shown()).toBe(true)

  // 正在打字时也生效：mod+b 照常收起 / 展开（它不是打字键，输入框没有自己的 Ctrl+B 语义）
  await app.press('text:会话一')
  await app.waitFor('id:host-input', { timeout: 10_000 })
  await app.type('id:host-input', '打字中')
  await app.keyboard.press('mod+b')
  await app.waitUntil(() => !shown(), { timeout: 10_000 })
  // 草稿不因为收起侧栏而丢（切宽度不是切会话）
  expect(app.value('id:host-input')).toBe('打字中')

  await app.keyboard.press('mod+b')
  await app.waitUntil(() => shown(), { timeout: 10_000 })
  expect(app.value('id:host-input')).toBe('打字中')
}, 60_000)

test('快捷键：mod+k 把焦点送进侧栏搜索，mod+p 开关检索面板，mod+n 回新对话', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })

  // mod+k：焦点落到侧栏搜索框（用「接着按的键落在哪儿」验，而不是猜焦点）
  await app.keyboard.press('mod+k')
  await app.wait(200)
  await app.keyboard.press('v')
  await app.waitUntil(() => app.value('id:host-session-search') !== '', { timeout: 10_000 })
  expect(app.value('id:host-session-search')).toBe('v')

  // 收起状态下 mod+k：先展开再聚焦（焦点不能落在看不见的输入框上）
  await app.press('id:host-sidebar-toggle')
  await app.waitUntil(() => app.layout('id:host-sidebar') === null, { timeout: 10_000 })
  await app.keyboard.press('mod+k')
  await app.waitUntil(() => app.layout('id:host-sidebar') !== null, { timeout: 10_000 })
  await app.keyboard.press('w')
  await app.waitUntil(() => app.value('id:host-session-search') === 'vw', { timeout: 10_000 })

  // mod+p：开关式（再按一次关）——与桌面端 Ctrl+P 同口径（那边也是再按一次关）
  await app.keyboard.press('mod+p')
  await app.waitFor('id:host-search-panel', { timeout: 10_000 })
  await app.keyboard.press('mod+p')
  await app.waitUntil(() => app.layout('id:host-search-panel') === null, { timeout: 10_000 })

  // mod+n：新建会话 = 回对话区（替身引擎把 null 认成第一条会话，所以钉的是「面板关了、会话换回来了」）
  await app.keyboard.press('mod+p')
  await app.waitFor('id:host-search-panel', { timeout: 10_000 })
  await app.keyboard.press('mod+n')
  await app.waitUntil(() => app.layout('id:host-search-panel') === null, { timeout: 10_000 })
  await app.waitFor('text:会话二', { timeout: 10_000 })
}, 60_000)

test('Escape：检索面板先清关键词再关；改名条 Esc = 取消', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })

  await app.press('id:host-search')
  await app.waitFor('id:host-search-input', { timeout: 10_000 })
  await app.type('id:host-search-input', '时间')
  expect(app.value('id:host-search-input')).toBe('时间')

  // 第一次 Esc：只清词（面板还在）—— 否则「清空重搜」会变成「关掉重开」
  await app.keyboard.press('escape')
  await app.waitUntil(() => app.value('id:host-search-input') === '', { timeout: 10_000 })
  expect(app.layout('id:host-search-panel')).not.toBeNull()

  // 第二次 Esc：关面板回对话区
  await app.keyboard.press('escape')
  await app.waitUntil(() => app.layout('id:host-search-panel') === null, { timeout: 10_000 })

  // 改名条：Esc 取消，标题不变
  await app.press('text:会话二')
  await app.waitFor('id:host-session-actions', { timeout: 10_000 })
  await app.press('id:host-session-actions')
  await app.waitFor('text:重命名', { timeout: 10_000 })
  await app.press('text:重命名')
  await app.waitFor('id:host-rename-input', { timeout: 10_000 })
  await app.clear('id:host-rename-input')
  await app.type('id:host-rename-input', '不保存的名字')
  await app.keyboard.press('escape')
  await app.waitUntil(() => app.layout('id:host-rename-bar') === null, { timeout: 10_000 })
  const texts = app.texts().join('\n')
  expect(texts).toContain('会话二')
  expect(texts).not.toContain('不保存的名字')
}, 60_000)

test('工具卡：改文件的调用展开后是 diff（不再摊一份入参 JSON）', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })

  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })

  // 折叠态不出 diff：先按掉「没展开就没细节」这条
  expect(app.texts().join('\n')).not.toContain('let mut total')
  await app.press('text:edit_file')
  await app.waitUntil(() => app.texts().join('\n').includes('let mut total'), { timeout: 10_000 })

  const shown = app.texts().join('\n')
  // 上下一行没动 → keep；改的那行 → 一删一增；尾部多的那行 → 新增
  expect(shown).toContain('fn step() {')
  expect(shown).toContain('-    let total = 0;')
  expect(shown).toContain('+    let mut total = 0;')
  expect(shown).toContain('+    retry();')
  // 有 diff 就不再画入参 JSON（同一份 old/new 摆两遍只会互相挤）
  expect(shown).not.toContain('expected_hash')
}, 60_000)

test('命令输出带 ANSI：转义不露头、按颜色分段（B9）', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })

  // 折叠态不出（与其它工具卡一致）
  expect(app.count('id:host-ansi-t5')).toBe(0)
  await app.press('id:host-tool-t5')
  await app.waitFor('id:host-ansi-t5', { timeout: 10_000 })

  const shown = app.texts().join('\n')
  // 正文在（三段颜色区都读得到字）
  expect(shown).toContain('unused variable')
  expect(shown).toContain('src/agent/loop.rs:12:9')
  expect(shown).toContain('Compiling')
  expect(shown).toContain('could not compile')
  // 转义序列不许以任何形态露头
  expect(shown).not.toContain('\u001b')
  expect(shown).not.toContain('[1m')
  expect(shown).not.toContain('[0m')
  expect(shown).not.toContain('[33m')
  // `\r` 回行首重画：只留最后一次的进度（不留下前半截）
  expect(shown).toContain('100%')
  expect(shown).not.toContain('10%')
}, 60_000)

test('忙时：发送 = 排队（显示「已排队 N 条」，可逐条移出）', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })

  // 替身引擎：正文带「排队」就不推 run-end（模拟一轮还在跑）
  await app.type('id:host-input', '排队一')
  await app.press('id:host-send')

  // 忙时发送那颗改叫「排队发送」—— 它是纯图标键（15 篇 §3.3），文案只在无障碍名里
  await app.waitFor('label:排队发送', { timeout: 10_000 })
  expect(app.shows('id:host-stop')).toBe(true)

  await app.type('id:host-input', '排队二')
  await app.press('id:host-send')
  const texts = (): string => app.texts().join('\n')
  await app.waitFor('text:已排队 1 条（这一轮结束后自动发送）', { timeout: 10_000 })
  expect(texts()).toContain('排队二')

  await app.press('id:host-queue-remove')
  await app.waitUntil(() => !texts().includes('已排队'), { timeout: 10_000 })
}, 60_000)

test('思考过程：正文到了收成一行标题（不占预览行），点开才给全文', async () => {
  // 要验「展开态常显 / 收起态悬停才显」就必须有鼠标：无头默认是 iOS，`hover` 无效
  const app = await openDesktop({ platform: 'windows' })
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })

  const texts = (): string => app.texts().join('\n')
  // 已经答完的那一条：思考折叠成一行标题，正文不在屏上（也不放「最后一行」当预览：
  // 思考能有几万字，一行预览既读不出内容、流式里还会每帧跳一下）
  await app.waitFor('text:思考过程', { timeout: 10_000 })
  expect(texts()).not.toContain('先看一下时间。')
  expect(texts()).not.toContain('再决定要不要改文件。')

  // 箭头与间距（12 篇 §3.2 / §3.4）：收起态**看不见**（悬停标题行才出现 ▸），展开后常显 ▾
  const arrow = 'id:host-msg-reasoning-arrow-a2'
  expect(app.viewStyle(arrow)?.opacity).toBe(0)
  // 思考块下外边距 4（桌面端 `.reasoning-block { margin: 0 0 4px }`）：气泡列没有 `gap`，
  // 每个孩子自己给间距，所以这里必须是 4 —— 列 gap 一旦加回来就会变成 4+gap
  const block = app.layout('id:host-msg-reasoning-a2')!
  const bubble = app.layout('id:host-msg-bubble-a2')!
  expectPt(bubble.y - (block.y + block.height), 4)

  await app.press('text:思考过程')
  await app.waitUntil(() => texts().includes('先看一下时间。'), { timeout: 10_000 })
  expect(app.viewStyle(arrow)?.opacity ?? 1).toBe(1)

  // 思考正文是**两行**（`先看一下时间。\n再决定要不要改文件。`）：桌面端 `white-space: pre-wrap`
  // 把单个换行原样画出来，本端靠 `domain/soft-break.ts` 补（12 × 1.5 = 18/行）。
  // 展开后块高 - 收起时块高 = 4（列 gap）+ 36（两行）+ 2（段落下距）；只一行时是 4 + 18 + 2。
  const expanded = app.layout('id:host-msg-reasoning-a2')!
  expectPt(expanded.height - block.height, 42)

  // 动作条的上外边距 4（桌面端 `.message-actions { margin-top: 4px }`）：同一列里的第二处间距
  const actions = app.layout('id:host-msg-actions-a2')!
  expectPt(actions.y - (bubble.y + bubble.height), 4)

  // 再收起：把鼠标移开 → 箭头又看不见了；回到标题行 → 它冒出来（桌面端 `:hover .collapsed-icon`）
  await app.press('text:思考过程')
  await app.waitUntil(() => !texts().includes('先看一下时间。'), { timeout: 10_000 })
  await app.hover('id:host-input')
  await app.waitUntil(() => app.viewStyle(arrow)?.opacity === 0, { timeout: 10_000 })
  await app.hover('id:host-msg-reasoning-header-a2')
  await app.waitUntil(() => app.viewStyle(arrow)?.opacity === 1, { timeout: 10_000 })
}, 60_000)

test('正文：单个换行画成真的换行（框架会并成空格，`domain/soft-break.ts` 补硬换行）', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })

  // 样例里那两句在源码里只隔一个换行（`完事。\n顺手把 clippy 也跑一遍。`）。
  // 无障碍文本里带 `\n` 就说明真的换行了；并成空格就是这层预处理没接上。
  const texts = (): string => app.texts().join('\n')
  await app.waitUntil(() => texts().includes('完事。\n顺手把 clippy 也跑一遍。'), { timeout: 10_000 })
}, 60_000)

test('深色档：系统外观变深时 token 真的重算（不用点设置）', async () => {
  // 主题默认跟随系统（`theme: 'system'`）—— `open({ colorScheme })` 换的就是**系统外观**，
  // 所以深色档一直是可验的（之前多篇写的「本端没有用例层切深色的通道」是错的，见 08 §8.40）
  const bubble = async (scheme?: 'dark'): Promise<string> => {
    const app = await openDesktop({ scheme })
    await app.waitFor('id:host-session-list', { timeout: 30_000 })
    await app.press('text:会话二')
    await app.waitFor('id:host-msg-bubble-a2', { timeout: 10_000 })
    return String(app.viewStyle('id:host-msg-bubble-a2')?.backgroundColor ?? '')
  }
  const light = await bubble()
  const dark = await bubble('dark')
  // 只断言「变了」：色值是 theme.json 的事（亮 #f1f1f3e5 / 暗 #31324495）
  expect(light.length).toBeGreaterThan(0)
  expect(dark.length).toBeGreaterThan(0)
  expect(light === dark).toBe(false)
}, 60_000)

test('流式：思考先摊开上屏，正文逐帧接在后面（不等一轮结束）', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })

  const texts = (): string => app.texts().join('\n')
  await app.type('id:host-input', '流式一把')
  await app.press('id:host-send')

  // 第一拍：只有思考 —— 标题说「正在思考…」、思考正文直接摊开（不等正文）
  await app.waitUntil(() => texts().includes('正在思考…'), { timeout: 10_000 })
  expect(texts()).toContain('先读一下这段日志。')
  // 还没有正文：灰气泡不该先画出来（那时它就是一块空灰斑）
  expect(texts()).not.toContain('结论：')

  // 第二拍：正文第一段到了 → 思考收成标题（并带上引擎给的思考用时）
  await app.waitUntil(() => texts().includes('结论：'), { timeout: 10_000 })
  expect(texts()).toContain('思考过程')
  expect(texts()).toContain('1.2s')
  // 收起是「跟着正文一起发生」的一刻，给它几帧落地（别在未完成的帧上断言）
  await app.waitUntil(() => !texts().includes('再确认崩溃点位置。'), { timeout: 5_000 })

  // 第三拍：增量接在同一段正文后面（不是换行也不是新气泡）
  await app.waitUntil(() => texts().includes('结论：是超时重试把连接占满了。'), { timeout: 10_000 })
}, 60_000)

test('输入区：草稿按会话分开（切走再切回来还在，且不串台）', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })

  await app.press('text:会话一')
  await app.waitFor('text:这是会话一的消息', { timeout: 10_000 })
  await app.type('id:host-input', '会话一的草稿')
  expect(app.value('id:host-input')).toBe('会话一的草稿')

  // 切到别的会话：不该看见上一个会话没发出去的字
  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })
  expect(app.value('id:host-input')).toBe('')
  await app.type('id:host-input', '会话二的')

  // 切回来：自己那格字还在
  await app.press('text:会话一')
  await app.waitFor('text:这是会话一的消息', { timeout: 10_000 })
  expect(app.value('id:host-input')).toBe('会话一的草稿')
}, 60_000)

test('输入区：切会话后键盘回到输入区（焦点没留在侧栏里）', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })

  await app.press('text:会话一')
  await app.waitFor('text:这是会话一的消息', { timeout: 10_000 })
  await app.type('id:host-input', 'abcd')

  // 把焦点先送到侧栏搜索框，再点一行换会话：键盘应该跟着回输入区，而不是留在搜索框里
  await app.type('id:host-session-search', '会话')
  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })
  await app.keyboard.press('q')
  expect(app.value('id:host-input')).toBe('q')
  expect(app.value('id:host-session-search')).toBe('会话')

  await app.press('text:会话一')
  await app.waitFor('text:这是会话一的消息', { timeout: 10_000 })
  await app.keyboard.press('y')
  expect(app.value('id:host-input')).toBe('abcdy')
}, 60_000)

test('压缩：面板给占用与两种方式 → 压完摘要卡进列表且折叠（点开才给全文）', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  const texts = (): string => app.texts().join('\n')

  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })

  await app.press('id:host-compress')
  await app.waitFor('id:host-compress-panel', { timeout: 10_000 })
  // 占用与「能不能压」都是引擎算好的（本端不拿 0.4 去比）
  expect(texts()).toContain('当前占用 45%（90k / 200k）')
  expect(texts()).toContain('AI 摘要')
  expect(texts()).toContain('正文压缩')

  await app.press('id:host-compress-ai')
  await app.waitFor('id:host-compress-report', { timeout: 10_000 })
  expect(texts()).toContain('已压缩（AI 摘要）')

  // 回对话区：摘要卡在列表里，且**折叠**（几万字符的正文不能铺在流里）
  await app.press('id:host-compress-back')
  await app.waitFor('text:上下文已压缩', { timeout: 10_000 })
  expect(texts()).toContain('压缩后约 12.5k')
  expect(texts()).not.toContain('第二行')

  // 点开才给全文（复用工具卡那套展开态：展开态按行 key 存在页面里）
  await app.press('text:上下文已压缩')
  await app.waitUntil(() => texts().includes('第二行'), { timeout: 10_000 })
}, 60_000)

test('输入区占用环：占用与「能不能压」都是引擎给的；点它直接压一次，右键给两种方式', async () => {
  const app = await openDesktop({ platform: 'windows' })
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  const texts = (): string => app.texts().join('\n')

  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })

  // 环只在**有占用数据**时出现（切会话时 `openSession` 会顺手拉一份，与压缩面板同一份）
  await app.waitFor('id:host-token-ring', { timeout: 10_000 })
  const label = app.accessibility('id:host-token-ring')?.label ?? ''
  expect(label).toContain('90k / 200k tokens（45%）')
  expect(label).toContain('点击压缩')

  // tooltip：指针停在环上 500ms 就出来 —— 环本身不带数字，这是唯一能读到具体占用的地方
  await app.hover('id:host-token-ring')
  await app.wait(600)
  expect(texts()).toContain('90k / 200k tokens（45%）')
  expect(texts()).toContain('点击压缩')

  // 右键：两种方式，默认那项带「默认」（与压缩面板同一枚词）。
  // 菜单是**自己画的浮层**（`ui/menu.tsx`），不是系统菜单 —— 所以断言看屏幕文本而不是 `app.menu()`
  await app.rightClick('id:host-token-ring')
  await app.waitFor('text:正文压缩', { timeout: 10_000 })
  expect(texts()).toContain('AI 摘要（默认）')
  await app.keyboard.press('escape')
  await app.waitUntil(() => !texts().includes('正文压缩'), { timeout: 10_000 })

  // 左键 = 用设置里的方式压一次（不经过面板）：摘要卡直接进列表
  await app.press('id:host-token-ring')
  await app.waitFor('text:上下文已压缩', { timeout: 10_000 })
  expect(texts()).toContain('压缩后约 12.5k')
}, 60_000)

test('摘要卡：右键「转移到新对话」→ 新会话只有这条摘要，源会话不动', async () => {
  const app = await openDesktop({ platform: 'windows' })
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  const texts = (): string => app.texts().join('\n')

  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })
  await app.press('id:host-compress')
  await app.waitFor('id:host-compress-panel', { timeout: 10_000 })
  await app.press('id:host-compress-ai')
  await app.waitFor('id:host-compress-report', { timeout: 10_000 })
  await app.press('id:host-compress-back')
  await app.waitFor('text:上下文已压缩', { timeout: 10_000 })

  // 右键摘要卡：菜单是「复制 / 转移到新对话」（左键仍是展开，两入口不吞）
  await app.rightClick('text:上下文已压缩')
  await app.waitFor('text:转移到新对话', { timeout: 10_000 })
  await app.press('text:转移到新对话')

  // 切过去了：只有那条摘要（源会话的第一条用户消息不跟过来）
  await app.waitUntil(() => texts().includes('已转移到新对话'), { timeout: 10_000 })
  await app.waitUntil(
    () => texts().includes('这是一段很长的压缩摘要') && !texts().includes('这是会话二的消息'),
    { timeout: 10_000 },
  )
  // 模板字段跟源会话一致：侧栏多了一条同名的会话（两行同名 + 工具栏标题）
  expect(app.count('text:会话二')).toBe(3)
}, 60_000)

test('工作目录：空会话可改且立即生效；已开始的会话只给解释与「新建对话」', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  const texts = (): string => app.texts().join('\n')

  // 空会话（一条消息都没有）：面板给当前目录 + 可直接改
  await app.press('text:空会话')
  await app.waitFor('id:host-workspace', { timeout: 10_000 })
  await app.press('id:host-workspace')
  await app.waitFor('id:host-workspace-panel', { timeout: 10_000 })
  expect(texts()).toContain('当前：E:\\code\\virlen')
  // 「最近用过」含别的会话用过的目录，不含当前会话自己（它就在「当前」那一行）
  expect(texts()).toContain('最近用过')
  expect(texts()).toContain('E:\\notes')

  await app.clear('id:host-workspace-input')
  await app.type('id:host-workspace-input', 'E:/notes')
  await app.press('id:host-workspace-save')
  // 结果两处都要看得见：面板里那一行 + 主区的通知条（不用回对话区找）
  await app.waitFor('text:工作目录已设为 E:/notes', { timeout: 10_000 })
  expect(texts()).toContain('当前：E:/notes')

  // 已开始的会话（有消息）：不给输入框，只说为什么 + 出口
  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })
  await app.press('id:host-workspace')
  await app.waitFor('id:host-workspace-locked', { timeout: 10_000 })
  expect(texts()).toContain('这个会话已经开始了')
  expect(app.shows('id:host-workspace-input')).toBe(false)
  expect(app.shows('id:host-workspace-new-session')).toBe(true)
}, 60_000)

interface NotifyEntry {
  kind: 'show' | 'close'
  id: string
  title?: string
  body?: string
}

/** 替身通知出口写进 app storage 的那份日志（见 `host-shell-harness.tsx` 的 `notifications`）。 */
function notificationsOf(app: { storage(): Record<string, string> }): NotifyEntry[] {
  const raw = app.storage()['notify-log']
  return raw ? (JSON.parse(raw) as NotifyEntry[]) : []
}

test('通知：窗口不在前台时一轮跑完发一条（标题=会话名、正文=最后一条 AI 正文）', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })

  await app.type('id:host-input', '跑一下')
  await app.press('id:host-send')

  // harness 里注入了 `foreground: () => false`（等同「窗口在后台」），所以一定走通知分支。
  // 不能靠 `focusedWindow()` 自己回 null：真机跑用例时窗口有焦点，这条分支永远走不到。
  await app.waitUntil(() => notificationsOf(app).some((item) => item.kind === 'show'), {
    timeout: 10_000,
  })
  const shown = notificationsOf(app).filter((item) => item.kind === 'show')
  expect(shown[0]).toEqual({
    kind: 'show',
    id: 'run:s2',
    title: '会话二',
    // 最后一条有正文的 AI 消息（markdown 不剥），这一条带工具调用也算
    body: '这一行我改一下。',
  })
}, 60_000)

test('通知：审批卡到达发一条，回答后收掉', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })

  // 替身引擎按正文分流：带「审批」就推一张待应答的卡（见 harness 的 `send`）
  await app.type('id:host-input', '帮我审批一下这个改动')
  await app.press('id:host-send')

  await app.waitUntil(
    () => notificationsOf(app).some((item) => item.kind === 'show' && item.id === 'ask:ask-1'),
    { timeout: 10_000 },
  )
  const asked = notificationsOf(app).find((item) => item.id === 'ask:ask-1')!
  expect(asked.title).toBe('会话二')
  // 正文说卡片**是什么**（人话），不是引擎的类型名
  expect(asked.body).toBe('等待你确认：执行命令')

  // 答掉那张卡：系统里那条通知也要跟着消失（否则点开会是空的）
  await app.press('text:允许')
  await app.waitUntil(
    () => notificationsOf(app).some((item) => item.kind === 'close' && item.id === 'ask:ask-1'),
    { timeout: 10_000 },
  )
}, 60_000)

test('设置：共库数据根 / 权限三态 / 保存只发改动（引擎回来后按新值重置）', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  const texts = (): string => app.texts().join('\n')

  // 设置是右侧抽屉（与桌面端同形）：左列分组导航，右列内容
  await app.press('id:host-settings')
  await app.waitFor('id:host-settings-drawer', { timeout: 10_000 })

  // 数据与配置：说清「和桌面端是不是同一份」
  expect(texts()).toContain('JianWeichen.virlen')
  expect(texts()).toContain('与桌面端共用同一个数据目录')

  // 安全与权限：七条权限都画出来了（名字是跨端契约，标签是本端一份）
  await app.press('id:host-settings-nav-security')
  await app.waitUntil(() => texts().includes('终端正常命令'), { timeout: 10_000 })
  expect(texts()).toContain('沙盒脱壳·脚本')
  // 脱壳规则编辑器在同一组里（列表里是替身快照那两条）
  expect(texts()).toContain('包管理器')

  // 搜索源：清单 + 默认标记（编辑器在同一组里）
  await app.press('id:host-settings-nav-search')
  await app.waitUntil(() => texts().includes('Tavily'), { timeout: 10_000 })
  expect(texts()).toContain('设为默认')

  // 改一项 → 底部说「有 1 项改动未保存」；切过分组草稿仍在
  await app.press('id:host-settings-nav-security')
  await app.press('id:host-settings-sandbox-off')
  await app.wait(100)
  expect(texts()).toContain('有 1 项改动未保存')

  // 保存条常驻在抽屉底部（不再需要先滑到底）
  await app.press('id:host-settings-save')
  const deadline = Date.now() + 10_000
  while (!texts().includes('没有改动') && Date.now() < deadline) {
    await app.wait(50)
  }
  expect(texts()).toContain('没有改动')
  // 存完之后表单还在（不是整块消失），且按引擎回来的值重置
  expect(app.shows('id:host-settings-sandbox-off')).toBe(true)

  // 关闭键关抽屉（受控开合与 `Sheet` 的模态语义一起验）
  await app.press('id:host-settings-drawer-close')
  await app.waitUntil(() => app.count('id:host-settings-drawer') === 0, { timeout: 10_000 })
}, 60_000)

test('设置：外观 / 聊天 / 快捷输入 / 存储 / 关于 五组都能用', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  const texts = (): string => app.texts().join('\n')

  // 快捷输入：快照里的模板直接成了输入区上方的芯片，点一下填进输入框
  await app.waitFor('id:host-quick-input-q1', { timeout: 10_000 })
  await app.press('id:host-quick-input-q1')
  await app.waitUntil(() => (app.value('id:host-input') ?? '').includes('看看今天的新闻'), {
    timeout: 10_000,
  })
  await app.clear('id:host-input')

  await app.press('id:host-settings')
  await app.waitFor('id:host-settings-drawer', { timeout: 10_000 })

  // 外观：切主题 → 保存（引擎回来的快照里就没有改动了）
  await app.press('id:host-settings-nav-appearance')
  await app.press('id:host-settings-theme-dark')
  await app.waitUntil(() => texts().includes('有 1 项改动未保存'), { timeout: 10_000 })
  await app.press('id:host-settings-save')
  await app.waitUntil(() => texts().includes('没有改动'), { timeout: 10_000 })

  // 聊天：自动压缩＋阈值（数字字段提交时会变成数字，替身原样合并回去）
  await app.press('id:host-settings-nav-chat')
  await app.press('id:host-settings-auto-compress')
  await app.type('id:host-settings-auto-compress-threshold', '80')
  await app.press('id:host-settings-save')
  await app.waitUntil(() => texts().includes('没有改动'), { timeout: 10_000 })

  // 存储：进组就读一次占用，动作给“已回收”
  await app.press('id:host-settings-nav-storage')
  await app.waitUntil(() => texts().includes('总占用'), { timeout: 10_000 })
  await app.press('id:host-storage-checkpoint')
  await app.waitUntil(() => texts().includes('已回收'), { timeout: 10_000 })

  // 关于：版本与框架名都是真实值（`appInfo()`）
  await app.press('id:host-settings-nav-about')
  await app.waitUntil(() => texts().includes('Native Shell'), { timeout: 10_000 })
  expect(app.shows('id:host-about-version')).toBe(true)
}, 90_000)

/**
 * 通用组四项（主题色 / 语言 / 字号 / 非法色）—— 它们都不是「存了下次生效」，而是**即时预览**，
 * 所以断言也按“不点保存就已经变了”写：人如果点一下看不到变化，只会以为控件坏了。
 */
test('通用：语言即时切（含左列）、主题色即时预览、字号即时重排、非法色不提交', async () => {
  const app = await openDesktop({ platform: 'windows' })
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  const texts = (): string => app.texts().join('\n')

  await app.press('id:host-settings')
  await app.waitFor('id:host-settings-drawer', { timeout: 10_000 })
  await app.press('id:host-settings-nav-appearance')
  await app.waitFor('id:host-settings-accent', { timeout: 10_000 })

  // 1) 语言：不保存就换字；左列分组也要跟着换（那要求 `groups()` 是函数，而不是模块级常量表）
  await app.press('id:host-settings-language-en-US')
  await app.waitUntil(() => texts().includes('Language'), { timeout: 10_000 })
  expect(texts()).toContain('Accent color')
  expect(app.count('text:Chat') > 0).toBe(true)
  await app.press('id:host-settings-language-zh-CN')
  await app.waitUntil(() => texts().includes('语言'), { timeout: 10_000 })

  // 2) 主题色：点「橙」→ 主色按钮（保存）的底跟着换；「恢复默认」→ 回默认
  //    （色点的选中环读不到：测例的 `ViewStyle` 只有 backgroundColor / opacity）
  const saveTint = (): string | null | undefined => app.viewStyle('id:host-settings-save')?.backgroundColor
  const before = saveTint()
  await app.press('id:host-accent-orange')
  await app.wait(150)
  expect(saveTint() === before).toBe(false)
  await app.press('id:host-accent-reset')
  await app.wait(150)
  expect(saveTint()).toBe(before)

  // 3) 字号：切大档 → 同一行文字排得更高（中档 = 12，大档 = 13）
  const footerHeight = (): number => app.layout('id:host-settings-footer')?.height ?? 0
  const medium = footerHeight()
  await app.press('id:host-settings-font-size-large')
  await app.wait(200)
  expect(footerHeight()).toBeGreaterThan(medium)
  await app.press('id:host-settings-font-size-medium')
  await app.wait(200)

  // 4) 非法色：红字说写法，底部改成“填得不对”且保存不亮
  await app.clear('id:host-accent-hex')
  await app.type('id:host-accent-hex', '#12345')
  await app.waitUntil(() => texts().includes('色值要写成'), { timeout: 10_000 })
  expect(texts()).toContain('这些项填得不对')
  await app.clear('id:host-accent-hex')
}, 90_000)

test('设置抽屉：Esc 关闭（桌面平台）', async () => {
  const app = await openDesktop({ platform: 'windows' })
  await app.waitFor('id:host-session-list', { timeout: 30_000 })

  await app.press('id:host-settings')
  await app.waitFor('id:host-settings-drawer', { timeout: 10_000 })

  await app.keyboard.press('escape')
  await app.waitUntil(() => app.count('id:host-settings-drawer') === 0, { timeout: 10_000 })
}, 60_000)

test('设置左列：短窗装不下时可滚（424 高 → 滚到最后一项「关于」）', async () => {
  const app = await openDesktop({ height: 424 })
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  await app.press('id:host-settings')
  await app.waitFor('id:host-settings-drawer', { timeout: 10_000 })

  const about = (): ReturnType<typeof app.layout> => app.layout('id:host-settings-nav-about')
  // 业务底：12 项 × 41pt ≈ 500pt，424 高的窗里最后几项在左列视口之外
  const before = about()
  expect(before?.clipped ?? true).toBe(true)

  // 左列自己滚：判据用**位置真的上移**，不用 `clipped` ——
  // 真机滚到底后 y 已 372（视口 79..424）仍是 `clipped: true`（它按祖先链给，见下方注）
  await app.scroll('id:host-settings-nav-scroll', 200)
  await app.waitUntil(() => {
    const now = about()
    return !!now && !!before && now.y < before.y - 40
  }, { timeout: 10_000 })

  // 滚下来就能点：右列切到「关于」
  await app.press('id:host-settings-nav-about')
  await app.waitUntil(() => app.texts().join('\n').includes('Native Shell'), { timeout: 10_000 })
}, 60_000)

test('审批卡：AI 提问画成选项（不是允许/拒绝）；选中后提交 → 卡片收起', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })

  // 替身引擎：正文带「提问」就推一张 `user_choice`
  await app.type('id:host-input', '帮我提问一下方案')
  await app.press('id:host-send')
  await app.waitFor('text:选哪个方案？', { timeout: 10_000 })

  const texts = (): string => app.texts().join('\n')
  // 三个选项都画出来了（以前这里只会画「允许 / 拒绝」）
  expect(texts()).toContain('方案 A')
  expect(texts()).toContain('方案 B')
  // 选中一项 → 「提交」才可点（空回执时它不是按钮，点了也只会被电脑侧拒）
  await app.press('text:方案 A')
  // 动作按钮走 `xs` 档（桌面端 `.inline-interaction-btn { min-height: 22 }`）
  await app.waitFor('id:ask-2-choose', { timeout: 10_000 })
  expect(app.layout('id:ask-2-choose')?.height).toBe(22)
  expect(app.layout('id:ask-2-deny')?.height).toBe(22)
  await app.press('id:ask-2-choose')

  // 答掉后卡片消失（引擎回了 ok）
  const deadline = Date.now() + 10_000
  while (texts().includes('选哪个方案？') && Date.now() < deadline) {
    await app.wait(50)
  }
  expect(texts()).not.toContain('选哪个方案？')
}, 60_000)

test('待应答卡挂在消息流尾部（跟着正文滚，左缘 30）：不再钉在工具栏之下', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })

  await app.type('id:host-input', '帮我提问一下方案')
  await app.press('id:host-send')
  await app.waitFor('text:选哪个方案？', { timeout: 10_000 })

  const card = app.layout('id:ask-2-card')
  const list = app.layout('id:host-messages')
  const message = app.layout('text:这是会话二的消息')
  expect(card).not.toBeNull()
  expect(list).not.toBeNull()
  expect(message).not.toBeNull()
  if (!card || !list || !message) return

  // 在消息列表**里面**（footer）：卡顶在最后一条消息之下、卡底不出列表
  expect(card.y).toBeGreaterThan(list.y)
  expect(card.y).toBeGreaterThan(message.y + message.height - 1)
  expect(card.y + card.height).toBeLessThanOrEqual(list.y + list.height + 1)
  // 左缘 = 外层 20 + 卡的 marginLeft 10 = 30（桌面端 `.inline-interaction-card`）
  const inset = Math.round(card.x - list.x)
  expect(inset).toBeGreaterThanOrEqual(29)
  expect(inset).toBeLessThanOrEqual(31)

  // 上翻到顶：卡跟着正文滚出去（这正是「钉在工具栏之下」做不到的那件事）
  await app.scroll('id:host-messages', -400)
  await app.waitUntil(() => {
    const now = app.layout('id:ask-2-card')
    return !now || now.y < card.y - 20 || now.clipped
  }, { timeout: 10_000 })
}, 60_000)

test('侧栏：分组头可折叠（收起后组内会话从树上消失，再点回来）', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  const texts = (): string => app.texts().join('\n')

  // 会话一（30 天前）在「更早」组：折叠只收起组内行，组标题与计数仍在
  await app.waitFor('id:host-group-earlier', { timeout: 10_000 })
  expect(texts()).toContain('会话一')
  await app.press('id:host-group-earlier')
  await app.waitUntil(() => !texts().includes('会话一'), { timeout: 10_000 })
  expect(texts()).toContain('更早')

  // 再点一次展开：会话回来（折叠态是这一栏的视图状态，不是会话数据）
  await app.press('id:host-group-earlier')
  await app.waitUntil(() => texts().includes('会话一'), { timeout: 10_000 })
}, 60_000)

test('消息气泡：动作条默认不显（悬停这条消息才亮）；用户消息多一个「编辑」', async () => {
  const app = await openDesktop({ platform: 'windows' })
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })

  // 默认 `opacity: 0`（桌面端 `.message-actions` 只在悬停消息体时显形），但它**占位置**
  expect(app.viewStyle('id:host-msg-actions-hover-u2')?.opacity).toBe(0)
  // 用户消息：时间 + 复制 + 编辑；助手消息没有「编辑后重发」（那是把自己的话放回输入框）
  expect(app.shows('id:host-msg-copy-u2')).toBe(true)
  expect(app.shows('id:host-msg-edit-u2')).toBe(true)
  expect(app.shows('id:host-msg-edit-a3')).toBe(false)

  // 鼠标移到这条消息上 → 动作条显形（显隐走 `group-hover`，行里不建 signal）
  await app.hover('text:这是会话二的消息')
  await app.waitUntil(() => app.viewStyle('id:host-msg-actions-hover-u2')?.opacity === 1, {
    timeout: 10_000,
  })
}, 60_000)

test('中断的消息：「已中断」小标常显在最左，时间与按钮仍要悬停才亮', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  await app.press('text:会话一')
  await app.waitFor('id:host-msg-interrupted-a-s1-interrupted', { timeout: 10_000 })

  // 常显：没悬停也看得见（桌面端 `.action-interrupted` 不在 `.opacity-0` 那一组里 ——
  // 挂在外层就会被一起藏掉，这是桌面端专门记过的坑）
  expect(app.viewStyle('id:host-msg-interrupted-a-s1-interrupted')?.opacity ?? 1).toBe(1)
  // 而时间 / 按钮那层仍是默认透明
  expect(app.viewStyle('id:host-msg-actions-hover-a-s1-interrupted')?.opacity).toBe(0)

  // 小标在最左、按钮组在最右（`margin-right: auto` 把空余空间吃掉）
  const badge = app.layout('id:host-msg-interrupted-a-s1-interrupted')!
  const hover = app.layout('id:host-msg-actions-hover-a-s1-interrupted')!
  expect(badge.x).toBeLessThan(hover.x)

  // 被中断的那条不算「还在写」：库里还留着 `streaming: true`，但光标不能一直闪
  expect(app.count('id:host-streaming-caret')).toBe(0)
}, 60_000)

test('工具卡：状态点是 8pt 点，成败换色（形状 / 颜色值不写死，与 ui-probe 同口径）', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })

  // 成功的调用：8×8 的圆点上色（`borderRadius` 不在 `viewStyle` 的报告范围内，
  // 所以「方 vs 圆」只能靠真窗口看 —— 记在 14 篇小差异里）
  await app.press('text:会话二')
  await app.waitFor('id:host-tool-status-t2', { timeout: 10_000 })
  const box = app.layout('id:host-tool-status-t2')!
  expect(box.width).toBe(8)
  expect(box.height).toBe(8)
  const ok = app.viewStyle('id:host-tool-status-t2')?.backgroundColor
  expect(typeof ok).toBe('string')

  // 失败那条：同一尺寸、不同颜色（红与绿的差别就是「成 / 败」的全部信号）
  await app.press('text:会话一')
  await app.waitFor('id:host-tool-status-t-err-s1', { timeout: 10_000 })
  const failed = app.viewStyle('id:host-tool-status-t-err-s1')?.backgroundColor
  expect(typeof failed).toBe('string')
  expect(failed === ok).toBe(false)
}, 60_000)

test('输入区：发送键 48×36（空输入半透明）；跑起来时容器上方有波浪浮层', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })

  // 发送键是纯图标方块（桌面端 `.send-btn { 48×36 }`），不再是带文字的主按钮
  const send = app.layout('id:host-send')!
  expect(send.width).toBe(48)
  expect(send.height).toBe(36)
  // 空输入：看起来就是不能点的（点下去也不会发出一条空消息）
  expect(app.viewStyle('id:host-send')?.opacity).toBe(0.5)
  await app.type('id:host-input', '排队一')
  await app.waitUntil(() => app.viewStyle('id:host-send')?.opacity === 1, { timeout: 10_000 })

  await app.press('id:host-send')
  // 「AI 正在…」是输入区上方的浮层（不再在消息列表 footer 里跟着滚）
  await app.waitFor('id:host-working', { timeout: 10_000 })
  const working = app.layout('id:host-working')!
  expect(working.y).toBeLessThan(app.layout('id:host-send')!.y)

  // 跑完之后浮层自己消失
  await app.press('id:host-stop')
  await app.waitUntil(() => app.count('id:host-working') === 0, { timeout: 10_000 })
}, 60_000)

test('提示：确认类走屏幕正中的 Toast（1.6s 自己散，不留常驻 Banner）', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  await app.press('text:会话二')
  await app.waitFor('text:这是会话二的消息', { timeout: 10_000 })

  // 「编辑后重发」会往输入框里填一句并回一句确认（纯本地动作，不碰剪贴板）
  await app.press('id:host-msg-edit-u2')
  await app.waitFor('id:toast', { timeout: 10_000 })
  expect(app.texts().join('\n')).toContain('已放回输入框')

  // 位置在窗口**正中**（不是主区顶部那条 Banner）
  const box = app.layout('id:toast')!
  expect(box.y).toBeGreaterThan(200)

  // 自己消失（Banner 做不到这件事：它得手动关）
  await app.waitUntil(() => app.count('id:toast') === 0, { timeout: 5_000 })
}, 60_000)

test('超长用户消息：默认折叠到 0.4 窗高（带渐隐）；点「显示更多」放开，渐隐收掉', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })
  await app.press('text:长消息会话')
  await app.waitFor('id:host-msg-more-u4-long', { timeout: 10_000 })

  const texts = (): string => app.texts().join('\n')
  expect(texts()).toContain('显示更多')

  // 折叠线 = 0.4 × 800 = 320：量高是「先按自然高度量到一次再折」（折叠态报小不会把自己拉小）
  await app.waitUntil(
    () => (app.layout('id:host-msg-bubble-u4-long')?.height ?? Number.MAX_SAFE_INTEGER) <= 321,
    { timeout: 10_000 },
  )
  const collapsed = app.layout('id:host-msg-bubble-u4-long')!
  expect(collapsed.height).toBeGreaterThan(200)

  // 底部渐隐：100 高、绝对定位在气泡底边（不占布局，不把气泡撑高）
  const fade = app.layout('id:host-msg-fade-u4-long')!
  expect(fade).not.toBeNull()
  expect(fade.height).toBe(100)

  await app.press('id:host-msg-more-u4-long')
  // 展开后恢复自然高度（200 行 ≈ 4400pt），渐隐与「显示更多」都收起来
  await app.waitUntil(
    () => (app.layout('id:host-msg-bubble-u4-long')?.height ?? 0) > 1000,
    { timeout: 10_000 },
  )
  expect(app.count('id:host-msg-fade-u4-long')).toBe(0)
  expect(texts()).toContain('收起')
}, 60_000)

test('设置：骨架对齐（抽屉标题 15 / 分组标题 45 / 真开关 44×24 / 分段控件是一条轨道）', async () => {
  const app = await openDesktop()
  await app.waitFor('id:host-session-list', { timeout: 30_000 })

  await app.press('id:host-settings')
  await app.waitFor('id:host-settings-drawer', { timeout: 10_000 })

  // 抽屉标题：桌面端 `--font-size-lg` = 15（`Drawer` 里读 `font('lg')`；`spanStyle` 取不到
  // 标题这一层的字号，所以这里只确认它在屏上，字号由 17 篇的大小表徒守）
  expect(app.texts().join('\n')).toContain('设置')

  // 分组标题：行高 40 + paddingTop 5（吸顶块高 45，底边线在内容区左缘之内）
  // 抽屉默认开在「数据与配置」，先切到「外观」才量得到它
  await app.press('id:host-settings-nav-appearance')
  await app.waitFor('id:host-settings-appearance-head', { timeout: 10_000 })
  expectPt(app.layout('id:host-settings-appearance-head')?.height, 45)

  // 外观三态是一条轨道：段之间无缝（三段宽之和 = 轨道宽 - 两侧内距 6）
  const track = app.layout('id:host-settings-theme')!
  const segments = ['system', 'light', 'dark'].map(
    (value) => app.layout('id:host-settings-theme-' + value)!.width,
  )
  // 三段各一次除 DPR，反推的和给 2pt（三段累积误差，不是样式问题）
  expectPt(segments.reduce((sum, width) => sum + width, 0), track.width - 6, 2)
  // 段高 + 上下内距 3 × 2 = 轨道高（选中块就落在轨道里）
  expectPt(track.height, app.layout('id:host-settings-theme-dark')!.height + 6, 2)

  // 聊天：布尔项是真开关（44×24 的轨道 + 20 的滑块），不是「开 / 关」两颗按钮
  await app.press('id:host-settings-nav-chat')
  await app.waitFor('id:host-settings-hide-thinking', { timeout: 10_000 })
  const knob = app.layout('id:host-settings-hide-thinking')!
  expectPt(knob.width, 44)
  expectPt(knob.height, 24)

  // 点一下就是换值（保存条数出 1 项改动）
  await app.press('id:host-settings-hide-thinking')
  await app.waitUntil(() => app.texts().join('\n').includes('有 1 项改动未保存'), {
    timeout: 10_000,
  })
}, 60_000)
