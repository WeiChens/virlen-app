/**
 * 「源代码管理」面板的编排层：探测 / 刷新时机 / 操作串行 / 确认与提示 / 埋点。
 * 数据经 @/infrastructure/git，口径判定用 @/domain/git 的纯函数。
 *
 * **状态按工作目录隔离**：每个函数开头捕获目标目录的状态桶（`gitStore.active`），
 * 之后所有读写与任务对账都落在那个桶上。切到别的目录时，进行中的操作不受影响，
 * 也不会把 busy / 错误 / 快照写到当前目录头上。
 *
 * 写操作每个目录同时只允许一个（`state.busy` 非空即拒）；读操作不进 busy。
 * 刷新时机：探测 / 打开面板 / 操作后 / 窗口激活 / 会话活动后（防抖 2s）/ 用户手点。
 * 埋点只报动作 / 条数 / 结果，不报路径、分支名、提交信息。
 */
import { runInAction } from 'mobx'
import {
  branches as fetchBranches,
  checkRefFormat as invokeCheckRefFormat,
  commit as invokeCommit,
  commitAmend as invokeCommitAmend,
  commitDetail as invokeCommitDetail,
  commitFileSides as invokeCommitFileSides,
  deleteBranch as invokeDeleteBranch,
  diffSides as invokeDiffSides,
  discard as invokeDiscard,
  fetchRemote as invokeFetch,
  initRepo as invokeInitRepo,
  isGitEnvAvailable,
  log as invokeLog,
  merge as invokeMerge,
  mergeAbort as invokeMergeAbort,
  mergeState as invokeMergeState,
  numstat as invokeNumstat,
  pick as invokePick,
  pickAbort as invokePickAbort,
  pickResume as invokePickResume,
  pickState as invokePickState,
  pullRemote as invokePull,
  pushRemote as invokePush,
  remotes as fetchRemotes,
  renameBranch as invokeRenameBranch,
  repoInfo,
  resetPreview as invokeResetPreview,
  resetSoft as invokeResetSoft,
  stage as invokeStage,
  status as fetchStatus,
  stashApply as invokeStashApply,
  stashDrop as invokeStashDrop,
  stashPush as invokeStashPush,
  stashRestore as invokeStashRestore,
  stashes as fetchStashes,
  stopTask,
  switchBranch as invokeSwitchBranch,
  testRemote as invokeTestRemote,
  undoLastCommit as invokeUndoLastCommit,
  unstage as invokeUnstage,
  unpublishedCount as invokeUnpublished,
} from '@/infrastructure/git'
import {
  stashSummary,
  type GitCommitDetail,
  type GitCommitLogEntry,
  type GitDiffScope,
  type GitDiffSides,
  type GitLogScope,
  type GitPickKind,
  type GitPickState,
  type GitSyncResult,
} from '@/domain/git'
import { gitStore, type GitDirState } from '@/ui/store/gitStore'
import { MessageBox as MessagePrompt } from '@/ui/components/shared/MessageBox'
import { showToast } from '@/ui/components/shared/Toast'
import { t, tpl } from '@/ui/i18n'
import { track } from '@/utils/telemetry'

/** 新建任务 id */
function newTaskId(prefix: string): string {
  return `${prefix}_${crypto.randomUUID()}`
}

/** 错误 → 一行文案（Rust 侧已拼好 stderr） */
function errorText(e: unknown): string {
  const raw = e instanceof Error ? e.message : String(e)
  return raw.trim() || t('操作失败')
}

/** 目录名（toast 等短提示用：只取最后一段，不把整条路径摊在提示里） */
function dirLabel(dir: string): string {
  const trimmed = dir.replace(/[\\/]+$/, '')
  const parts = trimmed.split(/[\\/]/)
  return parts[parts.length - 1] || trimmed || dir
}

/**
 * 探测结论 = 这个目录当前没有可用仓库（不是仓库 / 探测失败 / 环境不支持）：
 * 统一清掉一切从仓库派生出来的缓存（快照 / 统计 / 分支 / 远程 / 贮藏 / 输出…）。
 * 草稿、错误、错误弹窗是用户自己的东西，不在这里清。
 */
function markUnavailable(state: GitDirState, reason: string): void {
  runInAction(() => {
    state.probed = true
    state.repo = null
    state.unavailable = reason
    state.snapshot = null
    state.stats = null
    state.branches = []
    state.remotes = []
    state.stashes = []
    state.lastDropped = null
    state.unpublished = null
    state.pick = null
    state.hookOutput = null
    state.syncOutput = null
  })
}

/**
 * 统一收口：置 busy → 跑 → 清 busy → 失败落 error（+ 持久弹窗）。
 *
 * `state` = 这次操作所属目录的状态桶：调用方在开头捕获它，异步回来时即使用户已经切到
 * 别的目录，busy / error / errorBox 也只会写回原目录的桶（见 `GitDirState`）。
 */
async function run<T>(
  state: GitDirState,
  label: string,
  fn: () => Promise<T>,
  opts: {
    /**
     * 这次调用是否已被取消 / 取代（取消是**我们主动 kill 的 git**，不是失败）。
     * 在 catch 里判：为 `true` 时**不写 error、不弹窗、不回读** —— 否则面板会长期挂着
     * 「git 操作已取消」（`refreshStatus` 成功时刻意不清 error，见那里的注释）。
     */
    stale?: () => boolean
  } = {},
): Promise<T | null> {
  if (state.busy) return null
  const started = Date.now()
  runInAction(() => {
    state.busy = label
    state.error = null
  })
  try {
    const result = await fn()
    track('git.op', { op: label, ok: true, ms: Date.now() - started })
    return result
  } catch (e) {
    if (opts.stale?.()) {
      track('git.op', { op: label, ok: false, ms: Date.now() - started })
      return null
    }
    const text = errorText(e)
    const isActive = gitStore.active === state
    runInAction(() => {
      state.error = text
      // 报错正文不进 toast：git 的报错是多行 stderr，几秒就消失的提示读不完也复制不了
      //（持久弹窗负责展示正文；它按当前目录桶渲染，归属这个目录）
      state.errorBox = { op: label, text }
    })
    track('git.op', { op: label, ok: false, ms: Date.now() - started })
    if (!isActive) {
      // 失败发生在用户当前没在看的目录：持久弹窗此刻不会显示（它只读当前桶），
      // 不能连一句提示都没有 —— toast 报出目录与操作，切回去可看完整 stderr
      showToast(
        tpl('$__dir__ 的 $__op__ 操作失败，切回该工作目录查看详情', {
          dir: dirLabel(state.dir),
          op: label,
        }),
        4000,
      )
    }
    // 失败后立刻回读：列表过期是写操作失败的头号原因（面板拿着旧快照，git 说 did not match）
    void refreshStatusFor(state)
    return null
  } finally {
    runInAction(() => {
      state.busy = null
    })
  }
}

/** 快照落地（写操作与刷新共用；只动该目录自己的桶） */
function acceptSnapshot(
  state: GitDirState,
  snapshot: Awaited<ReturnType<typeof fetchStatus>>,
): void {
  runInAction(() => {
    state.snapshot = snapshot
    state.error = null
  })
}

// ==================== 探测与刷新 ====================

/** 切换工作目录（会话切换 / 选目录时调）；目录没变则不重复探测。 */
export async function syncWorkspace(dir: string | null): Promise<void> {
  if (gitStore.dir === dir && gitStore.active.probed) return
  // 切到目标目录自己的桶：之前看过的目录带着缓存（快照 / 草稿 / 输出）原样回来，
  // 新目录是空桶（probed=false → 入口先不出现），随后由 probe 对齐
  gitStore.dir = dir
  if (!dir) return
  const state = gitStore.active
  if (!isGitEnvAvailable()) {
    markUnavailable(state, t('当前环境不支持 Git 功能'))
    return
  }
  await probe(state)
}

/** 探测仓库 + 首次加载（探测失败 = 不是仓库 / 没装 git，都落成不可用原因） */
async function probe(state: GitDirState): Promise<void> {
  const dir = state.dir
  if (!dir) return
  runInAction(() => {
    state.loading = true
  })
  try {
    const info = await repoInfo(dir)
    if (!info) {
      // 不是仓库 / 没装 git：入口自然不出现（见 GitEntry 显隐口径），同时清掉这个桶里
      // 上次探测留下的仓库派生缓存（外部删掉 .git 后不该还挂着旧分支 / 旧挑选状态）
      markUnavailable(state, t('当前工作目录不是 Git 仓库'))
      return
    }
    runInAction(() => {
      state.probed = true
      state.repo = info
      state.unavailable = null
    })
    await refreshStatusFor(state)
    await refreshRemotesFor(state)
  } catch (e) {
    // 这里最可能是「未检测到 git」
    markUnavailable(state, errorText(e))
  } finally {
    runInAction(() => {
      state.loading = false
    })
  }
}

/**
 * 在当前工作目录初始化仓库。
 *
 * 界面当前**不提供入口**（图标只在已有 `.git` 时出现，见 `GitEntry`），保留给命令面板 / 未来入口；
 * 用户在终端里 `git init` 后由 [`reprobeIfMissing`] 自动接上。
 */
export async function initRepo(): Promise<boolean> {
  const state = gitStore.active
  const dir = state.dir
  if (!dir) return false
  const info = await run(state, 'init', () => invokeInitRepo(dir))
  if (!info) return false
  runInAction(() => {
    state.repo = info
    state.unavailable = null
    state.probed = true
  })
  showToast(t('已初始化仓库'))
  await refreshStatusFor(state)
  await refreshBranchesFor(state)
  return true
}

/** 只刷当前目录的状态（分支列表单独刷 —— 大多数操作不会改分支） */
export async function refreshStatus(): Promise<void> {
  await refreshStatusFor(gitStore.active)
}

/** 刷指定目录桶的状态（带 taskId 对账：同一目录的下一次刷新会取代上一次） */
async function refreshStatusFor(state: GitDirState): Promise<void> {
  const dir = state.dir
  if (!dir || !state.repo) return
  if (state.statusTaskId) stopTask(state.statusTaskId)
  const taskId = newTaskId('git_status')
  state.statusTaskId = taskId
  try {
    const snapshot = await fetchStatus(dir, taskId)
    if (taskId !== state.statusTaskId) return // 已被更新的一次刷新取代，丢弃本次结果
    runInAction(() => {
      // 只落快照，**不清 error**：状态回读是读操作，不该把「上一次写操作为什么失败」抹掉
      //（`run()` 失败后会立刻回读一次，清掉就等于弹窗之外再也找不到原因）
      state.snapshot = snapshot
    })
    // 附带读取只在「面板开着 + 此刻正看着这个目录」时做：切到别的目录后，
    // 后台那次状态回读不该替别人决定要不要花 numstat / rev-list
    if (gitStore.open && gitStore.active === state) {
      // 行数统计只在面板打开时才有用（徽标只数文件）：它比 status 贵，关着不跑
      void refreshStatsFor(state)
      // 「未发布提交数」同理：只给头部那颗发布按钮上的数字用，且只在没有上游时才取
      void refreshUnpublishedFor(state)
      // 挑选 / 还原的进行中状态跟着快照一起刷：任意一次刷新之后，面板顶部的
      // 「继续 / 中止」都不会拄着上一次动作的旧结论（代价是两条 rev-parse）
      void loadPickStateFor(state)
    }
  } catch (e) {
    // 被新的一次刷新取代 / 面板关掉：旧那次是被我们 `stopTask` 取消的（Rust 回
    // 「git 操作已取消」），**不是错误**。成功路径有同一条对账，失败路径同样不能漏
    if (taskId !== state.statusTaskId) return
    runInAction(() => {
      state.error = errorText(e)
    })
  } finally {
    if (taskId === state.statusTaskId) state.statusTaskId = null
  }
}

/**
 * 取一次逐文件行数统计（面板里的「+12 −3」与顶部合计）。
 *
 * **只在面板打开时跑**：它比 `status` 贵（两次 `git diff --numstat` + 一次 `ls-files`，未跟踪文件
 * 还要逐个读来数行），而面板关着时徽标只需要文件数。失败不弹窗：行数是辅助信息，不该因为
 * 它把面板打断（错误落在 `error` 上，与其它旁路读取一致）。
 */
export async function refreshStats(): Promise<void> {
  await refreshStatsFor(gitStore.active)
}

async function refreshStatsFor(state: GitDirState): Promise<void> {
  const dir = state.dir
  if (!dir || !state.repo) return
  if (!gitStore.open || gitStore.active !== state) {
    // 面板关掉 = 行数再没有展示位置，清掉旧值（面板开着但已切到别的目录时不清：
    // 那是这个目录的缓存，切回来还能先摆着）
    if (!gitStore.open) {
      runInAction(() => {
        state.stats = null
      })
    }
    return
  }
  if (state.statsTaskId) stopTask(state.statsTaskId)
  const taskId = newTaskId('git_numstat')
  state.statsTaskId = taskId
  try {
    const report = await invokeNumstat(dir, taskId)
    if (taskId !== state.statsTaskId) return // 已被更新的一次取代，丢弃本次结果
    runInAction(() => {
      state.stats = report
    })
  } catch (e) {
    // 同 `refreshStatus`：被取代 / 面板关掉后的取消不算失败
    if (taskId !== state.statsTaskId) return
    runInAction(() => {
      state.error = errorText(e)
    })
  } finally {
    if (taskId === state.statsTaskId) state.statsTaskId = null
  }
}

/**
 * 取一次「未发布提交数」（头部「发布」按钮上的那个数字）。
 *
 * 四条口径：
 * 1. **只在面板打开 + 当前分支没有上游时取**：那颗按钮只在那种状态下存在，别的时候
 *    这个数字没有任何展示位置，白花一次 `rev-list`；
 * 2. **失败不弹窗 / 不写 error**：它只是按钮上的装饰，不该因此打断面板；
 * 3. **回来时对账**：期间切了会话 / 分支 / 多了新提交就丢掉这次结果（与 `refreshStatus`
 *    的 taskId 对账同一意图，这里直接比 dir + 分支名 + HEAD oid）；
 * 4. **离开条件时置 `null`**：发布成功后上游就建起来了，按钮连同数字一起消失，
 *    不能让旧数字留在 store 里等下一次误显。
 */
export async function refreshUnpublished(): Promise<void> {
  await refreshUnpublishedFor(gitStore.active)
}

async function refreshUnpublishedFor(state: GitDirState): Promise<void> {
  const dir = state.dir
  const head = state.snapshot?.head
  if (!dir || !state.repo || !gitStore.open || gitStore.active !== state || !head?.branch || !head.oid || head.upstream) {
    runInAction(() => {
      state.unpublished = null
    })
    return
  }
  const branch = head.branch
  const oid = head.oid
  try {
    const count = await invokeUnpublished(dir)
    const now = state.snapshot?.head
    if (gitStore.active !== state || now?.branch !== branch || now?.oid !== oid) return
    runInAction(() => {
      state.unpublished = count
    })
  } catch {
    runInAction(() => {
      state.unpublished = null
    })
  }
}

/** 刷新当前目录的分支列表（打开分支浮层时调） */
export async function refreshBranches(): Promise<void> {
  await refreshBranchesFor(gitStore.active)
}

async function refreshBranchesFor(state: GitDirState): Promise<void> {
  const dir = state.dir
  if (!dir || !state.repo) return
  try {
    const list = await fetchBranches(dir)
    runInAction(() => {
      state.branches = list
    })
  } catch (e) {
    runInAction(() => {
      state.error = errorText(e)
    })
  }
}

/** 刷新当前目录的远程列表。旁路读取：失败当「没有远程」，不打断面板 */
export async function refreshRemotes(): Promise<void> {
  await refreshRemotesFor(gitStore.active)
}

async function refreshRemotesFor(state: GitDirState): Promise<void> {
  const dir = state.dir
  if (!dir || !state.repo) return
  let list: Awaited<ReturnType<typeof fetchRemotes>> = []
  try {
    list = await fetchRemotes(dir)
  } catch {
    list = []
  }
  runInAction(() => {
    state.remotes = list
  })
}

export function setPanelOpen(open: boolean): void {
  runInAction(() => {
    gitStore.open = open
    // 「未发布提交数」只给面板头部那颗按钮看：收起来就没有展示位置，
    // 留着旧数字只会在下次打开时先闪一下（开面板会重新取）—— 所有目录桶一起清
    if (!open) gitStore.clearUnpublished()
  })
  // ⚠️ 收起气泡**不中断**任何进行中的 git 调用：用户点完提交 / 推送后随手点空白处是常态，
  //    那次操作必须跑完（结果落在 store 与 toast 上，不需要面板在场）。中断只走显式
  //    调用 `cancelSync`（同步入口拆成菜单项后暂时没有界面按钮）或下一次刷新取代上一次（taskId 对账）。
}

/**
 * 取消当前目录进行中的网络操作。只是发起中断：命令壳会等子进程真正退出后才报「已取消」。
 * 同步入口现在是「更多」里的三个直达菜单项，没有取消按钮 —— 保留给服务层与用例。
 */
export function cancelSync(): void {
  const state = gitStore.active
  if (!state.syncTaskId) return
  stopTask(state.syncTaskId)
  state.syncTaskId = null
}

/** 两次窗口激活刷新的最小间隔（ms），频繁切窗时别反复叫醒 git */
const FOCUS_REFRESH_MIN_INTERVAL_MS = 1500

/** 「还不是仓库」时重新探测的最小间隔：用户在终端里 `git init` 之后入口要能自己出现 */
const REPROBE_MIN_INTERVAL_MS = 5000

/**
 * 重新探测「现在是不是仓库了」。
 *
 * 入口只在**已有 `.git`** 时出现（见 `GitEntry`），所以「从没有变有」必须靠这一步：
 * 用户（或 AI）在终端里 `git init` 之后，下一次窗口激活 / 会话活动就能看到图标。
 * 代价是没装 git / 一直不是仓库时也会反复问一次 —— 5s 节流把这笔开销压在一次次 `rev-parse`。
 */
async function reprobeIfMissing(): Promise<void> {
  const state = gitStore.active
  if (!state.dir) return
  const now = Date.now()
  if (now - state.lastReprobeAt < REPROBE_MIN_INTERVAL_MS) return
  state.lastReprobeAt = now
  await probe(state)
}

/**
 * 窗口重新激活时调：用户在编辑器 / 终端里动过文件，切回来要看得见。
 * 不要求面板打开（标题栏徽标关着也显示）。
 */
export async function refreshOnFocus(): Promise<void> {
  const state = gitStore.active
  if (!state.dir) return
  const now = Date.now()
  if (now - state.lastFocusRefreshAt < FOCUS_REFRESH_MIN_INTERVAL_MS) return
  state.lastFocusRefreshAt = now
  if (!state.repo) {
    await reprobeIfMissing()
    return
  }
  await refreshStatusFor(state)
}

// ==================== 会话活动触发的自动刷新 ====================

/** 会话活动后的防抖窗口：把「连着调 10 个工具」压成一次刷新 */
const ACTIVITY_DEBOUNCE_MS = 2000

/** 待执行的防抖定时器（`null` = 没有排期） */
let activityTimer: ReturnType<typeof setTimeout> | null = null

/** 窗口是否处于激活状态（要的是 webview 真被激活） */
function isWindowActive(): boolean {
  return typeof document !== 'undefined' && document.hasFocus()
}

/**
 * 会话活动后防抖 2s 刷新一次状态。工作目录不匹配 / 窗口在后台 / 不是仓库均不排期；
 * 到点前再判一次（2s 内窗口可能切走或换了目录）。
 */
export function notifyWorkspaceActivity(dir: string | null): void {
  if (!dir || gitStore.dir !== dir || !isWindowActive()) return
  if (activityTimer !== null) clearTimeout(activityTimer)
  activityTimer = setTimeout(() => {
    activityTimer = null
    if (gitStore.dir !== dir || !isWindowActive()) return
    const state = gitStore.active
    // AI 可能刚在这个目录里 `git init` 了：没有仓库时改成重新探测，否则入口永远不会出现
    if (!state.repo) {
      void reprobeIfMissing()
      return
    }
    void refreshStatusFor(state)
  }, ACTIVITY_DEBOUNCE_MS)
}

// ==================== 写操作 ====================

export async function stage(paths: string[]): Promise<boolean> {
  const state = gitStore.active
  const dir = state.dir
  if (!dir || paths.length === 0) return false
  const snapshot = await run(state, 'stage', () => invokeStage(dir, paths))
  if (!snapshot) return false
  acceptSnapshot(state, snapshot)
  // index 变了：行数按**段**存放（staged / worktree），不重取的话行内会去旧的那一段里找
  // ——找不到就不画数字（实测反馈：全部取消暂存后切回「更改」，+N −M 全没了）
  void refreshStatsFor(state)
  return true
}

export async function unstage(paths: string[]): Promise<boolean> {
  const state = gitStore.active
  const dir = state.dir
  if (!dir || paths.length === 0) return false
  const snapshot = await run(state, 'unstage', () => invokeUnstage(dir, paths))
  if (!snapshot) return false
  acceptSnapshot(state, snapshot)
  // 同上：文件从 staged 段跳到 worktree 段，统计必须重取
  void refreshStatsFor(state)
  return true
}

/**
 * 丢弃改动 —— 界面上唯一会丢数据的入口，必须二次确认（已跟踪不可恢复，未跟踪进回收站）。
 */
export async function discard(paths: string[]): Promise<boolean> {
  const state = gitStore.active
  const dir = state.dir
  if (!dir || paths.length === 0) return false
  const ok = await MessagePrompt.propt(
    t('丢弃这些文件的改动？'),
    tpl(
      '共 $__count__ 个文件。已跟踪文件的改动丢弃后无法恢复；未跟踪文件会移入回收站。',
      { count: paths.length },
    ),
    { confirmText: t('丢弃'), cancelText: t('取消'), danger: true },
  )
  if (!ok) return false
  const snapshot = await run(state, 'discard', () => invokeDiscard(dir, paths))
  if (!snapshot) return false
  acceptSnapshot(state, snapshot)
  // 工作区文件被改写 / 删掉了：行内数字必须跟着重取（否则还挂着丢弃前的 +N −M）
  void refreshStatsFor(state)
  return true
}

/**
 * 提交。amend 时走 --amend（不要求暂存区非空）；否则暂存区空时先问「全部暂存并提交」。
 */
export async function commit(message: string, amend = false): Promise<boolean> {
  const state = gitStore.active
  const dir = state.dir
  if (!dir || !state.repo) return false
  if (!message.trim()) {
    showToast(t('提交信息不能为空'))
    return false
  }

  const snapshotEntries = state.snapshot?.entries ?? []
  const stagedCount = snapshotEntries.filter(
    (e) => e.kind !== 'untracked' && e.x !== '.' && e.x !== '?',
  ).length
  if (!amend && stagedCount === 0) {
    // ⚠️ rename / copy 的旧路径必须一起传：`git add <新路径>` 只记录新文件，旧路径的删除
    //    还留在工作区 → 提交后「改名」会变成「新增 + 旧文件还在」（与 stash 的同一条口径）。
    const all = [
      ...new Set(
        snapshotEntries.flatMap((e) => (e.orig_path ? [e.path, e.orig_path] : [e.path])),
      ),
    ]
    if (all.length === 0) {
      showToast(t('没有可提交的更改'))
      return false
    }
    // 快照被截断时「全部暂存」只涵盖前 5000 条 —— 必须当场说清，不能让人以为提了全部
    const truncatedHint =
      state.snapshot?.truncated === true
        ? `\n${t('变更过多，仅显示前 5000 条（请先处理未跟踪目录或补 .gitignore）')}`
        : ''
    const ok = await MessagePrompt.propt(
      t('暂存区为空'),
      tpl('当前没有已暂存的文件。是否把全部 $__count__ 个文件暂存后一起提交？', {
        count: snapshotEntries.length,
      }) + truncatedHint,
      { confirmText: t('全部暂存并提交'), cancelText: t('取消') },
    )
    if (!ok) return false
    const staged = await run(state, 'stage_all', () => invokeStage(dir, all))
    if (!staged) return false
    acceptSnapshot(state, staged)
  }

  const result = await run(state, amend ? 'commit_amend' : 'commit', () =>
    amend ? invokeCommitAmend(dir, message) : invokeCommit(dir, message),
  )
  if (!result) return false
  runInAction(() => {
    state.commitDraft = ''
    // hooks / 警告只在 stderr：丢掉它等于把「hook 动过什么」藏起来
    state.hookOutput = result.stderr.trim() ? result.stderr.trim() : null
  })
  showToast(
    amend
      ? tpl('已修改上次提交：$__summary__', { summary: result.summary })
      : result.summary
        ? tpl('已提交：$__summary__', { summary: result.summary })
        : t('已提交'),
  )
  await refreshStatusFor(state)
  return true
}

/** 撤销最后一次提交（reset --soft）：改动留在暂存区，但仍然二确（改写了提交历史）。 */
export async function undoLastCommit(): Promise<boolean> {
  const state = gitStore.active
  const dir = state.dir
  if (!dir || !state.repo) return false
  const ok = await MessagePrompt.propt(
    t('撤销上次提交？'),
    t('这条提交会被撤掉，它的改动全部保留在暂存区（不会丢代码）。'),
    { confirmText: t('撤销'), cancelText: t('取消'), danger: true },
  )
  if (!ok) return false
  const snapshot = await run(state, 'commit_undo', () => invokeUndoLastCommit(dir))
  if (!snapshot) return false
  acceptSnapshot(state, snapshot)
  // 撤掉的改动全进了暂存区：统计的段归属整体换了，不重取就看不到数字
  void refreshStatsFor(state)
  await refreshBranchesFor(state)
  showToast(t('已撤销上次提交，改动保留在暂存区'))
  return true
}

/**
 * 切换 / 新建 / 游离到某个分支。detach 专给远程分支（git switch origin/x 会 fatal）。
 */
export async function switchBranch(
  name: string,
  create: boolean,
  startPoint: string | null = null,
  detach = false,
): Promise<boolean> {
  const state = gitStore.active
  const dir = state.dir
  if (!dir || !state.repo) return false
  const snapshot = await run(state, 'branch_switch', () =>
    invokeSwitchBranch(dir, name, create, startPoint, detach),
  )
  if (!snapshot) return false
  acceptSnapshot(state, snapshot)
  await refreshBranchesFor(state)
  showToast(
    create
      ? tpl('已创建并切换到 $__name__', { name })
      : detach
        ? tpl('已游离到 $__name__（HEAD 不在任何分支上）', { name })
        : tpl('已切换到 $__name__', { name }),
  )
  return true
}

/** 删除本地分支；不一定自动改成 -D（用户要知道自己在丢什么） */
export async function removeBranch(name: string, force = false): Promise<boolean> {
  const state = gitStore.active
  const dir = state.dir
  if (!dir || !state.repo) return false
  const ok = await MessagePrompt.propt(
    force ? t('强制删除分支？') : t('删除分支？'),
    force
      ? tpl('$__name__ 会被强制删除：即使它上面有未合并的提交。', { name })
      : tpl('$__name__ 会被删除；若它有未合并的提交，git 会拒绝。', { name }),
    { confirmText: t('删除'), cancelText: t('取消'), danger: true },
  )
  if (!ok) return false
  const list = await run(state, 'branch_delete', () => invokeDeleteBranch(dir, name, force))
  if (!list) return false
  runInAction(() => {
    state.branches = list
  })
  showToast(tpl('已删除分支 $__name__', { name }))
  return true
}

/**
 * 重命名分支。额外刷状态：改的是当前分支时 snapshot.head.branch 也变了。
 */
export async function renameBranch(from: string, to: string): Promise<boolean> {
  const state = gitStore.active
  const dir = state.dir
  if (!dir || !state.repo) return false
  const name = to.trim()
  if (!name || name === from) return false
  const list = await run(state, 'branch_rename', () => invokeRenameBranch(dir, from, name))
  if (!list) return false
  runInAction(() => {
    state.branches = list
  })
  await refreshStatusFor(state)
  showToast(tpl('已重命名为 $__name__', { name }))
  return true
}

/** 分支名合法性（输入时即时校验，权威判定在 Rust） */
export function checkRefFormat(name: string): Promise<boolean> {
  const dir = gitStore.active.dir
  if (!dir) return Promise.resolve(false)
  return invokeCheckRefFormat(dir, name).catch(() => false)
}

// ==================== 合并（merge） ====================

/** 是否处于「合并中」（有未解决的冲突）。读操作：不进 busy */
export async function loadMergeState(): Promise<boolean> {
  const state = gitStore.active
  if (!state.dir || !state.repo) return false
  return invokeMergeState(state.dir).catch(() => false)
}

/**
 * 把某个分支合并到当前 HEAD。
 *
 * ⚠️ 冲突时 git 退出码 1，但**不是「什么都没发生」**：工作区已留下冲突标记、仓库进入
 * 「合并中」状态。`run()` 默认弹错误窗，git 的 `CONFLICT` 清单会原样落在里面（读不完也能复制），
 * 同时 `refreshStatus` 把它们列进面板的「冲突」段。
 */
export async function mergeBranch(name: string, noFf = false): Promise<boolean> {
  const state = gitStore.active
  const dir = state.dir
  if (!dir || !state.repo) return false
  const result = await run(state, 'merge', () => invokeMerge(dir, name, noFf))
  // 成功或冲突：两种都可能有新提交 / 新冲突落进快照 —— 失败路径的 `run()` 已自己回读过状态
  if (!result) return false
  acceptSnapshot(state, result.snapshot)
  // 合并会改写工作区（冲突时还多出标记）：行数统计必须重取，否则行内还挂着合并前的 +N −M
  void refreshStatsFor(state)
  showToast(
    result.up_to_date
      ? tpl('$__name__ 已经在当前分支里了，无需合并', { name })
      : result.fast_forward
        ? tpl('已快进合并 $__name__', { name })
        : tpl('已合并 $__name__（生成了合并提交）', { name }),
  )
  await refreshBranchesFor(state)
  return true
}

/** 中止进行中的合并（回到合并前）。⚠️ 会丢掉冲突解决到一半的编辑 → 二次确认 */
export async function abortMerge(): Promise<boolean> {
  const state = gitStore.active
  const dir = state.dir
  if (!dir || !state.repo) return false
  const ok = await MessagePrompt.propt(
    t('中止这次合并？'),
    t('工作区会回到合并之前：合并带入的改动与冲突标记都会被撤掉。'),
    { confirmText: t('中止合并'), cancelText: t('取消'), danger: true },
  )
  if (!ok) return false
  const snapshot = await run(state, 'merge_abort', () => invokeMergeAbort(dir))
  if (!snapshot) return false
  acceptSnapshot(state, snapshot)
  void refreshStatsFor(state)
  showToast(t('已中止合并'))
  return true
}

// ==================== 重置 / 挑选 / 还原 ====================

/**
 * 未了结的 cherry-pick / revert（读）—— 结果落到 store，面板顶部据它给「继续 / 中止」两条出路。
 *
 * 刷新时机与 `loadMergeState` 同：面板打开 / 窗口激活 / 每次动作之后。外部终端里的 git
 * 造成的漂移在下一次刷新时对齐（与合并中同一口径，不另起一套轮询）。
 */
export async function loadPickState(): Promise<GitPickState | null> {
  return loadPickStateFor(gitStore.active)
}

async function loadPickStateFor(state: GitDirState): Promise<GitPickState | null> {
  const dir = state.dir
  if (!dir || !state.repo) return null
  const pickState = await invokePickState(dir).catch((): null => null)
  runInAction(() => {
    state.pick = pickState
  })
  return pickState
}

/**
 * 把当前分支重置到某笔提交（`reset --soft`：**改动全留在暂存区**）。
 *
 * 先预览再动手：不在 HEAD 祖先链上的提交**不给做** —— 那是「把当前分支挪到一段无关历史」，只能在终端里显式操作。
 * 这一步拦在界面上（而非靠 git 报错）才能说清「为什么不能」。
 */
export async function resetToCommit(
  oid: string,
  subject: string,
): Promise<boolean> {
  const state = gitStore.active
  const dir = state.dir
  if (!dir || !state.repo) return false
  const preview = await run(state, 'reset_preview', () =>
    invokeResetPreview(dir, oid),
  )
  if (!preview) return false
  if (!preview.ancestor) {
    void MessagePrompt.info(
      t('这笔提交不在当前分支的历史上'),
      t(
        '只有当前分支的祖先提交才能作为重置目标：否则等于把当前分支挪到一段无关历史上。',
      ),
    )
    return false
  }
  if (preview.commits === 0) {
    void MessagePrompt.info(
      t('无需重置'),
      t('当前分支已经在这笔提交上。'),
    )
    return false
  }
  const ok = await MessagePrompt.propt(
    t('重置到这笔提交？'),
    tpl(
      '当前分支会退到「$__subject__」，之后的 $__count__ 条提交被撤掉；它们的改动全部保留在暂存区（不会丢代码）。',
      { subject, count: preview.commits },
    ),
    { confirmText: t('重置'), cancelText: t('取消'), danger: true },
  )
  if (!ok) return false
  const snapshot = await run(state, 'reset_soft', () => invokeResetSoft(dir, oid))
  if (!snapshot) return false
  acceptSnapshot(state, snapshot)
  // 工作区被改写（撤掉的提交带来的改动进了暂存区）→ 行数统计必须重取
  void refreshStatsFor(state)
  void refreshBranchesFor(state)
  showToast(tpl('已重置到「$__subject__」，改动保留在暂存区', { subject }))
  return true
}

/**
 * 挑选（cherry-pick）/ 还原（revert）一条提交。两种动作都**写历史**（生成新提交）→ 都先二确。
 *
 * ⚠️ 冲突时 `run()` 弹的错误窗里带着 git 的 `CONFLICT` 清单；此时仓库已进入「挑选中 / 还原中」，
 * 必须**立刻回读状态**，面板顶部才会出现「继续 / 中止」两条出路（否则冲突解到一半的用户只剩终端）。
 */
export async function pickCommit(
  kind: GitPickKind,
  oid: string,
  subject: string,
): Promise<boolean> {
  const state = gitStore.active
  const dir = state.dir
  if (!dir || !state.repo) return false
  const isPick = kind === 'cherry-pick'
  const ok = await MessagePrompt.propt(
    isPick ? t('挑选这条提交到当前分支？') : t('还原这条提交？'),
    isPick
      ? tpl('会把「$__subject__」的改动作为一条新提交搬到当前分支。', {
          subject,
        })
      : tpl('会生成一条新提交，把「$__subject__」的改动反向撤销。', {
          subject,
        }),
    { confirmText: isPick ? t('挑选') : t('还原'), cancelText: t('取消') },
  )
  if (!ok) return false
  const result = await run(state, 'pick', () => invokePick(dir, kind, oid))
  // 冲突时 `run()` 失败分支会自己回读一次状态（→ refreshStatus → loadPickState），
  // 面板顶部的「继续 / 中止」就是这么出现的；这里不重复发一次 IPC
  if (!result) return false
  acceptSnapshot(state, result.snapshot)
  void refreshStatsFor(state)
  void refreshBranchesFor(state)
  showToast(
    isPick
      ? tpl('已挑选「$__subject__」', { subject })
      : tpl('已还原「$__subject__」', { subject }),
  )
  return true
}

/** 继续进行中的挑选 / 还原（冲突已解决并**暂存**，否则 git 会拒并原样带回原因） */
export async function resumePick(kind: GitPickKind): Promise<boolean> {
  const state = gitStore.active
  const dir = state.dir
  if (!dir || !state.repo) return false
  const snapshot = await run(state, 'pick_resume', () => invokePickResume(dir, kind))
  if (!snapshot) return false
  acceptSnapshot(state, snapshot)
  runInAction(() => {
    state.pick = null
  })
  void refreshStatsFor(state)
  void refreshBranchesFor(state)
  showToast(kind === 'cherry-pick' ? t('已继续挑选') : t('已继续还原'))
  return true
}

/** 中止进行中的挑选 / 还原。⚠️ 会丢掉冲突解决到一半的编辑 → 二确 */
export async function abortPick(kind: GitPickKind): Promise<boolean> {
  const state = gitStore.active
  const dir = state.dir
  if (!dir || !state.repo) return false
  const ok = await MessagePrompt.propt(
    kind === 'cherry-pick' ? t('中止这次挑选？') : t('中止这次还原？'),
    t('工作区会回到动作之前：已解决的冲突与带入的改动都会被撤掉。'),
    { confirmText: t('中止'), cancelText: t('取消'), danger: true },
  )
  if (!ok) return false
  const snapshot = await run(state, 'pick_abort', () => invokePickAbort(dir, kind))
  if (!snapshot) return false
  acceptSnapshot(state, snapshot)
  runInAction(() => {
    state.pick = null
  })
  void refreshStatsFor(state)
  showToast(kind === 'cherry-pick' ? t('已中止挑选') : t('已中止还原'))
  return true
}

// ==================== 远程（凭据交给本机配置：SSH 密钥 / 系统凭据助手） ====================

/**
 * 一次网络操作的公共流程：busy 串行 → 落输出 → toast → 刷新状态与分支。
 * remote 由调用方显式给出（两边都猜会出现「界面说 origin、实际跑了别的」）；传 `null` = 交给
 * Rust `pick`（origin → 唯一一个 → 都不是就报错，多个远程不猜）。
 * 失败一律走持久错误窗：调用方是「更多」菜单，点完菜单就收了，没有原位可以读多行 stderr。
 *
 * `state` 由调用方给出：`syncNow` 连跑拉取 + 推送时，两步必须都落在同一目录（期间切走也一样）。
 */
async function syncAction(
  state: GitDirState,
  label: string,
  call: (dir: string, remote: string | null, taskId: string) => Promise<GitSyncResult>,
  remote: string | null,
  success: (result: GitSyncResult) => string,
): Promise<boolean> {
  const dir = state.dir
  if (!dir || !state.repo) return false
  // 同一目录已有写操作在跑：直接拒绝，**不能**先覆盖在途同步的 `syncTaskId` ——
  // 那会让旧那次失败被 `stale()` 当成「自己叫停的」静默吞掉，`cancelSync()` 也停不掉它。
  if (state.busy) return false
  const taskId = newTaskId(`git_${label}`)
  state.syncTaskId = taskId
  let result: GitSyncResult | null = null
  try {
    result = await run(state, label, () => call(dir, remote, taskId), {
      // `cancelSync()` 会把 `syncTaskId` 置空，再次发起会换成新 id：
      // 两种都说明「这一次的失败是我自己叫停的」
      stale: () => state.syncTaskId !== taskId,
    })
  } finally {
    if (state.syncTaskId === taskId) state.syncTaskId = null
  }
  if (!result) return false
  const output = result.output.trim()
  runInAction(() => {
    state.syncOutput = output || null
  })
  showToast(success(result))
  await refreshStatusFor(state)
  await refreshBranchesFor(state)
  return true
}

/** 成功文案（三个远程菜单项与一键同步共用，避免两处文案跑偏） */
const pullDone = (r: GitSyncResult): string =>
  tpl('已从 $__remote__ 拉取', { remote: r.remote })
const pushDone = (r: GitSyncResult): string =>
  tpl('已推送到 $__remote__', { remote: r.remote })

/** fetch：只更新远程跟踪分支，不动工作区 */
export function fetchRemote(remote: string | null = null): Promise<boolean> {
  return syncAction(gitStore.active, 'fetch', invokeFetch, remote, (r) =>
    tpl('已从 $__remote__ 获取更新', { remote: r.remote }),
  )
}

/** pull --ff-only：快进不了就失败，不生成 merge 提交 */
export function pullRemote(remote: string | null = null): Promise<boolean> {
  return syncAction(gitStore.active, 'pull', invokePull, remote, pullDone)
}

/** push（无上游时 Rust 侧自动 -u）；不做强推也不二次确认 */
export function pushRemote(remote: string | null = null): Promise<boolean> {
  return syncAction(gitStore.active, 'push', invokePush, remote, pushDone)
}

/**
 * 发布当前分支：把本地分支推到远程并**建立跟踪关系**（Rust 的 `push` 在没有上游时自动带 `-u`）。
 *
 * 面板头部那颗「发布」按钮的落点。出现条件在 `GitPanel`：本地分支**有提交**、**还没有上游**
 * （新建的 dev 没有 origin/dev，或远程分支在却没设跟踪 —— 两种情况在这里是同一件事）、
 * 且仓库**配了远程地址**。
 *
 * ⚠️ 不传远程名：没有上游就无从反推（`remoteOf` 要的是 `origin/main` 这种字符串），
 * 交给 Rust `pick`（origin → 唯一一个 → 多个就报错，界面不猜）。
 * 成功后 `syncAction` 会回读状态 —— 上游建立起来，那颗按钮自己就消失了。
 */
export async function publishBranch(): Promise<boolean> {
  const state = gitStore.active
  const head = state.snapshot?.head
  if (!head?.branch || !head.oid || head.upstream) return false
  const branch = head.branch
  return syncAction(state, 'publish', invokePush, null, (r) =>
    tpl('已发布分支 $__branch__ 到 $__remote__', {
      branch: r.branch ?? branch,
      remote: r.remote,
    }),
  )
}

/**
 * 从 upstream（`origin/main`）反推远程名。
 * ⚠️ 远程名本身允许含 `/`，所以先按已加载的远程列表取**最长前缀**，取不到才退回第一段。
 */
function remoteOf(state: GitDirState, upstream: string | null): string | null {
  if (!upstream) return null
  const names = state.remotes
    .map((r) => r.name)
    .sort((a, b) => b.length - a.length)
  const hit = names.find((n) => upstream.startsWith(`${n}/`))
  if (hit) return hit
  const slash = upstream.indexOf('/')
  return slash > 0 ? upstream.slice(0, slash) : null
}

/**
 * 一键同步（面板头部的落差按钮）：**先拉取（--ff-only）再推送**。
 *
 * 顺序不能反：分叉时先推会被远程拒（non-fast-forward），用户还得再点一次；
 * 而 `--ff-only` 拉取在「本地已是最新」时只是无害的 no-op。任一步失败即停 ——
 * 后面的动作是建立在前面成功的前提上的。
 */
export async function syncNow(): Promise<boolean> {
  const state = gitStore.active
  const head = state.snapshot?.head
  if (!head?.branch) return false
  const remote = remoteOf(state, head.upstream)
  if (
    head.behind > 0 &&
    !(await syncAction(state, 'pull', invokePull, remote, pullDone))
  )
    return false
  // 拉取后 ahead 可能变了（快进带进来的提交本来就在远程上）→ 以新快照为准
  const after = state.snapshot?.head
  if (
    (after?.ahead ?? 0) > 0 &&
    !(await syncAction(state, 'push', invokePush, remote, pushDone))
  )
    return false
  return true
}

/**
 * 测试远程连接（ls-remote）。不进 busy、不写 store：诊断失败由调用方原地显示。
 */
export async function testRemote(remote: string | null = null): Promise<void> {
  const state = gitStore.active
  if (!state.dir || !state.repo) throw new Error(t('当前工作目录不是 Git 仓库'))
  await invokeTestRemote(state.dir, remote, newTaskId('git_remote_test'))
}

// ==================== 提交记录 ====================

/** 一页提交记录条数（加载更多按它推进 skip） */
export const LOG_PAGE_SIZE = 50

/**
 * 提交图一页条数（远大于列表）：首页要装得下各分支头，50 条往往只有一条直线。
 */
export const GRAPH_PAGE_SIZE = 200

/**
 * 取一页提交记录。不进 busy、不写 store、失败抛出（弹窗自有位置说清原因）；
 * 页大小按 scope 给，因为「还有没有下一页」靠「拿回的是不是整页」判定。
 */
export async function loadCommits(
  skip: number,
  scope: GitLogScope = 'head',
): Promise<GitCommitLogEntry[]> {
  const dir = gitStore.active.dir
  if (!dir) throw new Error(t('当前工作目录不是 Git 仓库'))
  const limit = scope === 'all' ? GRAPH_PAGE_SIZE : LOG_PAGE_SIZE
  return invokeLog(dir, skip, limit, scope, newTaskId(`git_log_${scope}`))
}

// ==================== 差异 ====================

/**
 * 取差异两侧内容。不缓存，失败抛出（弹窗里显示错误行）。
 */
export async function loadDiffSides(
  path: string,
  scope: GitDiffScope,
  origPath: string | null,
): Promise<GitDiffSides> {
  const dir = gitStore.active.dir
  if (!dir) throw new Error(t('当前工作目录不是 Git 仓库'))
  return invokeDiffSides(dir, path, scope, origPath, newTaskId('git_diff'))
}

// ==================== 提交详情 ====================

/**
 * 取提交详情。与差异正文同一取舍：不缓存、不进 busy，失败抛出。
 */
export async function loadCommitDetail(oid: string): Promise<GitCommitDetail> {
  const dir = gitStore.active.dir
  if (!dir) throw new Error(t('当前工作目录不是 Git 仓库'))
  return invokeCommitDetail(dir, oid)
}

/** 某提交里一条路径的两侧内容（按需取：整个提交的 diff 可能几十 MB） */
export async function loadCommitFileSides(
  oid: string,
  path: string,
  origPath: string | null,
): Promise<GitDiffSides> {
  const dir = gitStore.active.dir
  if (!dir) throw new Error(t('当前工作目录不是 Git 仓库'))
  return invokeCommitFileSides(dir, oid, path, origPath, newTaskId('git_commit_diff'))
}

// ==================== 贮藏（stash） ====================

/** 取当前目录的贮藏列表（浮层打开时调）。失败落 error、不弹窗 —— 打开浮层就弹错误窗太吵 */
export async function refreshStashes(): Promise<void> {
  await refreshStashesFor(gitStore.active)
}

async function refreshStashesFor(state: GitDirState): Promise<void> {
  const dir = state.dir
  if (!dir || !state.repo) return
  try {
    const list = await fetchStashes(dir)
    runInAction(() => {
      state.stashes = list
    })
  } catch (e) {
    runInAction(() => {
      state.error = errorText(e)
    })
  }
}

/**
 * 新建贮藏。
 *
 * 无改动 / 无提交 / 有冲突三种情况都由 Rust 侧拒绝（`git stash push` 在「没东西可贮藏」时
 * 退出码是 **0**，前端不能拿它当成功）；这里不重复判一遍，免得两处口径漂移。
 *
 * `paths` = 只贮藏选中的文件（空数组 = 全部）：`git stash push -- <路径>` 只收这些路径的改动，
 * 其余留在工作区。⚠️ 空数组在这里是「全部」而不是「什么都没选」——「一个都没选」必须由界面
 * 在调用前拦住（否则会变成「全选贮藏」）。
 */
export async function createStash(
  message: string,
  includeUntracked: boolean,
  keepIndex: boolean,
  paths: string[] = [],
): Promise<boolean> {
  const state = gitStore.active
  const dir = state.dir
  if (!dir || !state.repo) return false
  const result = await run(state, 'stash_push', () =>
    invokeStashPush(dir, message, includeUntracked, keepIndex, paths),
  )
  if (!result) return false
  runInAction(() => {
    state.snapshot = result.snapshot
    state.stashes = result.stashes
  })
  // 工作区变了：行数统计（`+N −M`）跟着重取（面板关着时 `refreshStats` 自己会跳过）
  void refreshStatsFor(state)
  showToast(paths.length > 0 ? t('已贮藏选中的文件') : t('已贮藏当前更改'))
  return true
}

/**
 * 应用（`pop = false`，条目保留）或应用并删除（`pop = true`）。
 *
 * ⚠️ 应用失败**不等于什么都没发生**：工作区有同类改动时 git 会 `Aborting`（工作区不动），
 * 但内容真冲突时退出码 1 且**工作区已经留下冲突标记** —— 那种情况必须说清，否则用户以为
 * 「什么都没变」，接着去提交，就把冲突标记一起提交了。
 */
export async function applyStash(oid: string, pop: boolean): Promise<boolean> {
  const state = gitStore.active
  const dir = state.dir
  if (!dir || !state.repo) return false
  const result = await run(state, pop ? 'stash_pop' : 'stash_apply', () =>
    invokeStashApply(dir, oid, false, pop),
  )
  if (!result) {
    // `run()` 已经刷过一次状态；再读一次，按「有没有冲突」决定要不要补那句话
    await refreshStatusFor(state)
    const conflicts = (state.snapshot?.entries ?? []).filter(
      (entry) => entry.kind === 'unmerged',
    ).length
    if (conflicts > 0) {
      runInAction(() => {
        if (!state.errorBox) return
        state.errorBox = {
          ...state.errorBox,
          text: `${state.errorBox.text}\n\n${t(
            '工作区已留下冲突标记：在编辑器里解决后暂存，或丢弃这些文件再重试。',
          )}`,
        }
      })
    }
    return false
  }
  runInAction(() => {
    state.snapshot = result.snapshot
    state.stashes = result.stashes
    // pop 把这条删了：它不再是「可撤销的删除」（再撤销等于凭空多出一条）
    if (pop && state.lastDropped?.oid === oid) state.lastDropped = null
  })
  // 应用后工作区多了一批改动：行数统计必须重取（否则行内不显示 +N −M，看着像「没改动」）
  void refreshStatsFor(state)
  showToast(pop ? t('已应用并删除贮藏') : t('已应用贮藏（条目保留）'))
  return true
}

/** 删除贮藏（⚠️ 破坏性：二次确认；删掉的条目在本会话内可撤销） */
export async function dropStash(oid: string): Promise<boolean> {
  const state = gitStore.active
  const dir = state.dir
  if (!dir || !state.repo) return false
  const entry = state.stashes.find((item) => item.oid === oid)
  const summary = entry
    ? stashSummary(entry, t('（无贮藏信息）'))
    : oid.slice(0, 7)
  const ok = await MessagePrompt.propt(
    t('删除这条贮藏？'),
    `${summary}\n\n${t('删除后可以在本次会话里撤销；关闭应用之后只能靠 git reflog 找回。')}`,
    { confirmText: t('删除'), cancelText: t('取消'), danger: true },
  )
  if (!ok) return false
  const result = await run(state, 'stash_drop', () => invokeStashDrop(dir, oid))
  if (!result) return false
  runInAction(() => {
    state.stashes = result.stashes
    state.lastDropped = { oid: result.oid, message: result.message }
  })
  showToast(t('已删除贮藏'))
  return true
}

/** 撤销删除：`stash store` 把同一个 oid 放回列表顶部 */
export async function undoDropStash(): Promise<void> {
  const state = gitStore.active
  const dir = state.dir
  const dropped = state.lastDropped
  if (!dir || !state.repo || !dropped) return
  const list = await run(state, 'stash_restore', () =>
    invokeStashRestore(dir, dropped.oid, dropped.message),
  )
  if (!list) return
  runInAction(() => {
    state.stashes = list
    state.lastDropped = null
  })
  showToast(t('已恢复删除的贮藏'))
}
