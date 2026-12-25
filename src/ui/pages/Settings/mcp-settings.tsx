/**
 * mcp-settings — MCP 服务器设置页：**卡片网格** + 编辑弹窗 + JSON 导入。
 *
 * 数据流（与其它设置页不同，值得说明）：
 * - **配置与运行态都由 Rust 持有**（`app_settings.mcpServers` + `McpManager` 快照），
 *   本页不写 `SettingsStore`，所有写操作都走 `mcpRepo`（`cmd_mcp_*`），成功后重新拉一次列表；
 * - 实时状态来自 `mcp:status` 事件（`services/mcp.ts` 已挂监听 → `mcpStore.applyStatuses`），
 *   因此「连接中 → 已连接」「断线 → 重连中」不需要手动刷新。
 *
 * 布局（2026-12 改版，参照「MCP 配置中心」卡片网格）：
 * - 一张卡片 = 一台服务器（图标 / 状态胶囊 / 名称 / 命令或 URL / 失败摘要 / 工具数 / 启停开关）；
 * - **点卡片打开编辑弹窗**：诊断、工具清单（勾选 + 改名）、重连、删除都在弹窗里；
 * - 列表里**不再有展开详情面板** —— 卡片网格里展开会让某张卡片突然撑高、邻列对不齐。
 *
 * 为什么「禁用」和「不启用」是两件事：`enabled=false` 与 `approval=deny` 都不建连，
 * 但前者是「暂时关掉」（本页卡片底部的开关，走 `cmd_mcp_set_enabled`）、
 * 后者是「永不执行」—— 后者连工具都不下发（模型看不到）。
 */
import { useEffect, useState } from 'react'
import { observer } from 'mobx-react-lite'
import { mcpStore } from '@/ui/store/mcpStore'
import { mcpRepo } from '@/infrastructure/mcp/repo'
import { stateTone, type McpServerConfig } from '@/domain/mcp'
import McpEditModal from './mcp-edit-modal'
import Modal from '@/ui/components/shared/Modal'
import Toggle from '@/ui/components/shared/Toggle'
import { showToast } from '@/ui/components/shared/Toast'
import AlertSvg from '@/ui/components/icons/AlertSvg'
import AddSvg from '@/ui/components/icons/AddSvg'
import CloseSvg from '@/ui/components/icons/CloseSvg'
import McpSvg from '@/ui/components/icons/McpSvg'
import {
  capsuleLabel,
  commandLine,
  isPendingState,
  toolCountText,
} from './mcp-display'
import { t, tpl } from '@/ui/i18n'
import './mcp-settings.scss'

function McpSettings() {
  const [modal, setModal] = useState<
    { mode: 'add' } | { mode: 'edit'; config: McpServerConfig } | null
  >(null)
  const [importOpen, setImportOpen] = useState(false)
  const [importText, setImportText] = useState('')
  const [importing, setImporting] = useState(false)
  /** 正在启停的服务器（开关禁用，防连点） */
  const [busyId, setBusyId] = useState<string | null>(null)

  // 页面打开拉一次（事件只推「变化」，首次的快照得自己取）
  useEffect(() => {
    void mcpStore.refresh()
  }, [])

  /** 卡片底部的启停：专用命令（只改 enabled，不整条覆盖配置） */
  async function handleToggle(config: McpServerConfig, next: boolean) {
    setBusyId(config.id)
    try {
      await mcpRepo.setEnabled(config.id, next)
      await mcpStore.refresh()
    } catch (e: any) {
      mcpStore.error = e?.message ?? String(e)
      showToast(t('操作失败：') + (e?.message ?? String(e)))
    } finally {
      setBusyId(null)
    }
  }

  async function handleImport() {
    if (!importText.trim()) return
    setImporting(true)
    try {
      const result = await mcpRepo.importJson(importText)
      await mcpStore.refresh()
      const skipped = result.skipped.length
      showToast(
        skipped === 0
          ? tpl('导入成功：$__count__ 个服务器', { count: result.imported.length })
          : tpl('导入成功：$__count__ 个服务器（跳过 $__skipped__ 个）', {
              count: result.imported.length,
              skipped,
            }),
      )
      if (skipped > 0) {
        // 跳过原因逐条摆出来（前端不猜原因，一律用 Rust 给的文案）
        for (const item of result.skipped) {
          showToast(`${item.name}：${item.reason}`)
        }
      }
      setImportOpen(false)
      setImportText('')
    } catch (e: any) {
      showToast(tpl('导入失败：$__reason__', { reason: e?.message ?? String(e) }))
    } finally {
      setImporting(false)
    }
  }

  // 头部计数：一眼看出「几台连上了」，不必逐张读卡片
  const readyCount = mcpStore.configs.filter(
    (config) => mcpStore.statusOf(config.id)?.state === 'ready',
  ).length

  if (!mcpStore.available) {
    return (
      <div className="mcp-settings">
        <div className="mcp-empty">{t('当前环境不支持 MCP（非桌面应用）')}</div>
      </div>
    )
  }

  return (
    <div className="mcp-settings">
      <div className="mcp-header">
        <div className="mcp-header-text">
          <h3>
            {t('MCP 服务器')}
            {mcpStore.configs.length > 0 && (
              <span className="mcp-header-count">
                {tpl('$__ready__ / $__total__ 台已连接', {
                  ready: readyCount,
                  total: mcpStore.configs.length,
                })}
              </span>
            )}
          </h3>
          <p className="mcp-hint">
            {t('接入外部 MCP 服务器，把它们的工具交给模型调用。')}
          </p>
        </div>
        <div className="mcp-header-actions">
          <button className="btn-secondary" onClick={() => setImportOpen(true)}>
            {t('从 JSON 导入')}
          </button>
          <button className="btn-primary" onClick={() => setModal({ mode: 'add' })}>
            <AddSvg />
            {t('添加服务器')}
          </button>
        </div>
      </div>

      {mcpStore.error && (
        <div className="mcp-banner error" role="alert">
          <AlertSvg />
          <span className="mcp-banner-text">{mcpStore.error}</span>
          <button
            className="icon-btn"
            title={t('关闭')}
            aria-label={t('关闭')}
            onClick={() => {
              mcpStore.error = ''
            }}>
            <CloseSvg />
          </button>
        </div>
      )}

      {mcpStore.conflicts.length > 0 && (
        <div className="mcp-banner warning" role="alert">
          <AlertSvg />
          <div className="mcp-banner-text">
            <span>
              {tpl('$__count__ 个 MCP 工具因同名未下发', {
                count: mcpStore.conflicts.length,
              })}
            </span>
            <ul className="mcp-conflict-list">
              {mcpStore.conflicts.map((item) => (
                <li key={item.name}>
                  <code>{item.name}</code>
                  <span>
                    {item.kind === 'builtin'
                      ? t('与内置工具重名')
                      : tpl('多台服务器同名：$__servers__', {
                          servers: item.servers.join(' / '),
                        })}
                  </span>
                </li>
              ))}
            </ul>
          </div>
        </div>
      )}

      {mcpStore.configs.length === 0 ? (
        <div className="mcp-empty">
          <span className="mcp-empty-icon" aria-hidden="true">
            <McpSvg />
          </span>
          <p className="mcp-empty-title">{t('还没有 MCP 服务器')}</p>
          <p className="mcp-empty-desc">
            {t('添加一个本地进程或远端地址，它的工具就会出现在模型的工具列表里。')}
          </p>
          <button className="btn-primary" onClick={() => setModal({ mode: 'add' })}>
            <AddSvg />
            {t('添加服务器')}
          </button>
          <p className="mcp-empty-hint">
            {t('MCP 服务器以你的身份运行，不受本应用的沙盒约束；只添加你信任的来源。')}
          </p>
        </div>
      ) : (
        <div className="mcp-grid">
          {mcpStore.configs.map((config) => {
            const status = mcpStore.statusOf(config.id)
            const tone = stateTone(
              status?.state ?? (config.enabled ? 'connecting' : 'disabled'),
            )
            const busy = busyId === config.id
            return (
              <div
                className={`mcp-card${busy ? ' is-busy' : ''}${
                  config.enabled ? '' : ' is-off'
                }`}
                key={config.id}
                aria-busy={busy}>
                {/* 卡片主体是一个真按钮：键盘可达，也不与底部开关（label+input）嵌套 */}
                <button
                  type="button"
                  className="mcp-card-open"
                  onClick={() => setModal({ mode: 'edit', config })}>
                  <span className="mcp-card-head">
                    <span className="mcp-card-icon" aria-hidden="true">
                      <McpSvg />
                    </span>
                    {config.enabled ? (
                      <span
                        className={`mcp-capsule tone-${tone}${
                          isPendingState(status) ? ' is-pending' : ''
                        }`}>
                        <span className="mcp-dot" aria-hidden="true" />
                        {capsuleLabel(status)}
                      </span>
                    ) : (
                      <span className="mcp-capsule tone-muted">
                        <span className="mcp-dot" aria-hidden="true" />
                        {t('未启用')}
                      </span>
                    )}
                  </span>
                  <span className="mcp-card-name">{config.name}</span>
                  <span className="mcp-card-meta">
                    <span className="mcp-badge">
                      {config.transport === 'http' ? 'HTTP' : 'stdio'}
                    </span>
                    <code className="mcp-card-target" title={commandLine(config)}>
                      {commandLine(config)}
                    </code>
                  </span>
                  {status?.lastError && (
                    <span className="mcp-card-error" title={status.lastError}>
                      {status.lastError}
                    </span>
                  )}
                </button>
                <div className="mcp-card-footer">
                  <span className="mcp-card-tools">{toolCountText(config, status)}</span>
                  <Toggle
                    checked={config.enabled}
                    onChange={(next) => void handleToggle(config, next)}
                    disabled={busy}
                    size="sm"
                    ariaLabel={t('启用 / 停用')}
                    title={config.enabled ? t('停用') : t('启用')}
                  />
                </div>
              </div>
            )
          })}
        </div>
      )}

      <McpEditModal
        visible={modal !== null}
        initialConfig={modal?.mode === 'edit' ? modal.config : undefined}
        onClose={() => setModal(null)}
        onSaved={() => {
          setModal(null)
          void mcpStore.refresh()
        }}
      />

      <Modal
        visible={importOpen}
        title={t('从 JSON 导入')}
        width={640}
        onClose={() => setImportOpen(false)}
        footer={
          <>
            <button className="btn-secondary" onClick={() => setImportOpen(false)}>
              {t('取消')}
            </button>
            <button
              className="btn-primary"
              disabled={importing || !importText.trim()}
              onClick={() => void handleImport()}>
              {t('导入')}
            </button>
          </>
        }>
        <div className="mcp-import-form">
          <p>{t('粘贴 mcpServers 配置')}</p>
          <textarea
            value={importText}
            spellCheck={false}
            placeholder={'{\n  "mcpServers": {\n    "fs": { "command": "npx", "args": ["-y", "@modelcontextprotocol/server-filesystem", "."] }\n  }\n}'}
            onChange={(e) => setImportText(e.target.value)}
          />
          <p className="mcp-import-hint">
            {t('同名的服务器会被跳过，不会覆盖已有配置。')}
          </p>
        </div>
      </Modal>
    </div>
  )
}

export default observer(McpSettings)
