/**
 * GitEntry — 聊天页标题栏的「源代码管理」入口（按钮 + 变更数徽标 + 浮层面板）。
 *
 * 与 `TodoEntry` 同构（同一排图标：徽标语义、点外部关闭、Esc 关闭都照抄；后台服务入口 2026-12-15 已搬到
 * header 下方的视图 tab，见 §11.135），
 * 区别只在数据来源：这里的数据全部来自 git 自己（经 Rust），**不缓存**。
 *
 * 三条时机口径（P1 不做文件监听，见方案 §7 第 9 条）：
 * - **工作目录变化**（切会话 / 换目录）：探测 + 刷一次 —— 徽标在面板关着时也必须准；
 * - **打开面板**：刷一次；
 * - **窗口重新激活**：刷一次（面板关着也刷 —— 徽标要准；节流见 `refreshOnFocus`）。
 *
 * 入口的显隐：**只有已有仓库（目录里有 `.git`）才出现**。没 `.git` 的目录不常驻一个用不上的
 * 图标；没装 git 时 `repo` 也不会是 `Some`，同样不出现。用户在终端 / 由 AI 跑了 `git init` 之后，
 * `refreshOnFocus` / `notifyWorkspaceActivity` 会重新探测一次（节流见 `reprobeIfMissing`），
 * 切一下窗口或继续对话，入口就自己出现。
 */
import { useEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { observer } from 'mobx-react-lite'
import { runInAction } from 'mobx'
import { t, tpl } from '@/ui/i18n'
import GitSvg from '@/ui/components/icons/GitSvg'
import { chatState } from '@/ui/store/chatState'
import { sessionStore } from '@/ui/store/sessionStore'
import { gitStore } from '@/ui/store/gitStore'
import { badgeText, changedFileCount } from '@/domain/git'
import { usePopoverViewportFit } from '@/ui/components/shared/popoverFit'
import {
  refreshOnFocus,
  refreshRemotes,
  refreshStatus,
  setPanelOpen,
  syncWorkspace,
} from '@/services/git-service'
import GitPanel from './GitPanel'
import GitErrorModal from './GitErrorModal'
import './style.scss'

interface Props {
  /** 归属会话；`null` = 聊天页处于「新对话」→ 用全局选中的工作目录 */
  sessionId: string | null
  /** 变更行拖到输入框 / 右键引用：挂成对话附件（聊天页接到 `ChatInput.attachPaths`） */
  onAttachPaths: (paths: string[]) => void
}

export const GitEntry = observer(function GitEntry({
  sessionId,
  onAttachPaths,
}: Props) {
  const [open, setOpen] = useState(false)
  const wrapRef = useRef<HTMLDivElement>(null)
  /* 面板是 420px 定宽、`right: 0` 挂在工具栏图标上：窗口一窄左缘就跑出窗口，
     高度随变更数 / 输出块涨、窗口一矮下缘同样出界 —— 打开时夹进可视区（口径见 popoverFit.ts）。
     ⚠️ 两份样式**分开棘**：位移归气泡本体，高度上限归面板内部的 `.git-panel-scroll`。
     气泡本体若自己成了滚动容器，里面的分支 / 合并浮层（绝对定位，高度固定 320px）比面板高时
     就会把气泡撑出滚动条、还跟着面板一起滚（用户报回，见 §11.66）。 */
  const popover = usePopoverViewportFit(open)

  const dir = sessionId
    ? sessionStore.getSession(sessionId)?.workspace || null
    : chatState.value.selectedWorkspace || null

  // 目录一变就重新探测（`syncWorkspace` 对同一目录会直接返回）
  useEffect(() => {
    void syncWorkspace(dir)
  }, [dir])

  useEffect(() => {
    setPanelOpen(open)
    if (!open) return
    void refreshStatus()
    // 远程列表也刷一次：头部那颗「发布」按钮按「配没配远程」显隐，而用户很可能刚在终端里
    // `git remote add origin <地址>` —— 探测时那份是旧的，不刷就会少一颗按钮
    // （代价一次 `git remote -v`，只在开面板这一下）。
    void refreshRemotes()
  }, [open])

  useEffect(() => {
    const onFocus = (): void => {
      void refreshOnFocus()
    }
    window.addEventListener('focus', onFocus)
    return () => window.removeEventListener('focus', onFocus)
  }, [])

  /** 关窗处理器的最新引用（mousedown 监听只挂一次，闭包不能捕获旧状态） */
  const closeRef = useRef<() => void>(() => {
    setOpen(false)
  })
  closeRef.current = () => {
    setOpen(false)
  }

  // 点浮层外部关闭
  useEffect(() => {
    if (!open) return
    const onDown = (e: MouseEvent) => {
      const target = e.target as HTMLElement | null
      /* ⚠️ 面板自己开着遮罩（差异 / 日志 / 提交图 / 贮藏共用 `.git-diff-backdrop`，全局 Modal 用
         `.modal-overlay`）时，这一下**一律不算"点在外面"**：遮罩从自绘标题栏下方开始（要留出拖窗口 /
         点窗口按钮），所以「点最大化」「双击标题栏」都落在面板外面 —— 只按 target 判会把面板连同弹窗
         一起收掉（用户报回：看着差异把窗口全屏，弹窗被关掉）。 */
      if (document.querySelector('.modal-overlay, .git-diff-backdrop')) return
      if (!wrapRef.current?.contains(target)) closeRef.current()
    }
    document.addEventListener('mousedown', onDown)
    return () => document.removeEventListener('mousedown', onDown)
  }, [open])

  // Esc 关闭 —— 提交框里按 Esc 只 blur（正在写提交信息时误按不该把面板连同草稿一起关掉；
  // 草稿本身存在 store 里不会丢，但突然收起的浮层一样恼人）
  useEffect(() => {
    if (!open) return
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return
      // 有弹窗（如错误弹窗）时 Esc 只属于它，不能顺带把面板也关了
      if (document.querySelector('.modal-overlay')) return
      const active = document.activeElement as HTMLElement | null
      if (active?.tagName === 'TEXTAREA' || active?.tagName === 'INPUT') {
        active.blur()
        return
      }
      closeRef.current()
    }
    document.addEventListener('keydown', onKey)
    return () => document.removeEventListener('keydown', onKey)
  }, [open])

  // 入口只在**已有仓库**时出现（工作目录里有 `.git`）：没 .git 的目录不该常驻一个用不上的图标。
  // 没装 git 时 `repo` 同样不可能是 `Some` → 一起隐掉（不提示、不占位）。
  if (!gitStore.probed || !gitStore.dir || !gitStore.repo) return null

  const repo = gitStore.repo
  const count = repo ? changedFileCount(gitStore.snapshot) : 0
  /**
   * 有操作在跑（提交 / 合并 / 推送…）：图标呼吸一下，作为「它还在动」的恒定信号。
   * 面板开着也保留 —— 推送这类长操作用户会顺手把气泡收起来等，两种状态下同一个信号
   * 才不会有「一关就没动静」的空档。
   */
  const running = gitStore.busy !== null
  const title = !repo
    ? t('源代码管理')
    : repo.bare
      ? t('裸仓库（没有工作区文件）')
      : count > 0
        ? tpl('源代码管理 · $__count__ 个文件有更改', { count })
        : t('源代码管理')

  return (
    <div className="git-entry" ref={wrapRef}>
      <button
        type="button"
        className={`toolbar-icon-btn git-entry-btn ${open ? 'active' : ''}${running ? ' is-busy' : ''}`}
        onClick={() => setOpen((v) => !v)}
        title={title}
        aria-busy={running || undefined}>
        <GitSvg />
        {count > 0 && <span className="git-badge">{badgeText(count)}</span>}
      </button>
      {open && (
        <div className="git-popover" ref={popover.ref} style={popover.frameStyle}>
          {/* `key` = 当前工作目录：切目录时整块面板重挂 —— 选中集 / 当前 tab / 开着的小浮层
              （分支 / 合并 / 贮藏 / 差异…）都是按目录的口径，不能从上一个仓库带过来；
              提交草稿这类该留的已经存在 store 的目录桶里，重挂不受影响 */}
          <GitPanel
            key={gitStore.dir ?? ''}
            onClose={() => setOpen(false)}
            onAttachPaths={onAttachPaths}
            bodyStyle={popover.bodyStyle}
          />
        </div>
      )}
      {/* 错误弹窗挂在**面板外**：面板收起来 / 网络操作失败得更晚时，报错仍然看得到。
          portal 到 body：标题栏这层有 overflow 与层叠上下文，不腾出去 fixed 遮罩会被裁掉 */}
      {gitStore.errorBox &&
        createPortal(
          <GitErrorModal
            op={gitStore.errorBox.op}
            text={gitStore.errorBox.text}
            onClose={() =>
              runInAction(() => {
                gitStore.errorBox = null
              })
            }
          />,
          document.body,
        )}
    </div>
  )
})

export default GitEntry
