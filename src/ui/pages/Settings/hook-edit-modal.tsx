/**
 * hook-edit-modal — 单个插件的编辑器（清单字段 + 脚本正文）。
 *
 * 一个插件 = 一条清单 + 一个脚本（`hooks/<id>.js`，文件名**只由 id 推导**，不再可配）。
 * 挂载点是**多选**：同一份脚本可挂在多个点上，每个点调它自己的入口函数（`request.before` → `onRequest`）。
 * 「点 → 入口函数」由 `cmd_hooks_list` 的 `knownHooks` 下发，界面不另存一份映射（否则新增点必漏一边）。
 *
 * 保存顺序：校验 → `upsert`（清单）→ `writeScript`（正文）。反过来的话，清单校验失败会留下
 * 一个没有对应插件的孤儿脚本；而现在失败最多是「插件存在、脚本还没写」，列表会明确提示。
 *
 * ⚠️ `./hook-completions` 必须**顶层** import：它在模块加载时注册补全 provider，而 Monaco 的
 *    补全贡献只在编辑器实例创建之前就位才生效（见 `@/monaco/completions` 的文件头）。
 */
import { useEffect, useState } from 'react'
import Modal from '@/ui/components/shared/Modal'
import Select from '@/ui/components/shared/Select'
import Toggle from '@/ui/components/shared/Toggle'
import CodeEditor from '@/ui/components/code-editor/CodeEditor'
import { showToast } from '@/ui/components/shared/Toast'
import {
  HOOK_TEMPLATES,
  emptyManifest,
  validateHookManifest,
  type HookErrorPolicy,
  type HookLimits,
  type HookListEntry,
  type HookManifest,
  type HookPointInfo,
} from '@/domain/hooks'
import { hooksRepo } from '@/infrastructure/hooks/repo'
import { HOOK_SCRIPT_LANGUAGE } from './hook-completions'
import { t, tpl } from '@/ui/i18n'

interface Props {
  visible: boolean
  /** `null` = 新增 */
  entry: HookListEntry | null
  limits: HookLimits
  /** 可用挂载点 + 各自的入口函数（后端下发，见 `cmd_hooks_list`） */
  knownHooks: HookPointInfo[]
  dir: string
  onClose: () => void
  onSaved: () => void
}

/** 新插件的骨架：先把「入口函数长什么样」摆出来，用户不至于对着一片空白 */
const BLANK_SCRIPT = `// 每个挂载点一个入口函数（勾了哪个点就只调哪个，没写的点不生效、不算错误）
//   request.before  -> onRequest(req)     { headers / systemPrompt / block }
//   message.before  -> onMessage(msg)     { text / block }（只给最新一条）
//   tool.before     -> onToolBefore(call) { args / block }
//   tool.after      -> onToolAfter(call)  { result }
//   response.after  -> onResponse(res)    { text }
//   session.before  -> onSession(sess)    { systemPromptAppend / block }
function onRequest(req) {
  return null
}
`

export default function HookEditModal({
  visible,
  entry,
  limits,
  knownHooks,
  dir,
  onClose,
  onSaved,
}: Props) {
  const isEdit = entry !== null
  const [id, setId] = useState('')
  const [name, setName] = useState('')
  const [description, setDescription] = useState('')
  const [enabled, setEnabled] = useState(false)
  const [hooks, setHooks] = useState<string[]>([])
  const [timeoutMs, setTimeoutMs] = useState(limits.defaultTimeoutMs)
  const [onError, setOnError] = useState<HookErrorPolicy>('continue')
  const [script, setScript] = useState(BLANK_SCRIPT)
  const [loadingScript, setLoadingScript] = useState(false)
  const [saving, setSaving] = useState(false)
  /** 脚本编辑器全屏中（只是把它放大盖住弹窗，DOM 与实例都不换） */
  const [scriptFullscreen, setScriptFullscreen] = useState(false)

  // 打开时装载：编辑态从磁盘读正文，新增态放骨架脚本（每次打开都重置，避免串上一个插件的状态）
  useEffect(() => {
    if (!visible) return
    // 全屏是临时视图，不能跟着到下一个插件 / 下一次打开
    setScriptFullscreen(false)
    if (!entry) {
      const blank = emptyManifest(limits)
      setId('')
      setName('')
      setDescription('')
      setEnabled(blank.enabled)
      setHooks(blank.hooks)
      setTimeoutMs(blank.timeoutMs)
      setOnError(blank.onError)
      setScript(BLANK_SCRIPT)
      return
    }
    setId(entry.id)
    setName(entry.name)
    setDescription(entry.description)
    setEnabled(entry.enabled)
    setHooks(entry.hooks)
    setTimeoutMs(entry.timeoutMs)
    setOnError(entry.onError)
    setLoadingScript(true)
    void (async () => {
      try {
        const result = await hooksRepo.readScript(entry.id)
        // 还没写脚本时给骨架，而不是空白：用户点保存就等于「建了个空插件」，那没有意义
        setScript(result.exists ? result.content : BLANK_SCRIPT)
      } catch (e: any) {
        showToast(t('读取脚本失败：') + (e?.message ?? String(e)))
        setScript(BLANK_SCRIPT)
      } finally {
        setLoadingScript(false)
      }
    })()
    // limits 是后端常量，不参与重置
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [visible, entry?.id])

  function currentManifest(): HookManifest {
    return {
      id: id.trim(),
      name: name.trim(),
      description: description.trim(),
      enabled,
      hooks,
      timeoutMs: Number(timeoutMs) || 0,
      onError,
    }
  }

  function toggleHook(hook: string, checked: boolean) {
    setHooks((prev) =>
      checked ? [...prev.filter((item) => item !== hook), hook] : prev.filter((item) => item !== hook),
    )
  }

  async function handleSave() {
    const manifest = currentManifest()
    const error = validateHookManifest(manifest, limits, knownHooks)
    if (error) {
      showToast(error.params ? tpl(error.key, error.params) : t(error.key))
      return
    }
    setSaving(true)
    try {
      await hooksRepo.upsert(manifest)
      // 脚本总是写：清空后保存应该真的变成空脚本，而不是“台上空了、磁盘上还是旧的”
      await hooksRepo.writeScript(manifest.id, script)
      showToast(t('已保存'))
      onSaved()
    } catch (e: any) {
      showToast(t('保存失败：') + (e?.message ?? String(e)))
    } finally {
      setSaving(false)
    }
  }

  function applyTemplate(index: number) {
    const template = HOOK_TEMPLATES[index]
    if (!template) return
    setScript(template.script)
    setOnError(template.onError)
    // 模板属于哪个挂载点就把它勾上：否则插入 `onMessage` 而只勾着 request.before，
    // 脚本写得再对也不会被调用（表现为“插件启用了、就是没反应”）。
    setHooks((prev) => (prev.includes(template.hook) ? prev : [...prev, template.hook]))
  }

  // 还没填 id 时不能写 "id.js"（那看起来就像一个叫 id 的文件）
  const scriptFile = `${id.trim() || '<插件 id>'}.js`
  // 模板按钮的 title 说明来自 HOOK_TEMPLATES（i18n 键，渲染时翻译）

  return (
    <Modal
      visible={visible}
      title={
        isEdit
          ? tpl('编辑插件：$__name__', { name: entry?.name || entry?.id || '' })
          : t('新建 Hook 插件')
      }
      /* 960 是两栏舒服的宽度；窗口更窄时跟视口收（Modal 的 width 接受 CSS 字符串） */
      width="min(960px, calc(100vw - 48px))"
      onClose={onClose}
      footer={
        <>
          <button className="btn-cancel" onClick={onClose} disabled={saving}>
            {t('取消')}
          </button>
          <button
            className="btn-confirm"
            onClick={() => void handleSave()}
            disabled={saving || loadingScript}>
            {saving ? t('保存中…') : t('保存')}
          </button>
        </>
      }>
      <div className="hook-editor">
        <div className="hook-editor-grid">
          {/* 左列：清单字段 + 挂载点 + 启用 —— 「这个插件是什么」 */}
          <div className="hook-editor-side">
            <section className="hook-section">
              <div className="hook-section-head">
                <h4>{t('基本信息')}</h4>
              </div>
              <div className="form-group">
                <label htmlFor="hook-id">{t('插件 id')}</label>
                <input
                  id="hook-id"
                  type="text"
                  spellCheck={false}
                  value={id}
                  disabled={isEdit}
                  placeholder="add-org-header"
                  onChange={(e) => setId(e.target.value)}
                />
                <p className="form-hint">
                  {isEdit
                    ? t('id 是插件身份，也是脚本文件名，创建后不可修改。')
                    : t('只能包含字母、数字、- 和 _，同时作为脚本文件名。')}
                </p>
              </div>
              <div className="form-group">
                <label htmlFor="hook-name">{t('显示名')}</label>
                <input
                  id="hook-name"
                  type="text"
                  value={name}
                  placeholder={id}
                  onChange={(e) => setName(e.target.value)}
                />
                <p className="form-hint">{t('留空时列表里显示 id。')}</p>
              </div>
              {/* 介绍只给列表页看：它不参与引擎逻辑，但决定了用户能不能一眼看出这个插件干什么 */}
              <div className="form-group">
                <label htmlFor="hook-description">{t('介绍')}</label>
                <textarea
                  id="hook-description"
                  rows={2}
                  /* 120 字：一行卡片放得下两行字，再长列表就变成段落了 */
                  maxLength={120}
                  value={description}
                  placeholder={t('给组织内的请求带上 X-Org-Id 请求头')}
                  onChange={(e) => setDescription(e.target.value)}
                />
                <p className="form-hint">{t('一句话说清这个插件做什么，会显示在插件列表里。')}</p>
              </div>
              <div className="hook-fields-inline">
                <div className="form-group is-narrow">
                  <label htmlFor="hook-timeout">{t('超时（ms）')}</label>
                  <input
                    id="hook-timeout"
                    type="number"
                    min={limits.minTimeoutMs}
                    max={limits.maxTimeoutMs}
                    value={timeoutMs}
                    onChange={(e) => setTimeoutMs(Number(e.target.value))}
                  />
                </div>
                <div className="form-group">
                  {/* 原生 <select> 在深色主题下只有系统配色，宽度也不受控 → 统一走公共 Select */}
                  <label>{t('出错时')}</label>
                  <Select
                    value={onError}
                    options={[
                      { value: 'continue', label: t('继续（放行本次请求）') },
                      { value: 'block', label: t('拦截本次请求并报错') },
                    ]}
                    ariaLabel={t('出错时')}
                    width="100%"
                    onChange={(next) => setOnError(next as HookErrorPolicy)}
                  />
                </div>
              </div>
              <p className="form-hint">
                {tpl(
                  '超时超出 $__min__–$__max__ ms 会被拒绝；安全型插件（屏蔽词 / 脱敏）的出错策略必须选「拦截」，否则脚本写坏就等于静默失效。',
                  { min: limits.minTimeoutMs, max: limits.maxTimeoutMs },
                )}
              </p>
            </section>

            {/* 挂载点多选：一个插件一份脚本，可以同时挂在多个点上（每个点调自己的入口函数） */}
            <section className="hook-section">
              <div className="hook-section-head">
                <h4>{t('挂载点')}</h4>
                <span className="hook-editor-muted" title={dir}>
                  {tpl('脚本文件：$__file__', { file: scriptFile })}
                </span>
              </div>
              <div className="hook-points">
                {knownHooks.map((point) => (
                  <label
                    className={`hook-point${hooks.includes(point.hook) ? ' is-checked' : ''}`}
                    key={point.hook}>
                    <input
                      type="checkbox"
                      checked={hooks.includes(point.hook)}
                      onChange={(e) => toggleHook(point.hook, e.target.checked)}
                    />
                    <span className="hook-point-body">
                      <code className="hook-point-name">{point.hook}</code>
                      <span className="hook-point-entry">
                        {tpl('入口函数：$__fn__', { fn: point.entry })}
                      </span>
                    </span>
                  </label>
                ))}
              </div>
              <p className="form-hint">
                {t(
                  '一个插件可以挂多个挂载点：脚本里为每个点实现对应入口函数，引擎只在对应时机调用它。没实现的那个点不生效，也不算错误。',
                )}
              </p>
            </section>

            <div className="hook-switches">
              <div className="switch-row">
                <div className="switch-text">
                  <span className="switch-title">{t('启用')}</span>
                  <span className="switch-hint">
                    {enabled
                      ? t('保存后，下一次模型请求就会跑它（引擎每次请求都重读清单，不用重启）。')
                      : t('先保存但不挂到请求上，随时可以打开。')}
                  </span>
                </div>
                <Toggle
                  size="sm"
                  checked={enabled}
                  onChange={setEnabled}
                  ariaLabel={t('启用')}
                  title={t('启用 / 停用')}
                />
              </div>
            </div>
          </div>

          {/* 右列：脚本正文 —— 「这个插件做什么」 */}
          <div className="hook-editor-main">
            <div className="hook-section-head">
              <h4>{t('脚本')}</h4>
              {/* 全屏按钮放在这里而不是编辑器右上角：那儿是 Monaco 查找框（Ctrl+F）的地盘 */}
              <button
                type="button"
                className="hook-head-btn"
                aria-pressed={scriptFullscreen}
                title={t('全屏编辑脚本（Esc 退出）')}
                onClick={() => setScriptFullscreen((prev) => !prev)}>
                {scriptFullscreen ? (
                  // 向内收：表示「退出全屏」
                  <svg viewBox="0 0 16 16" width="13" height="13" aria-hidden="true">
                    <path
                      d="M6 2v4H2M10 14v-4h4M14 6h-4V2M2 10h4v4"
                      fill="none"
                      stroke="currentColor"
                      strokeWidth="1.6"
                      strokeLinecap="round"
                    />
                  </svg>
                ) : (
                  // 向外张：表示「全屏」
                  <svg viewBox="0 0 16 16" width="13" height="13" aria-hidden="true">
                    <path
                      d="M2 6V2h4M14 10v4h-4M10 2h4v4M6 14H2v-4"
                      fill="none"
                      stroke="currentColor"
                      strokeWidth="1.6"
                      strokeLinecap="round"
                    />
                  </svg>
                )}
                {scriptFullscreen ? t('退出全屏') : t('全屏')}
              </button>
            </div>
            <div className="hook-templates">
              <span className="hook-templates-label">{t('模板')}</span>
              {HOOK_TEMPLATES.map((template, index) => (
                <button
                  key={template.title}
                  className="hook-template-btn"
                  title={t(template.description)}
                  onClick={() => applyTemplate(index)}>
                  {t(template.title)}
                </button>
              ))}
            </div>
            <CodeEditor
              value={script}
              onChange={setScript}
              language={HOOK_SCRIPT_LANGUAGE}
              height={404}
              readOnly={loadingScript}
              ariaLabel={t('脚本')}
              suggest
              fullscreen={scriptFullscreen}
              onFullscreenChange={setScriptFullscreen}
              /* Ctrl/Cmd+S 与全屏工具条上的「保存」都走同一条保存链路（校验 → 清单 → 正文） */
              onSave={() => {
                if (!saving && !loadingScript) void handleSave()
              }}
            />
            <p className="form-hint">
              {t(
                '脚本没有文件 / 网络 / 定时器能力（内存 32 MB、超时由左侧决定）。输入 req. 或按 Ctrl+Space 有补全。',
              )}
            </p>
          </div>
        </div>
      </div>
    </Modal>
  )
}
