// @vitest-environment node
/**
 * git 状态按**工作目录**隔离：多个工作目录不再共用同一份 busy / 快照 / 错误 / 草稿。
 *
 * 用户反馈：A 目录里正在提交（busy），切到 B 目录也显示「执行中」；A 的异步结果落地时
 * 还会写进正在看的 B。这里从 store 门面与 service 编排两侧守住：
 * 1. busy / 草稿 / 错误 / 快照各目录各一份（门面读写转给当前目录的桶）；
 * 2. A 的在途操作在切到 B 后只落 A 的桶，且 B 仍能发起自己的写操作（不再被 A 的 busy 挡住）；
 * 3. 状态刷新 / 取消同步的 taskId 对账按目录各自进行，A 的刷新不会被 B 的刷新停掉；
 * 4. 切回看过的目录：先拿回缓存（草稿 / 输出 / 错误），再由 `syncWorkspace` 在后台对齐快照。
 *
 * 只 mock 到 IPC 边界：store 门面与 `run()` / `syncAction()` 的分支判断是真在跑。
 */
import { beforeEach, expect, it, vi } from 'vitest'
import { runInAction } from 'mobx'
import type {
  GitChangeEntry,
  GitRepoInfo,
  GitStatusSnapshot,
  GitSyncResult,
} from '@/domain/git'

const ipc = {
  branches: vi.fn(),
  checkRefFormat: vi.fn(),
  commit: vi.fn(),
  commitAmend: vi.fn(),
  commitDetail: vi.fn(),
  commitFileSides: vi.fn(),
  deleteBranch: vi.fn(),
  diffSides: vi.fn(),
  discard: vi.fn(),
  fetchRemote: vi.fn(),
  initRepo: vi.fn(),
  isGitEnvAvailable: vi.fn(() => true),
  log: vi.fn(),
  merge: vi.fn(),
  mergeAbort: vi.fn(),
  mergeState: vi.fn(),
  numstat: vi.fn(),
  pick: vi.fn(),
  pickAbort: vi.fn(),
  pickResume: vi.fn(),
  pickState: vi.fn(),
  pullRemote: vi.fn(),
  pushRemote: vi.fn(),
  remotes: vi.fn(),
  renameBranch: vi.fn(),
  repoInfo: vi.fn(),
  resetPreview: vi.fn(),
  resetSoft: vi.fn(),
  stage: vi.fn(),
  status: vi.fn(),
  stashApply: vi.fn(),
  stashDrop: vi.fn(),
  stashPush: vi.fn(),
  stashRestore: vi.fn(),
  stashes: vi.fn(),
  stopTask: vi.fn(),
  switchBranch: vi.fn(),
  testRemote: vi.fn(),
  undoLastCommit: vi.fn(),
  unstage: vi.fn(),
  unpublishedCount: vi.fn(),
}

vi.mock('@/infrastructure/git', () => ipc)
vi.mock('@/ui/components/shared/Toast', () => ({ showToast: vi.fn() }))
vi.mock('@/ui/components/shared/MessageBox', () => ({
  MessageBox: { propt: vi.fn(() => Promise.resolve(true)) },
}))
vi.mock('@/utils/telemetry', () => ({ track: vi.fn() }))
vi.mock('@/ui/i18n', () => ({
  t: (s: string) => s,
  tpl: (s: string) => s,
}))

const { showToast } = await import('@/ui/components/shared/Toast')
const { gitStore, MAX_CACHED_DIR_BUCKETS } = await import('@/ui/store/gitStore')
const {
  cancelSync,
  commit,
  fetchRemote,
  refreshStatus,
  setPanelOpen,
  stage,
  syncWorkspace,
} = await import('@/services/git-service')

function repo(dir: string): GitRepoInfo {
  return {
    root: dir,
    git_dir: `${dir}/.git`,
    bare: false,
    version: '2.51.2',
    caps: { porcelain_v2: true, switch: true, restore: true },
  }
}

function staged(path: string): GitChangeEntry {
  return { path, orig_path: null, x: 'M', y: '.', kind: 'ordinary' }
}

function snap(oid: string, entries: GitChangeEntry[] = []): GitStatusSnapshot {
  return {
    head: { oid, branch: 'main', upstream: null, ahead: 0, behind: 0 },
    entries,
    truncated: false,
  }
}

function deferred<T>() {
  let resolve!: (value: T) => void
  let reject!: (reason: unknown) => void
  const promise = new Promise<T>((res, rej) => {
    resolve = res
    reject = rej
  })
  return { promise, resolve, reject }
}

/** 直接给某个目录的桶种一份「已是仓库」的状态（跳过 probe） */
function seed(dir: string, snapshot: GitStatusSnapshot): void {
  runInAction(() => {
    gitStore.dir = dir
    gitStore.probed = true
    gitStore.repo = repo(dir)
    gitStore.snapshot = snapshot
    gitStore.error = null
    gitStore.errorBox = null
    gitStore.busy = null
  })
}

beforeEach(() => {
  for (const fn of Object.values(ipc)) fn.mockReset()
  ipc.isGitEnvAvailable.mockReturnValue(true)
  ipc.branches.mockResolvedValue([])
  ipc.remotes.mockResolvedValue([])
  ipc.numstat.mockResolvedValue({ staged: [], worktree: [] })
  ipc.unpublishedCount.mockResolvedValue(0)
  ipc.stopTask.mockReset()
  runInAction(() => {
    gitStore.open = false
  })
})

it('busy / 草稿 / 错误 / 快照按目录各存一份（切回来还在）', () => {
  seed('/iso/1/a', snap('a1'))
  runInAction(() => {
    gitStore.busy = 'commit'
    gitStore.commitDraft = 'A 的提交信息'
    gitStore.error = 'A 的错'
    gitStore.errorBox = { op: 'commit', text: 'A 的错' }
  })

  runInAction(() => {
    gitStore.dir = '/iso/1/b'
  })
  expect(gitStore.busy).toBeNull()
  expect(gitStore.commitDraft).toBe('')
  expect(gitStore.error).toBeNull()
  expect(gitStore.errorBox).toBeNull()
  expect(gitStore.snapshot).toBeNull()
  expect(gitStore.repo).toBeNull()

  runInAction(() => {
    gitStore.probed = true
    gitStore.repo = repo('/iso/1/b')
    gitStore.snapshot = snap('b1')
    gitStore.commitDraft = 'B 的提交信息'
  })

  runInAction(() => {
    gitStore.dir = '/iso/1/a'
  })
  expect(gitStore.busy).toBe('commit')
  expect(gitStore.commitDraft).toBe('A 的提交信息')
  expect(gitStore.error).toBe('A 的错')
  expect(gitStore.errorBox).toEqual({ op: 'commit', text: 'A 的错' })
  expect(gitStore.snapshot?.head.oid).toBe('a1')

  runInAction(() => {
    gitStore.dir = '/iso/1/b'
  })
  expect(gitStore.snapshot?.head.oid).toBe('b1')
  expect(gitStore.commitDraft).toBe('B 的提交信息')
  expect(gitStore.busy).toBeNull()
})

it('A 的提交在途时切到 B：B 不显示执行中、能照常暂存；提交结果只落 A', async () => {
  seed('/iso/2/a', snap('a1', [staged('a.txt')]))
  seed('/iso/2/b', snap('b1'))
  runInAction(() => {
    gitStore.dir = '/iso/2/a'
    gitStore.commitDraft = '提交 A'
  })

  const pendingCommit = deferred<{ summary: string; stderr: string }>()
  ipc.commit.mockReturnValueOnce(pendingCommit.promise)

  const committing = commit('提交 A')
  expect(gitStore.busy).toBe('commit')
  expect(ipc.commit).toHaveBeenCalledWith('/iso/2/a', '提交 A')

  // 切到 B：看不到 A 的 busy，看到的是 B 自己的快照
  runInAction(() => {
    gitStore.dir = '/iso/2/b'
    gitStore.commitDraft = 'B 草稿'
  })
  expect(gitStore.busy).toBeNull()
  expect(gitStore.snapshot?.head.oid).toBe('b1')

  // B 自己照常写（旧实现里全局 busy 会把这次直接拒掉）
  ipc.stage.mockResolvedValueOnce(snap('b2', [staged('b.txt')]))
  expect(await stage(['b.txt'])).toBe(true)
  expect(gitStore.snapshot?.head.oid).toBe('b2')
  expect(gitStore.busy).toBeNull()

  // A 的提交完成：状态回读发往 A，不覆盖正在看的 B
  const afterA = snap('a2')
  ipc.status.mockImplementation(async (dir: string) =>
    dir === '/iso/2/a' ? afterA : snap('x'),
  )
  pendingCommit.resolve({ summary: 'ok', stderr: '' })
  expect(await committing).toBe(true)
  expect(ipc.status).toHaveBeenCalledWith('/iso/2/a', expect.any(String))
  expect(gitStore.snapshot?.head.oid).toBe('b2')
  expect(gitStore.commitDraft).toBe('B 草稿')
  expect(gitStore.busy).toBeNull()

  // 切回 A：提交后的新快照与清空的草稿都在
  runInAction(() => {
    gitStore.dir = '/iso/2/a'
  })
  expect(gitStore.snapshot?.head.oid).toBe('a2')
  expect(gitStore.commitDraft).toBe('')
  expect(gitStore.busy).toBeNull()
})

it('状态刷新按目录各自对账：B 的刷新不会停掉 A 的刷新，结果各落各的桶', async () => {
  seed('/iso/3/a', snap('a1'))
  seed('/iso/3/b', snap('b1'))
  runInAction(() => {
    gitStore.dir = '/iso/3/a'
  })

  const pa = deferred<GitStatusSnapshot>()
  const pb = deferred<GitStatusSnapshot>()
  ipc.status.mockImplementation((dir: string) =>
    dir === '/iso/3/a' ? pa.promise : pb.promise,
  )

  const ra = refreshStatus()
  runInAction(() => {
    gitStore.dir = '/iso/3/b'
  })
  const rb = refreshStatus()

  // B 起刷新时不该把 A 那次 cancel 掉（旧实现是一个全局 statusTaskId）
  expect(ipc.stopTask).not.toHaveBeenCalled()

  const a2 = snap('a2')
  const b2 = snap('b2')
  pa.resolve(a2)
  pb.resolve(b2)
  await Promise.all([ra, rb])

  expect(gitStore.snapshot).toEqual(b2)
  runInAction(() => {
    gitStore.dir = '/iso/3/a'
  })
  expect(gitStore.snapshot).toEqual(a2)
})

it('syncWorkspace 切目录：缓存先摆上并后台对齐，各目录互不覆盖', async () => {
  seed('/iso/4/a', snap('a1'))
  runInAction(() => {
    gitStore.dir = '/iso/4/a'
    gitStore.errorBox = { op: 'commit', text: 'A 失败' }
    gitStore.commitDraft = 'A 草稿'
  })
  ipc.repoInfo.mockImplementation(async (dir: string) => repo(dir))
  ipc.status.mockImplementation(async (dir: string) =>
    dir === '/iso/4/a' ? snap('a9') : snap('b9'),
  )

  await syncWorkspace('/iso/4/b')
  expect(gitStore.dir).toBe('/iso/4/b')
  expect(gitStore.repo?.root).toBe('/iso/4/b')
  expect(gitStore.snapshot?.head.oid).toBe('b9')
  expect(gitStore.errorBox).toBeNull()
  expect(gitStore.commitDraft).toBe('')

  // 切回 A：缓存的草稿 / 错误还在，快照被 probe 对齐到最新
  await syncWorkspace('/iso/4/a')
  expect(gitStore.dir).toBe('/iso/4/a')
  expect(gitStore.commitDraft).toBe('A 草稿')
  expect(gitStore.errorBox).toEqual({ op: 'commit', text: 'A 失败' })
  expect(gitStore.snapshot?.head.oid).toBe('a9')
  expect(ipc.status).toHaveBeenCalledWith('/iso/4/a', expect.any(String))
})

it('cancelSync 只停当前目录的同步：A 的 fetch 不受影响', async () => {
  seed('/iso/5/a', snap('a1'))
  seed('/iso/5/b', snap('b1'))
  runInAction(() => {
    gitStore.dir = '/iso/5/a'
  })
  const fa = deferred<GitSyncResult>()
  const fb = deferred<GitSyncResult>()
  ipc.fetchRemote.mockImplementation((dir: string) =>
    dir === '/iso/5/a' ? fa.promise : fb.promise,
  )
  ipc.status.mockResolvedValue(snap('done'))

  const runA = fetchRemote('origin')
  runInAction(() => {
    gitStore.dir = '/iso/5/b'
  })
  const runB = fetchRemote('origin')

  expect(gitStore.busy).toBe('fetch')
  cancelSync()
  expect(ipc.stopTask).toHaveBeenCalledTimes(1)
  fb.reject(new Error('git 操作已取消'))
  expect(await runB).toBe(false)
  expect(gitStore.error).toBeNull()
  expect(gitStore.errorBox).toBeNull()
  expect(gitStore.busy).toBeNull()

  // A 那次还在跑：切回去看得到它自己的「执行中」
  runInAction(() => {
    gitStore.dir = '/iso/5/a'
  })
  expect(gitStore.busy).toBe('fetch')
  fa.resolve({ remote: 'origin', url: 'git@x:y', branch: 'main', output: 'Done' })
  expect(await runA).toBe(true)
  expect(gitStore.busy).toBeNull()
  expect(gitStore.syncOutput).toBe('Done')
})

it('后台目录的操作失败：错误落原目录并给 toast 提示，不写当前目录', async () => {
  seed('/iso/6/a', snap('a1', [staged('a.txt')]))
  seed('/iso/6/b', snap('b1'))
  runInAction(() => {
    gitStore.dir = '/iso/6/a'
  })
  const pending = deferred<{ summary: string; stderr: string }>()
  ipc.commit.mockReturnValueOnce(pending.promise)
  ipc.status.mockResolvedValue(snap('a2'))
  vi.mocked(showToast).mockClear()

  const committing = commit('A 提交')
  runInAction(() => {
    gitStore.dir = '/iso/6/b'
  })
  pending.reject(new Error('fatal: pre-commit hook failed'))
  expect(await committing).toBe(false)

  // B 自己的错误状态不被污染
  expect(gitStore.error).toBeNull()
  expect(gitStore.errorBox).toBeNull()
  // 不能完全静默：toast 报出目录与操作（i18n mock 原样返回 key）
  expect(showToast).toHaveBeenCalledWith(
    '$__dir__ 的 $__op__ 操作失败，切回该工作目录查看详情',
    expect.any(Number),
  )
  // 错误本体留在 A：切回去能看到持久弹窗
  runInAction(() => {
    gitStore.dir = '/iso/6/a'
  })
  expect(gitStore.errorBox).toEqual({
    op: 'commit',
    text: 'fatal: pre-commit hook failed',
  })
  expect(gitStore.error).toBe('fatal: pre-commit hook failed')
})

it('探测为「不是仓库」时清掉旧仓库派生缓存，草稿与错误弹窗保留', async () => {
  seed('/iso/7/a', snap('a1', [staged('a.txt')]))
  seed('/iso/7/b', snap('b1'))
  runInAction(() => {
    gitStore.dir = '/iso/7/a'
    gitStore.stats = { staged: [], worktree: [] }
    gitStore.remotes = [{ name: 'origin', url: 'git@x:y', push_url: null, kind: 'ssh' }]
    gitStore.unpublished = 2
    gitStore.pick = { kind: 'cherry-pick', oid: 'x' }
    gitStore.hookOutput = 'pre-commit output'
    gitStore.commitDraft = 'A 草稿'
    gitStore.errorBox = { op: 'commit', text: '旧错误' }
  })
  ipc.status.mockResolvedValue(snap('x'))
  ipc.repoInfo.mockImplementation(async (dir: string) =>
    dir === '/iso/7/a' ? null : repo(dir),
  )

  await syncWorkspace('/iso/7/b')
  await syncWorkspace('/iso/7/a')

  expect(gitStore.probed).toBe(true)
  expect(gitStore.repo).toBeNull()
  expect(gitStore.unavailable).toBe('当前工作目录不是 Git 仓库')
  expect(gitStore.snapshot).toBeNull()
  expect(gitStore.stats).toBeNull()
  expect(gitStore.remotes).toEqual([])
  expect(gitStore.unpublished).toBeNull()
  expect(gitStore.pick).toBeNull()
  expect(gitStore.hookOutput).toBeNull()
  // 用户数据不被探测结果清掉
  expect(gitStore.commitDraft).toBe('A 草稿')
  expect(gitStore.errorBox).toEqual({ op: 'commit', text: '旧错误' })
})

it('探测抛错时同样清掉旧快照 / 派生缓存（catch 分支不漏）', async () => {
  seed('/iso/8/a', snap('a1'))
  seed('/iso/8/b', snap('b1'))
  ipc.status.mockResolvedValue(snap('x'))
  let mode: 'repo' | 'throw' = 'repo'
  ipc.repoInfo.mockImplementation(async (dir: string) => {
    if (mode === 'throw') throw new Error('git 未检测到')
    return repo(dir)
  })

  await syncWorkspace('/iso/8/a')
  mode = 'throw'
  await syncWorkspace('/iso/8/b')
  await syncWorkspace('/iso/8/a')

  expect(gitStore.probed).toBe(true)
  expect(gitStore.repo).toBeNull()
  expect(gitStore.unavailable).toBe('git 未检测到')
  expect(gitStore.snapshot).toBeNull()
})

it('收起面板清掉所有目录桶的 unpublished（不只是当前目录）', () => {
  seed('/iso/9/a', snap('a1'))
  seed('/iso/9/b', snap('b1'))
  runInAction(() => {
    gitStore.dir = '/iso/9/a'
    gitStore.unpublished = 2
    gitStore.dir = '/iso/9/b'
    gitStore.unpublished = 3
  })

  setPanelOpen(false)

  runInAction(() => {
    gitStore.dir = '/iso/9/a'
  })
  expect(gitStore.unpublished).toBeNull()
  runInAction(() => {
    gitStore.dir = '/iso/9/b'
  })
  expect(gitStore.unpublished).toBeNull()
})

it('失活目录桶缓存有上限：超出的老目录释放派生缓存，草稿保留', () => {
  const last = MAX_CACHED_DIR_BUCKETS + 1
  for (let i = 0; i <= last; i++) {
    seed(`/iso/10/d${i}`, snap(`s${i}`))
    runInAction(() => {
      gitStore.commitDraft = `草稿 ${i}`
    })
  }

  // 最老的目录：仓库派生缓存已释放，切回去会重新探测；草稿仍在
  runInAction(() => {
    gitStore.dir = '/iso/10/d0'
  })
  expect(gitStore.probed).toBe(false)
  expect(gitStore.repo).toBeNull()
  expect(gitStore.snapshot).toBeNull()
  expect(gitStore.commitDraft).toBe('草稿 0')

  // 最近的目录缓存原样保留
  runInAction(() => {
    gitStore.dir = `/iso/10/d${last}`
  })
  expect(gitStore.probed).toBe(true)
  expect(gitStore.snapshot?.head.oid).toBe(`s${last}`)
  expect(gitStore.commitDraft).toBe(`草稿 ${last}`)
})

it('网络操作在途时再次发起：不覆盖在途任务 id，首次真失败不被当成已取消', async () => {
  seed('/iso/11/a', snap('a1'))
  runInAction(() => {
    gitStore.dir = '/iso/11/a'
  })
  ipc.status.mockResolvedValue(snap('a1'))
  const first = deferred<GitSyncResult>()
  ipc.fetchRemote.mockReturnValueOnce(first.promise)

  const running = fetchRemote('origin')
  expect(await fetchRemote('origin')).toBe(false)
  expect(ipc.fetchRemote).toHaveBeenCalledTimes(1)
  expect(ipc.stopTask).not.toHaveBeenCalled()

  first.reject(new Error('fatal: could not read from remote'))
  expect(await running).toBe(false)
  // 在途那次的 syncTaskId 没被覆盖 → stale() 为 false → 真失败照常落持久弹窗
  expect(gitStore.errorBox).toEqual({
    op: 'fetch',
    text: 'fatal: could not read from remote',
  })
})
