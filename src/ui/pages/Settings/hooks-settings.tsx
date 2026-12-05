/**
 * hooks-settings — Hook 插件设置页：清单列表 + 编辑器。
 *
 * 数据流（与 MCP 页同构）：**清单与脚本正文都由 Rust 持有**（`app_settings.hooks` +
 * `<data_dir>/hooks/*.ts`），本页不写 `SettingsStore`；所有写操作走 `hooksRepo`，成功后重新拉一次列表。
 *
 * 与 MCP 的一处关键差别：**没有 reload，也没有状态事件**。引擎侧的清单缓存以「保存时 bump 的
 * epoch + TTL」失效，脚本按 mtime 失效，所以「保存完下一次请求就生效」是天然的 ——
 * 别照着 MCP 的 reload 思路补一个空接口。
 */
import { useCallback, useEffect, useState } from 'react'
import { observer } from 'mobx-react-lite'
import { hooksRepo } from '@/infrastructure/hooks/repo'
import {
  HOOK_ENTRIES,
  type HookLimits,
  type HookListEntry,
  type HookPointInfo,
  type HooksListResult,
} from '@/domain/hooks'
import HookEditModal from './hook-edit-modal'
import { MessageBox } from '@/ui/components/shared/MessageBox'
import { showToast } from '@/ui/components/shared/Toast'
import Toggle from '@/ui/components/shared/Toggle'
import AddSvg from '@/ui/components/icons/AddSvg'
import EditSvg from '@/ui/components/icons/EditSvg'
import DeleteSvg from '@/ui/components/icons/DeleteSvg'
import AlertSvg from '@/ui/components/icons/AlertSvg'
import FolderSvg from '@/ui/components/icons/FolderSvg'
import ToolSvg from '@/ui/components/icons/ToolSvg'
import RefreshSvg from '@/ui/components/icons/RefreshSvg'
import { t, tpl } from '@/ui/i18n'
import './hooks-settings.scss'

/** 超时上下界的兜底（后端会随列表下发 `limits`，这里只在拉取失败时用得上） */
const FALLBACK_LIMITS: HookLimits = {
  minTimeoutMs: 10,
  maxTimeoutMs: 2000,
  defaultTimeoutMs: 200,
}

/**
 * 挂载点兜底：真实值由 `cmd_hooks_list` 下发（含入口函数名）。
 * ⚠️ 只在列表拉取失败时用得上；入口名必须与 Rust `config::entry_function` 一致。
 */
const FALLBACK_HOOKS: HookPointInfo[] = Object.entries(HOOK_ENTRIES).map(([hook, entry]) => ({
  hook,
  entry,
}))

function HooksSettings() {
  const [data, setData] = useState<HooksListResult | null>(null)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)
  /** 正在编辑的插件（`null` = 弹窗关闭；`{ mode:'add' }` = 新建） */
  const [editor, setEditor] = useState<
    { mode: 'add' } | { mode: 'edit'; entry: HookListEntry } | null
  >(null)
  const [busyId, setBusyId] = useState<string | null>(null)

  const available = hooksRepo.isAvailable()

  const refresh = useCallback(async () => {
    if (!available) return
    setLoading(true)
    try {
      setData(await hooksRepo.list())
      setError(null)
    } catch (e: any) {
      setError(e?.message ?? String(e))
    } finally {
      setLoading(false)
    }
  }, [available])

  useEffect(() => {
    void refresh()
  }, [refresh])

  /** 写操作 + 刷新：失败把原因摆到页面上（不吞），返回是否成功 */
  async function run(id: string | null, action: () => Promise<unknown>): Promise<boolean> {
    setBusyId(id)
    try {
      await action()
      await refresh()
      return true
    } catch (e: any) {
      setError(e?.message ?? String(e))
      showToast(t('操作失败：') + (e?.message ?? String(e)))
      return false
    } finally {
      setBusyId(null)
    }
  }

  async function handleRemove(entry: HookListEntry) {
    const confirmed = await MessageBox.propt(
      t('删除 Hook 插件'),
      tpl('确定删除「$__name__」？脚本文件会被移入回收站，之后不会再参与任何请求。', {
        name: entry.name || entry.id,
      }),
      { confirmText: t('删除'), cancelText: t('取消'), danger: true },
    )
    if (!confirmed) return
    const ok = await run(entry.id, () => hooksRepo.remove(entry.id))
    if (ok) showToast(t('已删除'))
  }

  async function handleToggle(entry: HookListEntry) {
    await run(entry.id, () => hooksRepo.setEnabled(entry.id, !entry.enabled))
  }

  /**
   * 一个插件 = 一张卡片：**左边名称 + 介绍，右边开关与动作**。
   *
   * 挂载点 / 出错策略 / 超时都不上卡片（用户明确要求）：它们是「怎么跑」的实现细节，
   * 列表只回答「装了哪些、跑没跑、它干什么」—— 前两条由分组 + 右侧开关回答，
   * 第三条就靠这一句介绍。要看细节就点开编辑器。
   */
  function renderCard(entry: HookListEntry) {
    const busy = busyId === entry.id
    const name = entry.name || entry.id
    return (
      <div
        className={`hooks-card${entry.enabled ? '' : ' is-off'}${busy ? ' is-busy' : ''}`}
        key={entry.id}
        aria-busy={busy}>
        <div className="hooks-card-text">
          <span className="hooks-name" title={name}>
            {name}
          </span>
          {/* 没填介绍时整行不渲染：留一行空白只会让卡片变高、信息量不变 */}
          {entry.description !== '' && <p className="hooks-desc">{entry.description}</p>}

          {entry.invalidReason && (
            <div className="hooks-card-warn" title={entry.invalidReason}>
              <AlertSvg />
              <span>
                {tpl('配置不合法，引擎会跳过它：$__reason__', { reason: entry.invalidReason })}
              </span>
            </div>
          )}
          {!entry.scriptExists && (
            <div className="hooks-card-warn">
              <AlertSvg />
              <span>{t('脚本文件还不存在，保存一次编辑器即可创建。')}</span>
            </div>
          )}
        </div>

        {/* 右侧：动作在左、开关在最右 —— 一列卡片的开关能对齐成一条竖线，扫一眼就知道谁跑着 */}
        <div className="hooks-card-side">
          <div className="hooks-card-actions">
            <button
              className="icon-btn"
              title={t('编辑')}
              aria-label={t('编辑')}
              disabled={busy}
              onClick={() => setEditor({ mode: 'edit', entry })}>
              <EditSvg />
            </button>
            <button
              className="icon-btn"
              title={t('删除')}
              aria-label={t('删除')}
              disabled={busy}
              onClick={() => void handleRemove(entry)}>
              <DeleteSvg />
            </button>
          </div>
          <Toggle
            size="sm"
            checked={entry.enabled}
            disabled={busy}
            ariaLabel={tpl('启用 $__name__', { name })}
            title={t('启用 / 停用')}
            onChange={() => void handleToggle(entry)}
          />
        </div>
      </div>
    )
  }

  const hooks = data?.hooks ?? []
  const limits = data?.limits ?? FALLBACK_LIMITS
  const knownHooks = data?.knownHooks?.length ? data.knownHooks : FALLBACK_HOOKS
  const enabledCount = hooks.filter((item) => item.enabled).length

  /**
   * 按「跑没跑」分组：这是本页唯一需要一眼分辨的状态，
   * 排在一条列表里靠透明度区分（旧做法）在插件变多后根本看不出来。
   */
  const groups = [
    { key: 'on', label: t('已启用'), items: hooks.filter((item) => item.enabled) },
    { key: 'off', label: t('未启用'), items: hooks.filter((item) => !item.enabled) },
  ].filter((group) => group.items.length > 0)
  if (!available) {
    return (
      <div className="hooks-settings">
        <div className="hooks-empty">{t('当前环境不支持 Hook 插件（非桌面应用）')}</div>
      </div>
    )
  }

  return (
    <div className="hooks-settings">
      <div className="hooks-header">
        <div className="hooks-header-text">
          <h3>
            {t('Hook 插件')}
            {hooks.length > 0 && (
              <span className="hooks-header-count">
                {tpl('$__enabled__ / $__total__ 个已启用', {
                  enabled: enabledCount,
                  total: hooks.length,
                })}
              </span>
            )}
          </h3>
          <p className="hooks-hint">
            {t('用 JS 脚本扩展引擎：在模型请求发出前加请求头、改写提示词 / 消息，或整体拦截。')}
          </p>
        </div>
        <div className="hooks-header-actions">
          <button
            className="btn-secondary"
            onClick={() => void refresh()}
            disabled={loading}
            title={t('刷新')}>
            <RefreshSvg />
            <span>{t('刷新')}</span>
          </button>
          <button className="btn-primary" onClick={() => setEditor({ mode: 'add' })}>
            <AddSvg />
            <span>{t('新建插件')}</span>
          </button>
        </div>
      </div>

      {error && (
        <div className="hooks-banner error" role="alert">
          <AlertSvg />
          <span className="hooks-banner-text">{error}</span>
          <button
            className="icon-btn"
            title={t('关闭')}
            aria-label={t('关闭')}
            onClick={() => setError(null)}>
            ✕
          </button>
        </div>
      )}

      {hooks.length === 0 ? (
        <div className="hooks-empty-state">
          <span className="hooks-empty-icon" aria-hidden="true">
            <ToolSvg />
          </span>
          <p className="hooks-empty-title">{t('还没有 Hook 插件')}</p>
          <p className="hooks-empty-desc">
            {t('插件在每一次模型请求前运行，可以注入请求头、改写消息，或直接拦下这次请求。')}
          </p>
          <button className="btn-secondary" onClick={() => setEditor({ mode: 'add' })}>
            <AddSvg />
            <span>{t('新建插件')}</span>
          </button>
          <p className="hooks-empty-hint">
            {t('脚本没有文件 / 网络 / 定时器能力；它的返回值只会影响本次请求，绝不写回会话历史。')}
          </p>
        </div>
      ) : (
        groups.map((group) => (
          <section className={`hooks-group is-${group.key}`} key={group.key}>
            <div className="hooks-group-head">
              <span className="hooks-group-dot" aria-hidden="true" />
              <span className="hooks-group-label">{group.label}</span>
              <span className="hooks-group-count">{group.items.length}</span>
            </div>
            <div className="hooks-list">{group.items.map(renderCard)}</div>
          </section>
        ))
      )}

      {data?.dir && (
        <p className="hooks-dir">
          <FolderSvg />
          <span>{tpl('插件目录：$__dir__', { dir: data.dir })}</span>
        </p>
      )}

      <HookEditModal
        visible={editor !== null}
        entry={editor?.mode === 'edit' ? editor.entry : null}
        limits={limits}
        knownHooks={knownHooks}
        dir={data?.dir ?? ''}
        onClose={() => setEditor(null)}
        onSaved={() => {
          setEditor(null)
          void refresh()
        }}
      />
    </div>
  )
}

export default observer(HooksSettings)
