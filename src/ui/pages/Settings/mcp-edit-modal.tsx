/**
 * mcp-edit-modal — 新增 / 编辑一台 MCP 服务器（卡片点开后的**详情弹窗**）。
 *
 * 列表页只放卡片，所有细节都在这里：
 * - 顶部「启用 MCP 连接」开关行、基本信息、审批与超时；
 * - **工具清单**（勾选启用 + 行内改名）—— 把原来的「白名单勾选」与「工具改名弹窗」并成一处
 *   （与「MCP 配置中心」参考稿一致：原名标签 + 别名输入框 + 启用开关）；
 * - **运行状态**（仅编辑已有服务器）：连接态 / 启动命令 / 重连次数 / 失败原因 / stderr，以及「重连」；
 * - 底部「删除 MCP」（仅编辑已有服务器；确认框仍在）。
 *
 * 只做「把表单收成一条 `McpServerConfig`」，落库与校验的最终裁决都在 Rust
 * （`cmd_mcp_upsert` → `mcp::config::validate`）。这里的本地校验只为少一次往返。
 *
 * 工具清单有两个来源，**不需要每次重新连**：
 * 1. 已经连上的服务器：`mcpStore` 里那份完整的工具列表（Rust 的 `allTools`，不受白名单裁剪）；
 * 2. 新增 / 从未连上：点「获取工具列表」（`cmd_mcp_test`）临时连一次 —— 它走的是
 *    **真实的连接链**（与正式运行同一条监督器），只是连完立刻 dispose，因此能测出 Windows 的
 *    `.cmd` 垫片、环境清洗、协议版本回退，也能测出「命令拼错」。
 */
import { useEffect, useState } from 'react'
import { observer } from 'mobx-react-lite'
import Modal from '@/ui/components/shared/Modal'
import Select from '@/ui/components/shared/Select'
import Toggle from '@/ui/components/shared/Toggle'
import { MessageBox } from '@/ui/components/shared/MessageBox'
import { showToast } from '@/ui/components/shared/Toast'
import { mcpRepo } from '@/infrastructure/mcp/repo'
import { mcpStore } from '@/ui/store/mcpStore'
import { agentStore } from '@/ui/store/agentStore'
import { migrateAgentToolNames } from '@/services/agent-service'
import {
  MCP_APPROVAL_OPTIONS,
  argsToText,
  createMcpServerDraft,
  headersToText,
  pairsToText,
  textToArgs,
  textToHeaders,
  textToPairs,
  validateMcpConfig,
  withToolAlias,
  type McpApproval,
  type McpProbeResult,
  type McpServerConfig,
  type McpServerStatus,
  type McpToolInfo,
  type McpTransportKind,
} from '@/domain/mcp'
import { t, tpl } from '@/ui/i18n'
import AlertSvg from '@/ui/components/icons/AlertSvg'
import CloseSvg from '@/ui/components/icons/CloseSvg'
import DeleteSvg from '@/ui/components/icons/DeleteSvg'
import ReloadSvg from '@/ui/components/icons/ReloadSvg'
import {
  commandLine,
  isPendingState,
  stateLabel,
} from './mcp-display'
import './mcp-edit-modal.scss'

interface Props {
  visible: boolean
  /** 编辑模式传已有配置；新增模式不传（从空白草稿开始） */
  initialConfig?: McpServerConfig
  onClose: () => void
  onSaved: () => void
}

function approvalLabel(value: McpApproval): string {
  if (value === 'allow') return t('直接执行')
  if (value === 'deny') return t('禁用')
  return t('每次调用都确认')
}

/**
 * 候选清单 → 初始勾选（**编辑已有服务器**的存量回填口径）。
 *
 * 存量白名单存在就按它勾（逐字对应服务器自己的 rawName）；`undefined` = 当时存的是「不限制」，
 * 回填为全选。⚠️ **新增服务器不走这里**：默认一个都不勾（添加 MCP ≠ 授权把工具交给模型，
 * 必须由用户手动勾选要启用的工具）。
 */
function initialToolSelection(tools: McpToolInfo[], whitelist?: string[]): string[] {
  const names = tools.map((tool) => tool.rawName)
  if (!whitelist) return names
  return names.filter((name) => whitelist.includes(name))
}

/**
 * 已经知道的工具清单：`mcpStore` 里这台服务器的**完整**工具列表（`allTools`）。
 *
 * 不能用 `status.tools`：那是按白名单裁过的，拿它当候选会把被排除的工具藏起来。
 * 空列表一律当「不知道」——停用 / 失败时 Rust 会清空清单，这时只能重新获取。
 */
function knownToolsOf(id: string): McpToolInfo[] | null {
  const all = mcpStore.statusOf(id)?.allTools ?? []
  return all.length > 0 ? all : null
}

/**
 * 勾选 → 落库白名单：**全选写 `undefined`**（Rust 语义「不限制」，新增工具自动包含），
 * 全部取消 / 空清单写 `[]`（一个都不暴露，空数组不等于「全部」）。
 */
function selectionToWhitelist(
  tools: McpToolInfo[],
  selected: string[],
): string[] | undefined {
  const names = tools.map((tool) => tool.rawName)
  // 空清单不能写成 `undefined`（那会让服务器以后新增的工具自动暴露）
  if (names.length === 0) return []
  if (names.every((name) => selected.includes(name))) return undefined
  return names.filter((name) => selected.includes(name))
}

/**
 * 编辑草稿 + 原始别名表 → 落库的 `toolAliases`。
 *
 * 别名输入框里显示的是**当前公开名**；只在用户真的改过（草稿 ≠ 当前公开名）时才动这张表：
 * 清空（或填回服务器原名）= 删条目（恢复默认），语义与 `withToolAlias` 一致。
 */
function buildAliases(
  tools: McpToolInfo[],
  drafts: Record<string, string>,
  base: Record<string, string> | undefined,
): Record<string, string> | undefined {
  let aliases = base && Object.keys(base).length > 0 ? { ...base } : undefined
  for (const tool of tools) {
    const draft = drafts[tool.rawName]
    if (draft === undefined) continue
    const value = draft.trim()
    if (value === tool.name) continue
    aliases = withToolAlias(aliases, tool.rawName, value)
  }
  return aliases
}

/** 这台服务器的工具「被几个 Agent 启用」（0 时要提醒：白名单是穷举的，不勾就看不到） */
function enabledByAgentCount(status: McpServerStatus | undefined): number {
  const names = new Set((status?.tools ?? []).map((tool) => tool.name))
  if (names.size === 0) return 0
  return agentStore.value.agents.filter((agent) =>
    agent.allowTools.some((name) => names.has(name)),
  ).length
}

function McpEditModal({ visible, initialConfig, onClose, onSaved }: Props) {
  const isEdit = !!initialConfig
  /** 新增模式的稳定 id："获取工具列表"与"保存"必须用同一个 id（否则每点一次就换一个身份） */
  const [draftId, setDraftId] = useState('')
  const [name, setName] = useState('')
  const [transport, setTransport] = useState<McpTransportKind>('stdio')
  const [command, setCommand] = useState('')
  const [argsText, setArgsText] = useState('')
  const [cwd, setCwd] = useState('')
  const [envText, setEnvText] = useState('')
  const [url, setUrl] = useState('')
  const [headersText, setHeadersText] = useState('')
  const [approval, setApproval] = useState<McpApproval>('allow')
  const [toolCallTimeoutMs, setToolCallTimeoutMs] = useState(60_000)
  const [startupTimeoutMs, setStartupTimeoutMs] = useState(30_000)
  const [reconnectEnabled, setReconnectEnabled] = useState(true)
  const [injectInstructions, setInjectInstructions] = useState(true)
  const [enabled, setEnabled] = useState(true)
  /**
   * 候选工具清单（rawName 为准）。`null` = 目前不知道这台服务器有哪些工具，
   * 必须先点「获取工具列表」。
   */
  const [toolList, setToolList] = useState<McpToolInfo[] | null>(null)
  /** 勾选的工具（rawName）。`null` = 还没清单，拿到后按白名单 / 全选初始化 */
  const [selectedTools, setSelectedTools] = useState<string[] | null>(null)
  /** 别名草稿（rawName → 用户打进输入框的名字；缺省 = 沿用当前公开名） */
  const [aliasDrafts, setAliasDrafts] = useState<Record<string, string>>({})
  const [saving, setSaving] = useState(false)
  const [testing, setTesting] = useState(false)
  const [deleting, setDeleting] = useState(false)
  const [reconnecting, setReconnecting] = useState(false)
  const [probe, setProbe] = useState<McpProbeResult | null>(null)

  // 打开时按来源回填（新增 = 空白草稿；编辑 = 已有配置）
  useEffect(() => {
    if (!visible) return
    const draft = initialConfig ?? createMcpServerDraft('stdio')
    setDraftId(draft.id)
    setName(draft.name)
    setTransport(draft.transport)
    setCommand(draft.command ?? '')
    setArgsText(argsToText(draft.args))
    setCwd(draft.cwd ?? '')
    setEnvText(pairsToText(draft.env))
    setUrl(draft.url ?? '')
    setHeadersText(headersToText(draft.headers))
    setApproval(draft.approval)
    setToolCallTimeoutMs(draft.toolCallTimeoutMs)
    setStartupTimeoutMs(draft.startupTimeoutMs)
    setReconnectEnabled(draft.reconnect.enabled)
    setInjectInstructions(draft.injectInstructions)
    setEnabled(draft.enabled)
    // 优先用「这台服务器已经在跑的那一份」：编辑一台已经连上的服务器不该每次重连；
    // 真拿不到（新增 / 从未连上 / 失败后清空）才需要「获取工具列表」
    const known = isEdit ? knownToolsOf(draft.id) : null
    setToolList(known)
    setSelectedTools(known ? initialToolSelection(known, draft.enabledTools) : null)
    setAliasDrafts({})
    setProbe(null)
    setSaving(false)
    setTesting(false)
    setDeleting(false)
    setReconnecting(false)
  }, [visible, initialConfig, isEdit])

  /** 停用或审批为「禁用」时不会建连：这类配置不要求先测（Rust 的探针也会直接拒绝） */
  const needsProbe = enabled && approval !== 'deny'

  /** 已有清单就可以直接勾选 / 保存（不必重连）；没有清单才必须先「获取工具列表」 */
  const hasToolList = toolList !== null

  /** 编辑模式下的实时运行态（诊断区用；`mcp:status` 事件推来后跟着重渲染） */
  const liveStatus = isEdit && initialConfig ? mcpStore.statusOf(initialConfig.id) : undefined

  /** 表单 → 配置（保存与「获取工具列表」共用同一条组装，避免两处漂移） */
  function buildConfig(): McpServerConfig {
    const base = initialConfig ?? {
      ...createMcpServerDraft(transport),
      id: draftId || createMcpServerDraft(transport).id,
    }
    const config: McpServerConfig = {
      ...base,
      name: name.trim(),
      transport,
      approval,
      toolCallTimeoutMs: Number(toolCallTimeoutMs) || 0,
      startupTimeoutMs: Number(startupTimeoutMs) || 0,
      reconnect: { ...base.reconnect, enabled: reconnectEnabled },
      injectInstructions,
      enabled,
      // 有清单就按勾选写回；没有（停用 / 禁用 / 从未拿到清单）就沿用原配置，不凭 UI 猜
      enabledTools: toolList
        ? selectionToWhitelist(toolList, selectedTools ?? [])
        : initialConfig?.enabledTools,
      toolAliases: toolList
        ? buildAliases(toolList, aliasDrafts, initialConfig?.toolAliases)
        : initialConfig?.toolAliases,
    }
    if (transport === 'stdio') {
      config.command = command.trim()
      config.args = textToArgs(argsText)
      config.cwd = cwd.trim() ? cwd.trim() : undefined
      config.env = textToPairs(envText)
      // 切传输时清掉另一侧的字段：留着会让配置里同时出现 url 与 command（Rust 侧按 tag 解析，
      // 多出来的键会被忽略，但设置页回填时就会看到「明明是 stdio 却有 url」）
      config.url = undefined
      config.headers = undefined
    } else {
      config.url = url.trim()
      config.headers = textToHeaders(headersText)
      config.command = undefined
      config.args = undefined
      config.cwd = undefined
      config.env = undefined
    }
    return config
  }

  /**
   * 连接参数一变，上一份清单就过期了：清掉候选与勾选（保存门禁随之重新关上）。
   * 只挂在这类字段上 —— 审批 / 超时不影响「服务器给什么工具」，不该让人重连一次。
   */
  function invalidateTools() {
    setProbe(null)
    setToolList(null)
    setSelectedTools(null)
    setAliasDrafts({})
  }

  /** 全选 / 取消全选（只作用于服务器实际提供的工具） */
  function toggleAllTools() {
    if (!toolList) return
    const names = toolList.map((tool) => tool.rawName)
    const allChecked = names.every((name) => (selectedTools ?? []).includes(name))
    setSelectedTools(allChecked ? [] : names)
  }

  function toggleTool(rawName: string) {
    setSelectedTools((current) => {
      const base = current ?? []
      return base.includes(rawName)
        ? base.filter((name) => name !== rawName)
        : [...base, rawName]
    })
  }

  /** 工具行里输入的名字（缺省 = 当前公开名） */
  function aliasOf(tool: McpToolInfo): string {
    return aliasDrafts[tool.rawName] ?? tool.name
  }

  /**
   * 同一台服务器内重名自检：按**最终公开名**比对（勾选的工具用草稿，未勾选的保持原名）。
   * Rust 只校验别名表内部不重复，不比对默认名；名字撞车要到发布期才扣下，用户会莫名其妙少一个工具。
   */
  function findDuplicateToolName(): string | null {
    if (!toolList) return null
    const seen = new Set<string>()
    for (const tool of toolList) {
      const isSelected = (selectedTools ?? []).includes(tool.rawName)
      const value = isSelected ? aliasOf(tool).trim() : tool.name
      const finalName = value || tool.rawName
      if (seen.has(finalName)) return finalName
      seen.add(finalName)
    }
    return null
  }

  async function handleFetchTools() {
    const config = buildConfig()
    const error = validateMcpConfig(config)
    if (error) {
      showToast(error)
      return
    }
    setTesting(true)
    setProbe(null)
    try {
      // 探测只关心「服务器给什么工具」：白名单由下面的勾选面板处理。
      // 带着旧白名单去测，Rust 侧会把它当成上限把清单裁掉，面板就再也勾不回来了。
      const result = await mcpRepo.test({ ...config, enabledTools: undefined })
      setProbe(result)
      if (result.ok) {
        setToolList(result.tools)
        setSelectedTools((current) => {
          const names = result.tools.map((tool) => tool.rawName)
          if (current !== null) return names.filter((name) => current.includes(name))
          // 首次拿到清单：新增服务器默认一个都不勾（手动选择启用的工具）；
          // 编辑已有服务器按存量白名单回填（`undefined` = 全选）
          return isEdit
            ? initialToolSelection(result.tools, initialConfig?.enabledTools)
            : []
        })
      }
    } catch (e: any) {
      setProbe({ ok: false, toolCount: 0, tools: [], error: e?.message ?? String(e) })
    } finally {
      setTesting(false)
    }
  }

  async function handleSave() {
    // 没有工具清单就不允许保存：白名单是穷举的，猜错的一行等于一个工具都看不到
    if (needsProbe && !hasToolList) {
      showToast(t('先获取工具列表才能保存'))
      return
    }
    const duplicate = findDuplicateToolName()
    if (duplicate) {
      showToast(tpl('工具名重复：$__name__', { name: duplicate }))
      return
    }
    const config = buildConfig()
    const error = validateMcpConfig(config)
    if (error) {
      showToast(error)
      return
    }

    // 改名要迁 Agent 白名单 —— 迁移对必须**在 upsert 之前**算出来：
    // ① 旧公开名来自打开弹窗时那份清单（保存后服务器会重连，实时清单可能已经空了）；
    // ② 「旧名正在同名冲突里」的判定必须在 upsert 之前看（改完名冲突就解开了）。
    const candidates = toolList ?? []
    const oldNameOf = new Map(candidates.map((tool) => [tool.rawName, tool.name]))
    const conflictedOldNames = new Set(
      candidates
        .map((tool) => tool.name)
        .filter((toolName) => mcpStore.conflicts.some((item) => item.name === toolName)),
    )
    const changedTools = candidates.filter((tool) => {
      const draft = aliasDrafts[tool.rawName]
      return draft !== undefined && draft.trim() !== tool.name
    })

    setSaving(true)
    try {
      // 改名不动白名单：公开名与服务器名无关（个别工具的可自定义名在工具行里单独改）
      await mcpRepo.upsert(config)
      await mcpStore.refresh()

      const renamed: Array<{ from: string; to: string }> = []
      for (const tool of changedTools) {
        const from = oldNameOf.get(tool.rawName)
        if (!from) continue
        const draft = (aliasDrafts[tool.rawName] ?? '').trim()
        const live = mcpStore
          .statusOf(config.id)
          ?.allTools.find((item) => item.rawName === tool.rawName)?.name
        const to = live ?? (draft || tool.rawName)
        if (to && to !== from && !conflictedOldNames.has(from)) {
          renamed.push({ from, to })
        }
      }
      if (renamed.length > 0 && migrateAgentToolNames(renamed) > 0) {
        agentStore.reload()
      }
      onSaved()
    } catch (e: any) {
      showToast(e?.message ?? String(e))
    } finally {
      setSaving(false)
    }
  }

  async function handleReconnect() {
    if (!initialConfig) return
    setReconnecting(true)
    try {
      await mcpRepo.reload(initialConfig.id)
      await mcpStore.refresh()
      showToast(t('重连'))
    } catch (e: any) {
      showToast(t('操作失败：') + (e?.message ?? String(e)))
    } finally {
      setReconnecting(false)
    }
  }

  async function handleDelete() {
    if (!initialConfig) return
    const confirmed = await MessageBox.propt(
      t('删除 MCP 服务器'),
      tpl('确定删除「$__name__」？它的连接会被立即关闭，工具也不再对模型可见。', {
        name: initialConfig.name,
      }),
      { confirmText: t('删除'), cancelText: t('取消'), danger: true },
    )
    if (!confirmed) return
    setDeleting(true)
    try {
      await mcpRepo.remove(initialConfig.id)
      await mcpStore.refresh()
      onSaved()
    } catch (e: any) {
      showToast(t('操作失败：') + (e?.message ?? String(e)))
    } finally {
      setDeleting(false)
    }
  }

  const busy = saving || testing || deleting

  return (
    <Modal
      visible={visible}
      title={isEdit ? name.trim() || initialConfig!.name : t('添加服务器')}
      width={680}
      onClose={onClose}
      footer={
        <>
          {(isEdit || (needsProbe && !hasToolList)) && (
            <div className="mcp-footer-left">
              {isEdit && (
                <button
                  className="mcp-footer-delete"
                  disabled={busy || reconnecting}
                  onClick={() => void handleDelete()}>
                  <DeleteSvg />
                  {t('删除 MCP')}
                </button>
              )}
              {/* 保存门禁前置说明：按钮置灰时得让用户知道「差哪一步」 */}
              {needsProbe && !hasToolList && (
                <span className="mcp-footer-hint">{t('先获取工具列表才能保存')}</span>
              )}
            </div>
          )}
          <button className="btn-secondary" onClick={onClose}>
            {t('取消')}
          </button>
          <button
            className="btn-secondary"
            disabled={testing || !needsProbe}
            title={
              !needsProbe
                ? t('服务器已停用或审批方式为「禁用」，不会建立连接。')
                : undefined
            }
            onClick={() => void handleFetchTools()}>
            {testing ? t('正在获取…') : t('获取工具列表')}
          </button>
          <button
            className="btn-primary"
            disabled={busy || (needsProbe && !hasToolList)}
            title={
              needsProbe && !hasToolList
                ? t('先获取工具列表才能保存')
                : undefined
            }
            onClick={() => void handleSave()}>
            {t('保存')}
          </button>
        </>
      }>
      <div className="mcp-edit-form">
        {/* 启用开关放最上面（参考稿的 toggle-row）：它决定这台服务器接下来会不会建连 */}
        <div className="mcp-toggle-row">
          <div className="mcp-toggle-text">
            <span className="mcp-toggle-label">{t('启用 MCP 连接')}</span>
            <span className="mcp-toggle-hint">
              {enabled
                ? t('启用后该服务器将以你的身份读写文件、访问网络。只添加你信任的服务器。')
                : t('停用后不建立连接，工具对模型不可见。')}
            </span>
          </div>
          <Toggle
            checked={enabled}
            onChange={setEnabled}
            size="sm"
            ariaLabel={t('启用')}
          />
        </div>

        <div className="form-group">
          <label htmlFor="mcp-name">{t('服务器名称')}</label>
          <input
            id="mcp-name"
            type="text"
            value={name}
            spellCheck={false}
            placeholder="filesystem"
            aria-describedby="mcp-name-hint"
            onChange={(e) => setName(e.target.value)}
          />
          <p className="form-hint" id="mcp-name-hint">
            {t(
              '用作服务器标识：界面分组与审批档（mcp.名称.call）。工具名不再包含服务器名，改名不会让已有 Agent 或会话里的工具失效。',
            )}
          </p>
        </div>

        <div className="form-group">
          <label>{t('传输方式')}</label>
          <div className="transport-switch">
            <button
              className={transport === 'stdio' ? 'active' : ''}
              onClick={() => {
                setTransport('stdio')
                invalidateTools()
              }}
              type="button">
              {t('标准输入输出（本地进程）')}
            </button>
            <button
              className={transport === 'http' ? 'active' : ''}
              onClick={() => {
                setTransport('http')
                invalidateTools()
              }}
              type="button">
              {t('HTTP（远端）')}
            </button>
          </div>
        </div>

        {transport === 'stdio' ? (
          <>
            <div className="form-group">
              <label htmlFor="mcp-command">{t('命令')}</label>
              <input
                id="mcp-command"
                type="text"
                value={command}
                spellCheck={false}
                placeholder="npx"
                aria-describedby="mcp-command-hint"
                onChange={(e) => {
                  setCommand(e.target.value)
                  invalidateTools()
                }}
              />
              <p className="form-hint" id="mcp-command-hint">
                {t('Windows 上 npx / pnpm / uvx 这类垫片会自动经 cmd 执行；命令写错会直接报「找不到命令」。')}
              </p>
            </div>
            <div className="form-group">
              <label htmlFor="mcp-args">{t('参数（每行一个）')}</label>
              <textarea
                id="mcp-args"
                value={argsText}
                spellCheck={false}
                placeholder={'-y\n@modelcontextprotocol/server-filesystem\n.'}
                onChange={(e) => {
                  setArgsText(e.target.value)
                  invalidateTools()
                }}
              />
            </div>
            <div className="form-group">
              <label htmlFor="mcp-cwd">{t('工作目录')}</label>
              <input
                id="mcp-cwd"
                type="text"
                value={cwd}
                spellCheck={false}
                placeholder={t('留空 = 继承当前进程')}
                onChange={(e) => {
                  setCwd(e.target.value)
                  invalidateTools()
                }}
              />
            </div>
            <div className="form-group">
              <label htmlFor="mcp-env">{t('环境变量')}</label>
              <textarea
                id="mcp-env"
                value={envText}
                spellCheck={false}
                placeholder={'FOO=bar'}
                aria-describedby="mcp-env-hint"
                onChange={(e) => {
                  setEnvText(e.target.value)
                  invalidateTools()
                }}
              />
              <p className="form-hint" id="mcp-env-hint">
                {t('每行一个 KEY=value。名字像密钥的父进程环境变量不会传给它（KEY/PASSWORD/SECRET/TOKEN）。')}
              </p>
            </div>
          </>
        ) : (
          <>
            <div className="form-group">
              <label htmlFor="mcp-url">URL</label>
              <input
                id="mcp-url"
                type="text"
                value={url}
                spellCheck={false}
                placeholder="https://mcp.example.com/mcp"
                onChange={(e) => {
                  setUrl(e.target.value)
                  invalidateTools()
                }}
              />
            </div>
            <div className="form-group">
              <label htmlFor="mcp-headers">{t('请求头')}</label>
              <textarea
                id="mcp-headers"
                value={headersText}
                spellCheck={false}
                placeholder={'Authorization: Bearer <token>'}
                aria-describedby="mcp-headers-hint"
                onChange={(e) => {
                  setHeadersText(e.target.value)
                  invalidateTools()
                }}
              />
              <p className="form-hint" id="mcp-headers-hint">{t('每行一个 Name: value。')}</p>
            </div>
          </>
        )}

        <div className="form-row">
          <div className="form-group">
            {/* 原生 <select> 在深色主题下只有系统配色，且宽度不受控 → 统一走公共 Select */}
            <label>{t('审批方式')}</label>
            <Select
              className="mcp-approval-select"
              value={approval}
              options={MCP_APPROVAL_OPTIONS.map((option) => ({
                value: option.value,
                label: approvalLabel(option.value),
              }))}
              ariaLabel={t('审批方式')}
              width="100%"
              onChange={(next) => setApproval(next as McpApproval)}
            />
          </div>
          <div className="form-group">
            <label htmlFor="mcp-call-timeout">{t('单次调用超时（毫秒）')}</label>
            <input
              id="mcp-call-timeout"
              type="number"
              min={1}
              value={toolCallTimeoutMs}
              onChange={(e) => setToolCallTimeoutMs(Number(e.target.value))}
            />
          </div>
          <div className="form-group">
            <label htmlFor="mcp-startup-timeout">{t('启动超时（毫秒）')}</label>
            <input
              id="mcp-startup-timeout"
              type="number"
              min={1}
              value={startupTimeoutMs}
              onChange={(e) => setStartupTimeoutMs(Number(e.target.value))}
            />
          </div>
        </div>

        {/* 工具清单：连上才知道服务器有哪些工具；勾选决定交给模型哪些、输入框改模型看到的名字。
            新增服务器默认一个都不勾（手动勾选启用）；编辑已有服务器按存量白名单回填。
            清单要么已经跟着服务器跑着（`allTools`），要么点「获取工具列表」现取 ——
            白名单是穷举的，所以没有清单时不让保存。 */}
        <div className="form-section">
          <div className="tools-head">
            <h4 className="form-section-title">
              {t('工具选择')}
              {needsProbe && toolList && (
                <span className="tools-count">
                  {tpl('服务器提供 $__count__ 个工具', { count: toolList.length })}
                </span>
              )}
            </h4>
            <span className="tools-hint">{t('可重命名以避免冲突')}</span>
          </div>

          {!needsProbe ? (
            <p className="form-hint">
              {t('服务器已停用或审批方式为「禁用」，不会建立连接；工具清单保持原有设置。')}
            </p>
          ) : (
            <>
              {/* 失败提示与清单可以同时存在：清单已回填时点一次重取失败，不能把原因吞掉 */}
              {probe && !probe.ok && (
                <div className="probe-result error" role="status">
                  <div className="probe-head">
                    <span className="probe-dot" aria-hidden="true" />
                    <strong className="probe-title">{probe.error || t('连接失败')}</strong>
                    <button
                      className="probe-close"
                      title={t('关闭')}
                      aria-label={t('关闭')}
                      onClick={() => setProbe(null)}>
                      <CloseSvg />
                    </button>
                  </div>
                  <p className="probe-hint">
                    <AlertSvg />
                    <span>
                      {t('常见原因：命令写错、依赖未安装、端口未开放，或服务器输出的不是 UTF-8。')}
                    </span>
                  </p>
                </div>
              )}
              {toolList ? (
                toolList.length === 0 ? (
                  <p className="form-hint">{t('这台服务器没有提供任何工具。')}</p>
                ) : (
                  <>
                    <div className="tools-bar">
                      <span>
                        {tpl('已选 $__done__/$__all__', {
                          done: selectedTools?.length ?? 0,
                          all: toolList.length,
                        })}
                      </span>
                      <button type="button" className="link-btn" onClick={toggleAllTools}>
                        {(selectedTools?.length ?? 0) >= toolList.length
                          ? t('取消全选')
                          : t('全选')}
                      </button>
                    </div>
                    <ul className="mcp-tool-picker">
                      {toolList.map((tool) => {
                        const checked = selectedTools?.includes(tool.rawName) ?? false
                        return (
                          <li key={tool.rawName} className={checked ? '' : 'is-off'}>
                            <div className="tool-row">
                              {/* 服务器自己的工具名（原名标签）：不改名时输入框里就是它 */}
                              <code className="tool-raw-name" title={tool.rawName}>
                                {tool.rawName}
                              </code>
                              <input
                                type="text"
                                className="tool-alias-input"
                                spellCheck={false}
                                value={aliasOf(tool)}
                                placeholder={tool.rawName}
                                disabled={!checked}
                                aria-label={tpl('$__tool__ 的工具名', {
                                  tool: tool.rawName,
                                })}
                                onChange={(e) =>
                                  setAliasDrafts((current) => ({
                                    ...current,
                                    [tool.rawName]: e.target.value,
                                  }))
                                }
                              />
                              <label className="tool-enable">
                                <span>{checked ? t('启用') : t('禁用')}</span>
                                <input
                                  type="checkbox"
                                  checked={checked}
                                  aria-label={tpl('启用 $__name__', {
                                    name: tool.rawName,
                                  })}
                                  onChange={() => toggleTool(tool.rawName)}
                                />
                              </label>
                            </div>
                            {tool.description && (
                              <span className="picker-desc" title={tool.description}>
                                {tool.description}
                              </span>
                            )}
                          </li>
                        )
                      })}
                    </ul>
                    <p className="form-hint">{t('未勾选的工具不会交给模型。')}</p>
                  </>
                )
              ) : probe ? null : (
                <p className="form-hint">
                  {t('点「获取工具列表」连上后会自动列出这台服务器的工具。')}
                </p>
              )}
            </>
          )}
        </div>

        {/* 运行状态（仅编辑已有服务器）：原来在列表行内的展开面板里，现在整体挪进弹窗 */}
        {isEdit && initialConfig && (
          <div className="form-section mcp-diagnostics">
            <div className="section-head">
              <h4 className="form-section-title">{t('运行状态')}</h4>
              <button
                type="button"
                className="link-btn"
                disabled={
                  reconnecting || !enabled || approval === 'deny'
                }
                title={
                  !enabled || approval === 'deny'
                    ? t('服务器已停用或审批方式为「禁用」，不会建立连接。')
                    : undefined
                }
                onClick={() => void handleReconnect()}>
                <ReloadSvg />
                {reconnecting ? t('正在连接…') : t('重连')}
              </button>
            </div>
            {liveStatus?.state === 'ready' && liveStatus.tools.length > 0 && (
              <p
                className={`mcp-detail-agents${
                  enabledByAgentCount(liveStatus) > 0 ? '' : ' warn'
                }`}>
                {enabledByAgentCount(liveStatus) > 0
                  ? tpl('已被 $__count__ 个 Agent 启用', {
                      count: enabledByAgentCount(liveStatus),
                    })
                  : t('未在任何 Agent 中启用（到 Agent 编辑器的「工具」里勾选）')}
              </p>
            )}
            <ul className="mcp-diag-list">
              <li>
                <span>{t('当前状态')}</span>
                <span
                  className={
                    isPendingState(liveStatus) ? 'mcp-diag-state is-pending' : 'mcp-diag-state'
                  }>
                  {stateLabel(liveStatus)}
                </span>
              </li>
              {/* 启动命令要能拿它去终端里复现：给全文，不截断 */}
              <li>
                <span>{t('启动命令')}</span>
                <span>
                  <code className="mcp-diag-code">{commandLine(initialConfig)}</code>
                </span>
              </li>
              <li>
                <span>{t('重连次数')}</span>
                <span>{liveStatus?.reconnectCount ?? 0}</span>
              </li>
              {liveStatus?.connectedAt != null && (
                <li>
                  <span>{t('最近连接时间')}</span>
                  <span>{new Date(liveStatus.connectedAt).toLocaleString()}</span>
                </li>
              )}
              {liveStatus?.serverName && (
                <li>
                  <span>{t('服务器说明')}</span>
                  <span>
                    {liveStatus.serverName}
                    {liveStatus.serverVersion ? ` · ${liveStatus.serverVersion}` : ''}
                  </span>
                </li>
              )}
            </ul>
            {liveStatus?.lastError && (
              <div className="mcp-callout warn">
                <AlertSvg />
                <div className="mcp-callout-body">
                  <strong>{t('最近一次失败原因')}</strong>
                  <span>{liveStatus.lastError}</span>
                </div>
              </div>
            )}
            {liveStatus?.stderrTail && (
              <div className="mcp-stderr-block">
                <h4>{t('服务器输出（stderr）')}</h4>
                <pre className="mcp-stderr">{liveStatus.stderrTail}</pre>
              </div>
            )}
          </div>
        )}

        {/* 选项成组：开关各带一句后果说明，避免「这个开关到底影响什么」 */}
        <div className="form-section">
          <h4 className="form-section-title">{t('选项')}</h4>
          <div className="form-switches">
            <div className="switch-row">
              <div className="switch-text">
                <span className="switch-title">{t('自动重连')}</span>
                <span className="switch-hint">
                  {t('断线后按 0.5s → 1s → 2s… 退避重试，预算耗尽才报失败。')}
                </span>
              </div>
              <Toggle
                checked={reconnectEnabled}
                onChange={setReconnectEnabled}
                size="sm"
                ariaLabel={t('自动重连')}
              />
            </div>
            <div className="switch-row">
              <div className="switch-text">
                <span className="switch-title">{t('注入服务器说明')}</span>
                <span className="switch-hint">
                  {t('把服务器 initialize 时返回的说明书作为背景知识注入系统提示词。')}
                </span>
              </div>
              <Toggle
                checked={injectInstructions}
                onChange={setInjectInstructions}
                size="sm"
                ariaLabel={t('注入服务器说明')}
              />
            </div>
          </div>
        </div>
      </div>
    </Modal>
  )
}

export default observer(McpEditModal)
