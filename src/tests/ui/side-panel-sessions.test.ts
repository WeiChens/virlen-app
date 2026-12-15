// @vitest-environment node
/**
 * 右侧面板的**会话分桶**（`side-panel/sessions.ts`）—— 「收起 / 切会话不清状态」靠的就是它。
 *
 * 七条被钉住的：
 * 1. **桶 key = 会话 id**，新对话页（`null`）单独一桶；
 * 2. **标签 id 带会话前缀**：同一个文件在两个会话里各有一份（id 不同、草稿不互相踩），
 *    加前缀是幂等的（宿主会拿着已经带前缀的 id 再走一遍）；
 * 3. **加标签自动展开**，关标签 / 改地址 / 改标题 / 切标签**不碰** `open`（否则网页在后台
 *    报个标题就能把用户亲手收起的面板弹回来）；
 * 4. **别的会话的标签是「parked」**：内容照旧交给容器挂着，只是不在当前这一桶里；
 * 5. **关掉当前会话的标签不影响别人**；
 * 6. **会话被删就丢掉它的桶**（并把标签交回宿主杀终端），但新对话页那一桶与当前桶永远保留 ——
 *    会话列表懒加载时可能是空的，那一瞬清桶等于杀用户草稿；
 * 8. **「哪里还开着标签栏」可以外显**：`panelTabSummaries` 只做镜像（计数口径与工具栏徽标一致），
 *    开始页的「其他对话的标签页」由 `parkedBucketsOf` 分组，点一行靠 `withBucketActive`
 *    一次把「展开 + 激活」落地。
 * 9. **标签能从一桶搬到另一桶**（标签栏拖到侧栏会话项上，`transferTab`）：`id` / 会话字段
 *    一个字不改（草稿 / 终端屏幕 / 工作区都靠它们已经活着），锚点桶的激活态按 `closeTab`
 *    收敛；目标桶已有同内容标签时不搬（`duplicate`，由调用方提示）。
 */
import { describe, expect, it } from 'vitest'

import {
  NEW_PANEL_KEY,
  adoptNewBucket,
  bucketOf,
  clearBucketTabs,
  guideTabIdIn,
  isBucketVisible,
  panelKeyOf,
  panelTabSummaries,
  parkedBucketsOf,
  parkedTabsOf,
  scopeTabId,
  scopeTabs,
  sessionIdOfTab,
  tabScopeOf,
  transferSessionTabs,
  transferTab,
  withBucketActive,
  withBucketOpen,
  withBucketTabs,
  withoutSessions,
  type PanelBuckets,
} from '@/ui/pages/chat/components/side-panel/sessions'
import {
  fileTab,
  openFileTab,
  openPageTab,
  openTerminalTab,
  terminalTab,
  type SidePanelTab,
} from '@/ui/pages/chat/components/side-panel/tabs'

const S1 = 'sess-1'
const S2 = 'sess-2'

/** 按宿主的口径往某个会话的桶里开文件（含加前缀） */
function openFile(
  buckets: PanelBuckets,
  key: string,
  path: string,
): PanelBuckets {
  const next = openFileTab(bucketOf(buckets, key).tabs, path)
  return withBucketTabs(buckets, key, next)
}

/** 按宿主的口径往某个会话的桶里开「开始页」（含加前缀） */
function openGuide(buckets: PanelBuckets, key: string): PanelBuckets {
  return withBucketTabs(buckets, key, openPageTab(bucketOf(buckets, key).tabs, 'guide'))
}

describe('会话分桶 · key 与前缀', () => {
  it('新对话页单独一桶；真会话用 id', () => {
    expect(panelKeyOf(null)).toBe(NEW_PANEL_KEY)
    expect(panelKeyOf('')).toBe(NEW_PANEL_KEY)
    expect(panelKeyOf(S1)).toBe(S1)
  })

  it('标签 id 加会话前缀，且幂等（宿主会重复走一遍）', () => {
    expect(scopeTabId(S1, 'file:a.ts')).toBe(`${S1}\u0000file:a.ts`)
    expect(scopeTabId(S1, scopeTabId(S1, 'file:a.ts'))).toBe(`${S1}\u0000file:a.ts`)

    // 整批加前缀：已经带前缀的原样返回，没变化时连数组引用都不换
    const tabs = [fileTab('a.ts')]
    const scoped = scopeTabs(S1, tabs)
    expect(scoped[0].id).toBe(`${S1}\u0000file:a.ts`)
    expect(scopeTabs(S1, scoped)).toBe(scoped)
  })

  it('从 id 反解归属会话（新对话页不算会话 id）', () => {
    const own = scopeTabs(S1, [fileTab('a.ts')])[0]
    expect(tabScopeOf(own)).toBe(S1)
    expect(sessionIdOfTab(own)).toBe(S1)

    const scratch = scopeTabs(NEW_PANEL_KEY, [fileTab('a.ts')])[0]
    expect(sessionIdOfTab(scratch)).toBeUndefined()

    // 手搓的标签（没前缀）：容器退回宿主传的兜底 sessionId
    expect(tabScopeOf(fileTab('a.ts'))).toBeNull()
    expect(sessionIdOfTab(fileTab('a.ts'))).toBeUndefined()
  })
})

describe('会话分桶 · 落状态', () => {
  it('开标签就展开；关掉以后桶还是那一桶（标签不一定为空）', () => {
    let buckets: PanelBuckets = {}
    expect(isBucketVisible(bucketOf(buckets, S1))).toBe(false)

    buckets = openFile(buckets, S1, 'E:/repo/a.ts')
    expect(bucketOf(buckets, S1).open).toBe(true)
    expect(isBucketVisible(bucketOf(buckets, S1))).toBe(true)
    expect(bucketOf(buckets, S1).tabs.length).toBe(1)
  })

  it('同一个文件在两个会话里各一份（id 不同、互不去重）', () => {
    let buckets: PanelBuckets = {}
    buckets = openFile(buckets, S1, 'E:/repo/a.ts')
    buckets = openFile(buckets, S2, 'E:/repo/a.ts')

    const one = bucketOf(buckets, S1).tabs
    const two = bucketOf(buckets, S2).tabs
    expect(one.length).toBe(1)
    expect(two.length).toBe(1)
    expect(one[0].id).not.toBe(two[0].id)
  })

  it('同一个会话里再开同一个文件：只切过去，不多一份', () => {
    let buckets: PanelBuckets = openFile({}, S1, 'E:/repo/a.ts')
    buckets = openFile(buckets, S1, 'E:/repo/a.ts')
    expect(bucketOf(buckets, S1).tabs.length).toBe(1)
  })

  it('改地址 / 改标题 / 切标签不碰 open（收起的面板不能被后台事件弹回来）', () => {
    let buckets: PanelBuckets = openFile({}, S1, 'E:/repo/a.ts')
    buckets = withBucketOpen(buckets, S1, false)
    const tabs = bucketOf(buckets, S1).tabs

    // 标签数量没变（切激活态 / 网页改地址都是这一类）
    buckets = withBucketTabs(buckets, S1, { tabs, activeId: tabs[0].id })
    expect(bucketOf(buckets, S1).open).toBe(false)

    // 关掉标签也不展开
    buckets = withBucketTabs(buckets, S1, { tabs: [], activeId: null })
    expect(bucketOf(buckets, S1).open).toBe(false)
  })

  it('展开 / 收起是每个会话自己的', () => {
    let buckets: PanelBuckets = openFile({}, S1, 'E:/repo/a.ts')
    buckets = openFile(buckets, S2, 'E:/repo/b.ts')
    buckets = withBucketOpen(buckets, S1, false)
    expect(bucketOf(buckets, S1).open).toBe(false)
    expect(bucketOf(buckets, S2).open).toBe(true)

    // 值没变就返回原引用（宿主据此不重渲染）
    expect(withBucketOpen(buckets, S1, false)).toBe(buckets)
  })

  it('开始页 id 也带会话前缀（两个会话各有一个「开始页」）', () => {
    const one = withBucketTabs({}, S1, openPageTab([], 'guide'))
    const two = withBucketTabs({}, S2, openPageTab([], 'guide'))
    expect(bucketOf(one, S1).tabs[0].id).toBe(`${S1}\u0000guide`)
    expect(bucketOf(one, S1).tabs[0].id).not.toBe(bucketOf(two, S2).tabs[0].id)
    expect(bucketOf(one, S1).activeId).toBe(bucketOf(one, S1).tabs[0].id)
  })
})

describe('会话分桶 · 其它会话挂着的那份', () => {
  it('parked = 别的会话的全部标签（内容不卸载，切回来原样）', () => {
    let buckets: PanelBuckets = openFile({}, S1, 'E:/repo/a.ts')
    buckets = openFile(buckets, S2, 'E:/repo/b.ts')

    expect(parkedTabsOf(buckets, S1).map((tab) => tab.id)).toEqual([
      `${S2}\u0000file:E:/repo/b.ts`,
    ])
    expect(parkedTabsOf(buckets, S2).map((tab) => tab.id)).toEqual([
      `${S1}\u0000file:E:/repo/a.ts`,
    ])
    expect(parkedTabsOf(buckets, NEW_PANEL_KEY)).toHaveLength(2)
  })

  it('关掉当前会话的标签，别的会话一条不少', () => {
    let buckets: PanelBuckets = openFile({}, S1, 'E:/repo/a.ts')
    buckets = openFile(buckets, S2, 'E:/repo/b.ts')
    buckets = clearBucketTabs(buckets, S1)

    expect(bucketOf(buckets, S1).tabs).toHaveLength(0)
    expect(bucketOf(buckets, S2).tabs.map((tab) => tab.id)).toEqual([
      `${S2}\u0000file:E:/repo/b.ts`,
    ])
  })
})

describe('会话分桶 · 会话被删', () => {
  it('丢掉已删会话的桶，并把它的标签交回来（宿主据此杀终端）', () => {
    let buckets: PanelBuckets = openFile({}, S1, 'E:/repo/a.ts')
    buckets = openFile(buckets, S2, 'E:/repo/b.ts')
    const terminal = scopeTabs(S2, [
      terminalTab({
        termId: 'term_9',
        sessionId: S2,
        shell: 'cmd',
        cwd: 'E:/repo',
        pid: 1,
      }),
    ])[0]
    const withTerminal: SidePanelTab[] = [...bucketOf(buckets, S1).tabs, terminal]
    buckets = withBucketTabs(buckets, S1, { tabs: withTerminal, activeId: null })

    // S1 被删了（当前在 S2）
    const result = withoutSessions(buckets, new Set([S2]), S2)
    expect(Object.keys(result.buckets)).toEqual([S2])
    expect(result.dropped.map((tab) => tab.kind).sort()).toEqual(['file', 'terminal'])
  })

  it('新对话页那一桶与当前这一桶永远保留；没有可丢的就返回原引用', () => {
    let buckets: PanelBuckets = openFile({}, NEW_PANEL_KEY, 'E:/repo/scratch.ts')
    buckets = openFile(buckets, S1, 'E:/repo/a.ts')

    const kept = withoutSessions(buckets, new Set<string>(), S1)
    expect(kept.buckets).toBe(buckets)
    expect(kept.dropped).toHaveLength(0)
  })
})

describe('会话分桶 · 新对话页过继给刚建出来的会话', () => {
  it('标签连着 id 一起搬过去（id 是渲染 key，一个字都不能改）', () => {
    const buckets = openFile(openGuide({}, NEW_PANEL_KEY), NEW_PANEL_KEY, 'E:/repo/a.ts')
    const before = bucketOf(buckets, NEW_PANEL_KEY)

    const adopted = adoptNewBucket(buckets, S1)
    const after = bucketOf(adopted, S1)

    expect(after.tabs).toBe(before.tabs)
    expect(after.tabs[0].id).toBe(`${NEW_PANEL_KEY}\u0000guide`)
    expect(after.activeId).toBe(before.activeId)
    expect(after.open).toBe(true)
    // 过继 = 搬走：新对话页不留副本（下次开始新对话是干干净净的一桶）
    expect(adopted[NEW_PANEL_KEY]).toBeUndefined()
    expect(adopted).not.toBe(buckets)
  })

  it('过继之后继续落状态：前缀不再叠一层，新加的还是按当前会话加', () => {
    let buckets = adoptNewBucket(openFile({}, NEW_PANEL_KEY, 'E:/repo/a.ts'), S1)
    const adoptedId = bucketOf(buckets, S1).tabs[0].id

    buckets = withBucketTabs(buckets, S1, openPageTab(bucketOf(buckets, S1).tabs, 'files'))
    const [file, page] = bucketOf(buckets, S1).tabs
    expect(file.id).toBe(adoptedId)
    expect(file.id.split('\u0000')).toHaveLength(2)
    expect(page.id).toBe(`${S1}\u0000files`)
  })

  it('目标已经有自己的一桶时不过继（不合并、不覆盖）', () => {
    let buckets: PanelBuckets = openFile({}, NEW_PANEL_KEY, 'E:/repo/scratch.ts')
    buckets = openFile(buckets, S1, 'E:/repo/a.ts')
    expect(adoptNewBucket(buckets, S1)).toBe(buckets)
    // 新对话页那一桶也不能被动
    expect(bucketOf(buckets, NEW_PANEL_KEY).tabs).toHaveLength(1)
  })

  it('没东西可过继 / 目标就是新对话页时返回原引用', () => {
    const empty: PanelBuckets = {}
    expect(adoptNewBucket(empty, S1)).toBe(empty)
    expect(adoptNewBucket(empty, NEW_PANEL_KEY)).toBe(empty)

    const closed: PanelBuckets = openFile({}, NEW_PANEL_KEY, 'E:/repo/a.ts')
    const cleared = clearBucketTabs(closed, NEW_PANEL_KEY)
    expect(adoptNewBucket(cleared, S1)).toBe(cleared)
  })

  it('过继来的开始页按 kind 找得到（拼 key 拼不出来）', () => {
    const adopted = adoptNewBucket(openGuide({}, NEW_PANEL_KEY), S1)
    const tabs = bucketOf(adopted, S1).tabs
    expect(guideTabIdIn(tabs)).toBe(`${NEW_PANEL_KEY}\u0000guide`)
    expect(guideTabIdIn([])).toBeNull()
  })
})

describe('会话分桶 · 与标签模型的配合', () => {
  it('带前缀的标签仍按内容去重（同一终端只开一份）', () => {
    const key = S1
    const term = {
      termId: 'term_1',
      sessionId: S1,
      shell: 'powershell',
      cwd: 'E:/repo',
      pid: 1,
    }
    const scoped = scopeTabs(key, [openTerminalTab([], term).tabs[0]])
    const again = withBucketTabs(
      { [key]: { tabs: scoped, activeId: null, open: true } },
      key,
      // 宿主重复打开同一个终端：`openTerminalTab` 按终端 id 找，不会因为前缀不同而再开一份
      openTerminalTab(scoped, term),
    )
    expect(bucketOf(again, key).tabs.length).toBe(1)
    expect(bucketOf(again, key).activeId).toBe(scoped[0].id)
  })
})

describe('会话分桶 · 标签换会话（拖到侧栏会话项上）', () => {
  it('搬过去：源桶少一格（激活态按邻居收敛）、目标桶追加 + 激活 + 展开，id 一字不改', () => {
    let buckets: PanelBuckets = openFile({}, S1, 'E:/repo/a.ts')
    buckets = openFile(buckets, S1, 'E:/repo/b.ts')
    const [first, second] = bucketOf(buckets, S1).tabs
    expect(bucketOf(buckets, S1).activeId).toBe(second.id)

    const result = transferTab(buckets, second.id, S2)
    expect(result.moved).toBe(true)
    // 源桶：被拖走的那条不在了，激活态由右边邻居（没有就左边）顶上来
    expect(bucketOf(result.buckets, S1).tabs.map((tab) => tab.id)).toEqual([first.id])
    expect(bucketOf(result.buckets, S1).activeId).toBe(first.id)
    // 目标桶：追加到末尾并激活，自动展开（切回去就该看到它）
    const target = bucketOf(result.buckets, S2)
    expect(target.tabs.map((tab) => tab.id)).toEqual([second.id])
    expect(target.activeId).toBe(second.id)
    expect(target.open).toBe(true)
    // 标签对象整体照搬：id（容器渲染 key）与原会话前缀都不改
    expect(target.tabs[0]).toBe(second)
    expect(tabScopeOf(target.tabs[0])).toBe(S1)
  })

  it('目标桶里已有同内容标签 → 不搬（duplicate，原引用返回）', () => {
    let buckets: PanelBuckets = openFile({}, S1, 'E:/repo/a.ts')
    buckets = openFile(buckets, S2, 'E:/repo/a.ts')
    const id = bucketOf(buckets, S1).tabs[0].id

    const result = transferTab(buckets, id, S2)
    expect(result.moved).toBe(false)
    expect(result.reason).toBe('duplicate')
    expect(result.buckets).toBe(buckets)
  })

  it('拖回自己那一桶 / 标签已经不在了 → 静默不动（不算错误）', () => {
    const buckets: PanelBuckets = openFile({}, S1, 'E:/repo/a.ts')
    const id = bucketOf(buckets, S1).tabs[0].id

    expect(transferTab(buckets, id, S1)).toEqual({ buckets, moved: false })
    expect(transferTab(buckets, 'gone', S2)).toEqual({ buckets, moved: false })
  })

  it('终端标签搬家不改归属会话（终端还是那个进程，不杀也不重开）', () => {
    const tab = scopeTabs(S1, [
      terminalTab({ termId: 'term_1', sessionId: S1, shell: 'powershell', cwd: 'E:/repo', pid: 42 }),
    ])[0]
    const buckets: PanelBuckets = { [S1]: { tabs: [tab], activeId: tab.id, open: true } }

    const result = transferTab(buckets, tab.id, S2)
    const moved = bucketOf(result.buckets, S2).tabs[0]
    expect(moved.kind).toBe('terminal')
    expect(moved).toMatchObject({ sessionId: S1, termId: 'term_1' })
  })
})

describe('会话分桶 · 整批搬（拖侧栏徒标到标签栏 / 另一个会话行）', () => {
  it('整批搬过去：目标桶追加 + 激活最后一个 + 展开，源桶清空（徒标随之消失）', () => {
    let buckets: PanelBuckets = openFile({}, S1, 'E:/repo/a.ts')
    buckets = openFile(buckets, S1, 'E:/repo/b.ts')
    buckets = withBucketTabs(
      buckets,
      S1,
      openTerminalTab(bucketOf(buckets, S1).tabs, {
        termId: 'term_1',
        sessionId: S1,
        shell: 'powershell',
        cwd: 'E:/repo',
        pid: 1,
      }),
    )
    const sourceIds = bucketOf(buckets, S1).tabs.map((tab) => tab.id)

    const result = transferSessionTabs(buckets, S1, S2)
    expect(result.moved).toBe(3)
    expect(result.skipped).toBe(0)
    // 源桶全空：`tabs` 清掉、激活态归 null（徽标 count=0 → 不显示）
    expect(bucketOf(result.buckets, S1).tabs).toEqual([])
    expect(bucketOf(result.buckets, S1).activeId).toBeNull()
    // 目标桶：顺序照旧、激活最后一张、自动展开，id 一字不改
    const target = bucketOf(result.buckets, S2)
    expect(target.tabs.map((tab) => tab.id)).toEqual(sourceIds)
    expect(target.activeId).toBe(sourceIds[sourceIds.length - 1])
    expect(target.open).toBe(true)
  })

  it('与目标桶重复的跳过，其余照搬（部分成功也算搬成）', () => {
    let buckets: PanelBuckets = openFile({}, S1, 'E:/repo/a.ts')
    buckets = openFile(buckets, S1, 'E:/repo/b.ts')
    buckets = openFile(buckets, S2, 'E:/repo/a.ts')
    const duplicateId = bucketOf(buckets, S2).tabs[0].id
    const movedId = bucketOf(buckets, S1).tabs[1].id

    const result = transferSessionTabs(buckets, S1, S2)
    expect(result.moved).toBe(1)
    expect(result.skipped).toBe(1)
    // 重复的那个仍在原位（不搬也不删），另一个追加到末尾
    const target = bucketOf(result.buckets, S2)
    expect(target.tabs.map((tab) => tab.id)).toEqual([duplicateId, movedId])
  })

  it('全重复 / 同一个桶 / 空桶：原引用返回（不算搬成，也不提示）', () => {
    let buckets: PanelBuckets = openFile({}, S1, 'E:/repo/a.ts')
    buckets = openFile(buckets, S2, 'E:/repo/a.ts')
    expect(transferSessionTabs(buckets, S1, S2)).toEqual({ buckets, moved: 0, skipped: 1 })
    expect(transferSessionTabs(buckets, S1, S1)).toEqual({ buckets, moved: 0, skipped: 0 })
    expect(transferSessionTabs(buckets, 'gone', S2)).toEqual({ buckets, moved: 0, skipped: 0 })
  })
})

describe('会话分桶 · 「哪里还开着标签栏」的外显', () => {
  it('每个会话一份摘要：计数 = `tabs.length`（与工具栏徽标同一口径），open 原样带出', () => {
    let buckets: PanelBuckets = openGuide({}, S1)
    buckets = openFile(buckets, S1, 'E:/repo/a.ts')
    buckets = openFile(buckets, S2, 'E:/repo/b.ts')
    buckets = withBucketOpen(buckets, S2, false)

    const summaries = panelTabSummaries(buckets)
    // 开始页也算一格：不这样的话「侧栏说 1、工具栏说 2」会被当成 bug
    expect(summaries[S1]).toEqual({ count: 2, open: true })
    expect(summaries[S2]).toEqual({ count: 1, open: false })
  })

  it('新对话页与空桶不进摘要（侧栏没这两行，挂个 0 只是噪音）', () => {
    let buckets: PanelBuckets = openFile({}, NEW_PANEL_KEY, 'E:/repo/scratch.ts')
    buckets = openFile(buckets, S1, 'E:/repo/a.ts')
    buckets = clearBucketTabs(buckets, S1)

    const summaries = panelTabSummaries(buckets)
    expect(Object.keys(summaries)).toEqual([])
  })

  it('开始页清单按会话分组（跳过当前桶、跳过空桶，新对话页那一桶也算）', () => {
    let buckets: PanelBuckets = openFile({}, NEW_PANEL_KEY, 'E:/repo/scratch.ts')
    buckets = openFile(buckets, S1, 'E:/repo/a.ts')
    buckets = openFile(buckets, S2, 'E:/repo/b.ts')
    buckets = clearBucketTabs(buckets, S2)

    const parked = parkedBucketsOf(buckets, S1)
    expect(parked.map((entry) => entry.key)).toEqual([NEW_PANEL_KEY])
    expect(parked[0].tabs.map((tab) => tab.id)).toEqual([
      `${NEW_PANEL_KEY}\u0000file:E:/repo/scratch.ts`,
    ])
    // 与 `parkedTabsOf` 同一份口径：后者就是它摊平的结果
    expect(parkedTabsOf(buckets, S1)).toEqual(parked[0].tabs)
  })

  it('点一行：展开那一桶并激活那个标签（一次落地，不闪中间帧）', () => {
    let buckets: PanelBuckets = openFile({}, S1, 'E:/repo/a.ts')
    buckets = openFile(buckets, S1, 'E:/repo/b.ts')
    buckets = withBucketOpen(buckets, S1, false)
    const [first, second] = bucketOf(buckets, S1).tabs
    expect(bucketOf(buckets, S1).activeId).toBe(second.id)

    const next = withBucketActive(buckets, S1, first.id)
    expect(bucketOf(next, S1).activeId).toBe(first.id)
    expect(bucketOf(next, S1).open).toBe(true)
    // 标签一条不动（展开 ≠ 开标签）
    expect(bucketOf(next, S1).tabs).toBe(bucketOf(buckets, S1).tabs)
  })

  it('目标标签不在那一桶 / 已经是它且已展开 → 原引用（不凭空造激活态）', () => {
    const buckets: PanelBuckets = openFile({}, S1, 'E:/repo/a.ts')
    const activeId = bucketOf(buckets, S1).activeId!

    expect(withBucketActive(buckets, S1, 'nope')).toBe(buckets)
    expect(withBucketActive(buckets, S1, activeId)).toBe(buckets)
    expect(withBucketActive(buckets, S2, activeId)).toBe(buckets)
  })
})
