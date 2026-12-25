/**
 * gitStore — 「源代码管理」面板的**唯一状态源**（mobx observable）。
 *
 * 状态**按工作目录隔离**：每个 dir 一份 [`GitDirState`]，`gitStore` 只是「当前激活目录」的
 * 门面（属性读写都转给该目录自己的桶）。这么分之后：
 * - 在 A 目录里提交中（`busy`），切到 B 目录看不到 A 的「执行中」，B 也能照常开自己的操作；
 * - A 那次操作跑完只落 A 的桶（快照 / 错误 / 输出），不会覆盖 B 正在看的东西；
 * - 切回 A 时上一份状态还在（缓存），再由 `syncWorkspace` 在后台重新对齐一次；
 * - 隔离按**工作目录**，不是按会话：同一个目录的多个会话共用一份。
 *
 * 只有 `open`（面板开没开）是全局界面开关 —— 面板只挂在当前页，不按目录存多份。
 *
 * 只放界面要渲染的东西：仓库信息、快照、分支、进行中的操作、错误。
 * ⚠️ **不缓存 diff 正文**（差异视图自己按需取、用完即弃）：把文件正文留在 store 里，
 * 只会让「面板关掉之后还抱着一堆文本」和「切了分支却还在显示旧内容」这两个问题同时出现。
 */
import { computed, makeObservable, observable, runInAction } from 'mobx'
import type {
  GitBranchInfo,
  GitPickState,
  GitRemoteInfo,
  GitRepoInfo,
  GitStashEntry,
  GitStatReport,
  GitStatusSnapshot,
} from '@/domain/git'

/** 一个工作目录的 git 状态桶（`gitStore` 的属性只是它的转发门面） */
export class GitDirState {
  /**
   * 这个桶对应的目录（`null` 槽位用空串占位；各处判定一律看 `!dir`）。
   * ⚠️ 它可以是仓库的**任意子目录**：路径基准（cwd = 仓库根、路径 = 仓库根相对）由 Rust 侧
   * `repo::root_of` 统一，前端不做任何路径拼接（见 `docs/agents/14-git-management.md` §11.53 ⑫）。
   */
  readonly dir: string
  /** 是否已对当前 dir 探测过 —— 区分「还没探」与「探过、不是 Git 仓库」 */
  probed = false
  repo: GitRepoInfo | null = null
  /** 不可用原因（未检测到 git / 探测出错）—— `null` = 一切正常 */
  unavailable: string | null = null
  snapshot: GitStatusSnapshot | null = null
  /**
   * 逐文件行数统计（`+12 −3` 与顶部合计）—— **只在面板打开时取**：它比 `status` 贵（多了两次
   * `git diff` + 一次 `ls-files`），面板关着时只有徒标数文件，不需要行数。
   */
  stats: GitStatReport | null = null
  branches: GitBranchInfo[] = []
  /**
   * 当前分支上「远程还没有」的提交数 —— 头部「发布分支」按钮上的数字。
   *
   * `null` = 还没取到 / 取不到 / 用不上（有上游、面板关着）：按钮那时只显示图标。
   * `0` = 远程已经有了（例如 `origin/dev` 存在，只是没设跟踪）—— 同样不显示数字。
   */
  unpublished: number | null = null
  /** 远程仓库（`git remote -v`）—— 一键同步据此从 upstream（`origin/main`）反推远程名 */
  remotes: GitRemoteInfo[] = []
  /**
   * 贮藏条目（新 → 旧）。
   *
   * **不随面板刷新轮询**：只在贮藏浮层打开 / 贮藏写操作后取（列表比 `status` 贵，而面板关着时
   * 没有任何地方要展示它）。
   */
  stashes: GitStashEntry[] = []
  /**
   * 最近一次**删除**的贮藏（供「撤销删除」）：`stash store` 能把同一个 oid 放回栈顶。
   * 只留最近一条 —— 撤销是「刚删错了」的兜底，不是历史记录。
   */
  lastDropped: { oid: string; message: string } | null = null
  /** 首次加载（骨架屏） */
  loading = false
  /** 正在进行的操作名（按钮禁用 + 文案）；`null` = 空闲 */
  busy: string | null = null
  /** 最近一次错误（面板顶部一句话；任何一次成功都会清空它） */
  error: string | null = null
  /**
   * 失败弹窗的内容（`run()` 失败时填）—— **持久**，只能由用户关掉。
   *
   * 为什么不用 toast：git 的报错是多行 stderr，真正的下一步常写在 `hint:` 行上；
   * 几秒就消失的提示既读不完、也不能复制，用户还没看清就没了。
   */
  errorBox: { op: string; text: string } | null = null
  /** 提交信息草稿（面板重开后仍在：写一半切走不该丢；不同目录各写各的） */
  commitDraft = ''
  /**
   * 最近一次提交里 git 的 stderr（hooks 的输出 / 警告）—— 非空才展示「提交输出」块。
   *
   * 正常提交为空，所以它不是「提交日志」，而是「这次提交有没有顺手动过什么」的告警。
   * 只留最近一份：下一条提交覆盖它，用户手动关掉也清空。
   */
  hookOutput: string | null = null
  /**
   * 最近一次**网络操作**（fetch / pull / push）的 git 输出 —— 非空才展示。
   *
   * 与 `hookOutput` 分开：两者来源不同、时机不同（提交不一定推送），共用一份字段会出现
   * 「推了一下，提交输出块现在装的是 push 的进度」这种错位。
   */
  syncOutput: string | null = null
  /**
   * 未了结的 cherry-pick / revert（`null` = 没有）—— 面板顶部据此给「继续 / 中止」两条出路。
   *
   * ⚠️ 与「合并中」分开存：一次只能有一个在进行，但用户点错时「现在到底在哪个状态里」
   * 必须能说得出来（合并的提示在 `GitMergeMenu` 里，挑选 / 还原的没有单独浮层）。
   * 刷新时机：面板打开 / 窗口激活 / 每次动作之后 —— 外部终端里的 git 造成的漂移，
   * 下一次刷新时对齐（与 `loadMergeState` 同一口径）。
   */
  pick: GitPickState | null = null

  // ---- 以下是编排层的对账状态（不是 observable：界面不读，只是任务 id / 节流时刻） ----
  /** 进行中的 status 任务 id —— 同一目录起新的一次前先把它停掉（不同目录互不打断） */
  statusTaskId: string | null = null
  /** 进行中的行数统计任务 id（同理：新的一次先停掉旧的） */
  statsTaskId: string | null = null
  /** 进行中的网络操作任务 id：被 `cancelSync` / 新的同步取代而停止（关面板不停） */
  syncTaskId: string | null = null
  /** 上一次窗口激活刷新的时刻（节流按目录各自记：切换目录本身不该被上一目录的节流挡住） */
  lastFocusRefreshAt = 0
  /** 「还不是仓库」时上一次重新探测的时刻（同理，按目录各自记） */
  lastReprobeAt = 0

  constructor(dir: string) {
    this.dir = dir
    makeObservable(this, {
      probed: observable,
      repo: observable,
      unavailable: observable,
      snapshot: observable,
      stats: observable,
      branches: observable,
      unpublished: observable,
      remotes: observable,
      stashes: observable,
      lastDropped: observable,
      loading: observable,
      busy: observable,
      error: observable,
      errorBox: observable,
      commitDraft: observable,
      hookOutput: observable,
      syncOutput: observable,
      pick: observable,
    })
  }
}

/** 失活目录桶保留仓库派生缓存的个数上限（超出后释放最久未用的，草稿与错误仍保留） */
export const MAX_CACHED_DIR_BUCKETS = 20

/**
 * 释放一个桶里的**仓库派生缓存**（快照 / 统计 / 分支 / 远程 / 贮藏 / 输出…）。
 * 只保留用户自己写下的东西（提交草稿、错误与错误弹窗）与桶本身；下次切回重新探测。
 * 调用方需已在 action 内。
 */
function releaseRepoCache(bucket: GitDirState): void {
  // 已经是释放过的空壳：不重复赋值（避免无意义地触发 observable）
  if (
    !bucket.probed &&
    bucket.repo === null &&
    bucket.unavailable === null &&
    bucket.snapshot === null &&
    bucket.stats === null &&
    bucket.branches.length === 0 &&
    bucket.remotes.length === 0 &&
    bucket.stashes.length === 0 &&
    bucket.lastDropped === null &&
    bucket.unpublished === null &&
    bucket.pick === null &&
    bucket.hookOutput === null &&
    bucket.syncOutput === null
  ) {
    return
  }
  bucket.probed = false
  bucket.repo = null
  bucket.unavailable = null
  bucket.snapshot = null
  bucket.stats = null
  bucket.branches = []
  bucket.remotes = []
  bucket.stashes = []
  bucket.lastDropped = null
  bucket.unpublished = null
  bucket.pick = null
  bucket.hookOutput = null
  bucket.syncOutput = null
}

class GitStore {
  /** 当前激活的工作目录（= 面板此刻绑定的那个） */
  private _dir: string | null = null
  /**
   * 每个工作目录一份状态桶（键 = 原样传入的 dir；`null` 也占一格，给「还没定目录」兜底）。
   * 切走不删：切回来先摆缓存、再后台对齐 —— 这正是「状态隔离」而不是「状态清空」。
   * 失活桶的仓库派生缓存有 LRU 上限（见 `trimRepoCache`），草稿与错误永远留着。
   */
  private readonly buckets = new Map<string | null, GitDirState>()
  /** 面板是否打开 —— 全局一份的界面开关（刷新时机由它决定：关闭时不做任何 IO） */
  open = false

  constructor() {
    this.buckets.set(null, new GitDirState(''))
    makeObservable<GitStore, '_dir'>(this, {
      _dir: observable,
      open: observable,
      dir: computed,
      active: computed,
      probed: computed,
      repo: computed,
      unavailable: computed,
      snapshot: computed,
      stats: computed,
      branches: computed,
      unpublished: computed,
      remotes: computed,
      stashes: computed,
      lastDropped: computed,
      loading: computed,
      busy: computed,
      error: computed,
      errorBox: computed,
      commitDraft: computed,
      hookOutput: computed,
      syncOutput: computed,
      pick: computed,
    })
  }

  /** 当前激活的工作目录；`null` = 还没定 */
  get dir(): string | null {
    return this._dir
  }

  /** 切换工作目录：目录没变不动；第一次见到的目录建一个空桶（已有桶原样保留，切回来接着用） */
  set dir(next: string | null) {
    if (this._dir === next) return
    runInAction(() => {
      this._dir = next
      const existing = this.buckets.get(next)
      if (existing) {
        // 标记为最近使用：Map 的插入序就是 LRU 淘汰的顺序
        this.buckets.delete(next)
        this.buckets.set(next, existing)
        return
      }
      this.buckets.set(next, new GitDirState(next ?? ''))
      this.trimRepoCache()
    })
  }

  /**
   * 失活目录桶超过上限时，释放最久未用那批桶的**仓库派生缓存**（快照 / 统计 / 分支 / 贮藏…）。
   * 草稿、错误、错误弹窗是用户数据，留着不动；正在跑操作（busy / 有任务）的桶跳过。
   * 释放后的桶 `probed=false`：切回去重新探测，和第一次进入该目录同一条路径。
   */
  private trimRepoCache(): void {
    const idle = [...this.buckets.entries()].filter(
      ([key, bucket]) =>
        key !== null &&
        key !== this._dir &&
        bucket.busy === null &&
        !bucket.loading &&
        bucket.statusTaskId === null &&
        bucket.statsTaskId === null &&
        bucket.syncTaskId === null,
    )
    const excess = idle.length - MAX_CACHED_DIR_BUCKETS
    for (let i = 0; i < excess; i++) releaseRepoCache(idle[i][1])
  }

  /**
   * 清掉**所有**目录桶里的「未发布提交数」（面板收起就没有展示位置：不止当前目录，
   * 其它目录的缓存也不该留着旧数字，否则切过去在刷新回来前会先闪一下）。
   */
  clearUnpublished(): void {
    runInAction(() => {
      for (const bucket of this.buckets.values()) bucket.unpublished = null
    })
  }

  /** 当前激活目录的状态桶 —— service 层在异步调用开头捕获它，后续都写回这一桶 */
  get active(): GitDirState {
    // `dir` 的 setter 与构造函数保证每个 `_dir` 都在表里（兜底回 null 槽位，永不 undefined）
    return this.buckets.get(this._dir) ?? (this.buckets.get(null) as GitDirState)
  }

  // ---- 以下属性按「当前目录」转发到它自己的桶（写法保持既有调用方零改动） ----

  get probed(): boolean {
    return this.active.probed
  }

  set probed(v: boolean) {
    this.active.probed = v
  }

  get repo(): GitRepoInfo | null {
    return this.active.repo
  }

  set repo(v: GitRepoInfo | null) {
    this.active.repo = v
  }

  get unavailable(): string | null {
    return this.active.unavailable
  }

  set unavailable(v: string | null) {
    this.active.unavailable = v
  }

  get snapshot(): GitStatusSnapshot | null {
    return this.active.snapshot
  }

  set snapshot(v: GitStatusSnapshot | null) {
    this.active.snapshot = v
  }

  get stats(): GitStatReport | null {
    return this.active.stats
  }

  set stats(v: GitStatReport | null) {
    this.active.stats = v
  }

  get branches(): GitBranchInfo[] {
    return this.active.branches
  }

  set branches(v: GitBranchInfo[]) {
    this.active.branches = v
  }

  get unpublished(): number | null {
    return this.active.unpublished
  }

  set unpublished(v: number | null) {
    this.active.unpublished = v
  }

  get remotes(): GitRemoteInfo[] {
    return this.active.remotes
  }

  set remotes(v: GitRemoteInfo[]) {
    this.active.remotes = v
  }

  get stashes(): GitStashEntry[] {
    return this.active.stashes
  }

  set stashes(v: GitStashEntry[]) {
    this.active.stashes = v
  }

  get lastDropped(): { oid: string; message: string } | null {
    return this.active.lastDropped
  }

  set lastDropped(v: { oid: string; message: string } | null) {
    this.active.lastDropped = v
  }

  get loading(): boolean {
    return this.active.loading
  }

  set loading(v: boolean) {
    this.active.loading = v
  }

  get busy(): string | null {
    return this.active.busy
  }

  set busy(v: string | null) {
    this.active.busy = v
  }

  get error(): string | null {
    return this.active.error
  }

  set error(v: string | null) {
    this.active.error = v
  }

  get errorBox(): { op: string; text: string } | null {
    return this.active.errorBox
  }

  set errorBox(v: { op: string; text: string } | null) {
    this.active.errorBox = v
  }

  get commitDraft(): string {
    return this.active.commitDraft
  }

  set commitDraft(v: string) {
    this.active.commitDraft = v
  }

  get hookOutput(): string | null {
    return this.active.hookOutput
  }

  set hookOutput(v: string | null) {
    this.active.hookOutput = v
  }

  get syncOutput(): string | null {
    return this.active.syncOutput
  }

  set syncOutput(v: string | null) {
    this.active.syncOutput = v
  }

  get pick(): GitPickState | null {
    return this.active.pick
  }

  set pick(v: GitPickState | null) {
    this.active.pick = v
  }
}

/** 全局单例 —— 组件直接 import 使用 */
export const gitStore = new GitStore()
