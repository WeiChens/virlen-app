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
 */
async function openDesktop(options: { storage?: Record<string, string> } = {}) {
  const app = await open('./host-shell-harness.tsx', {
    width: 1200,
    height: 800,
    storage: options.storage ?? null,
  })
  return app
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

test('侧栏：重命名 → 标题真的换；删除 → 两段确认后行消失并回欢迎态', async () => {
  const app = await openDesktop()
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
  await app.waitFor('id:host-session-rename', { timeout: 10_000 })
  await app.press('id:host-session-rename')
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

  // 无头里 `focusedWindow()` 恒为 null（等同「窗口在后台」），所以一定走通知分支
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
  expect(asked.body).toBe('等待你确认：tool')

  // 答掉那张卡：系统里那条通知也要跟着消失（否则点开会是空的）
  await app.press('text:允许')
  await app.waitUntil(
    () => notificationsOf(app).some((item) => item.kind === 'close' && item.id === 'ask:ask-1'),
    { timeout: 10_000 },
  )
}, 60_000)
