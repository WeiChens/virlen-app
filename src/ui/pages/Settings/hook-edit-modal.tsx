/**
 * hook-edit-modal — 单个插件的编辑器（两页 Tab：基本信息 / 脚本）。
 *
 * 一个插件 = 一条清单 + 一个脚本（`hooks/<id>.ts`，文件名**只由 id 推导**，不再可配）。
 * 挂载点是**多选**：同一份脚本可挂在多个点上，每个点调它自己的入口函数（`request.before` → `onRequest`）。
 * 「点 → 入口函数」由 `cmd_hooks_list` 的 `knownHooks` 下发，界面不另存一份映射（否则新增点必漏一边）。
 *
 * 脚本是 **TypeScript**：编辑器里装的是真实的 TS 语言服务（红线 / 悬浮 / 参数提示），
 * 保存时后端再用 oxc 编译一遍 —— 两层都要过（前端不信任自己，后端不信任前端）。
 *
 * 布局从「左右两栏」改成「两页 Tab」，原因是两栏互相抢宽度：左列 320px 放不下字段说明，
 * 右列编辑器被挤到 600px 出头；而这两块**从不同时看**（填清单时看脚本没用，写脚本时改不了清单）。
 * 拆开之后每页都吃满弹窗宽度。三条配套约定：
 *  ① 「启用」提到 Tab 行右侧 —— 它是整份插件的状态，不该只在某一页里看得见；
 *  ② 保存按钮始终在页脚，不用为了保存先切回某一页；校验失败会把用户送到出错的字段那一页；
 *  ③ 脚本页**首次进入才建编辑器**，之后切走只是 `hidden`（不卸载）：Monaco 重建一次要几百 ms，
 *    撤销栈 / 光标 / 滚动位置也都会丢 —— 只是去看一眼基本信息不该付这份钱
 *    （隐藏期间 `automaticLayout` 会在重新可见时自己补一次 layout）。
 *
 * 保存顺序：校验 → `upsert`（清单）→ `writeScript`（正文）。反过来的话，清单校验失败会留下
 * 一个没有对应插件的孤儿脚本；而现在失败最多是「插件存在、脚本还没写」，列表会明确提示。
 * 脚本**编译不过就不会落盘**（磁盘上仍是上次能跑的版本），诊断显示在编辑器下方。
 *
 * ⚠️ `./hook-completions` 必须**顶层** import：它在模块加载时注册补全 provider，而 Monaco 的
 *    补全贡献只在编辑器实例创建之前就位才生效（见 `@/monaco/completions` 的文件头）。
 */
import { useEffect, useRef, useState, type KeyboardEvent } from 'react'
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
  type HookScriptDiagnostic,
  type HookValidationField,
} from '@/domain/hooks'
import { hooksRepo } from '@/infrastructure/hooks/repo'
import { HOOK_SCRIPT_LANGUAGE } from './hook-completions'
import { countErrorMarkers } from '@/monaco/tsService'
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

/** 两页 Tab：左边「这个插件是什么」，右边「这个插件做什么」 */
type HookTab = 'basic' | 'script'

const TABS: { key: HookTab; label: string }[] = [
  { key: 'basic', label: '基本信息' },
  { key: 'script', label: '脚本' },
]

/** 新插件的骨架：先把「入口函数长什么样」摆出来，用户不至于对着一片空白 */
const BLANK_SCRIPT = `// 每个挂载点一个入口函数（勾了哪个点就只调哪个，没写的点不生效、不算错误）
//   request.before  -> onRequest(req)     { headers / systemPrompt / block }
//   message.before  -> onMessage(msg)     { text / block }（只给最新一条）
//   tool.before     -> onToolBefore(call) { args / block }
//   tool.after      -> onToolAfter(call)  { result }
//   response.after  -> onResponse(res)    { text }
//   session.before  -> onSession(sess)    { systemPromptAppend / block }
//
// 脚本是 TypeScript：下面这些类型由编辑器提供（写错字段名会立刻标红线）。
// 能用的原生接口只有 virlen.*：hash / base64 / uuid / now / timestampMs / readText / fetch / log。
// 没有 fs、没有定时器、没有 DOM（document / window / setTimeout 都不可用）。
function onRequest(req: HookRequestInput): HookResult<HookRequestPatch> {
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
  /** 当前 Tab（打开时总是从「基本信息」开始：先看它是什么，再决定要不要动脚本） */
  const [tab, setTab] = useState<HookTab>('basic')
  /** 脚本页是否已创建过 —— 建过就一直挂着，切走只隐藏（见文件头 ③） */
  const [scriptReady, setScriptReady] = useState(false)
  /** 脚本编辑器全屏中（只是把它放大盖住弹窗，DOM 与实例都不换） */
  const [scriptFullscreen, setScriptFullscreen] = useState(false)
  /** 编辑器算出的类型错误数（TS 语言服务；不是「能不能跑」，只提示） */
  const [typeErrors, setTypeErrors] = useState(0)
  /** 保存被 oxc 拒掉时的编译诊断（行列 + 文案） */
  const [compileDiagnostics, setCompileDiagnostics] = useState<HookScriptDiagnostic[]>([])
  /** 正文来自旧版 `.js`（升级前的插件）：提示用户保存后会写到 `.ts` */
  const [scriptLegacy, setScriptLegacy] = useState(false)
  /** 校验拦下来之后要落焦的字段（切完 Tab 再聚焦，见下面的 effect） */
  const [focusField, setFocusField] = useState<HookValidationField | null>(null)

  const tabRefs = useRef<Partial<Record<HookTab, HTMLButtonElement | null>>>({})
  const idRef = useRef<HTMLInputElement>(null)
  const timeoutRef = useRef<HTMLInputElement>(null)
  const pointsRef = useRef<HTMLDivElement>(null)

  // 打开时装载：编辑态从磁盘读正文，新增态放骨架脚本（每次打开都重置，避免串上一个插件的状态）
  useEffect(() => {
    if (!visible) return
    // 全屏 / Tab / 脚本编辑器都是临时视图，不能跟着到下一个插件 / 下一次打开
    setScriptFullscreen(false)
    setTab('basic')
    setScriptReady(false)
    setFocusField(null)
    // 诊断与「旧脚本」标记同理：换插件就重算，不能把上一个插件的错误挂到下一个上
    setTypeErrors(0)
    setCompileDiagnostics([])
    setScriptLegacy(false)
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
        setScriptLegacy(Boolean(result.legacy))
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

  /**
   * 校验失败后的落焦：Tab 已经切到「基本信息」，这里再把焦点放到出错的那个控件上。
   * 放到 effect 里而不是当场 `ref.current.focus()`：切换 Tab 前那一页还是 `hidden`，
   * 隐藏元素拿不到焦点（浏览器会静默忽略）。
   */
  useEffect(() => {
    if (!focusField) return
    const target =
      focusField === 'id'
        ? idRef.current
        : focusField === 'timeout'
          ? timeoutRef.current
          : pointsRef.current?.querySelector<HTMLInputElement>('input[type="checkbox"]')
    target?.focus()
    setFocusField(null)
  }, [focusField])

  function selectTab(next: HookTab) {
    setTab(next)
    // 脚本页第一次被打开时才创建编辑器（见文件头 ③）
    if (next === 'script') setScriptReady(true)
  }

  /** ARIA tabs 的键盘惯例：左右方向键在页签间移动，Home / End 到首尾 */
  function onTabKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    const index = TABS.findIndex((item) => item.key === tab)
    let next = -1
    if (e.key === 'ArrowRight') next = index === TABS.length - 1 ? 0 : index + 1
    else if (e.key === 'ArrowLeft') next = index === 0 ? TABS.length - 1 : index - 1
    else if (e.key === 'Home') next = 0
    else if (e.key === 'End') next = TABS.length - 1
    if (next < 0) return
    e.preventDefault()
    const key = TABS[next].key
    selectTab(key)
    tabRefs.current[key]?.focus()
  }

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
      // 校验拦下来的都是「基本信息」里的字段：先把用户送到那一页并聚焦过去，
      // 否则一句 toast 指向的是一个当前看不见的输入框。
      selectTab('basic')
      setFocusField(error.field)
      showToast(error.params ? tpl(error.key, error.params) : t(error.key))
      return
    }
    setSaving(true)
    try {
      // ⚠️ 顺序不能反：先编译校验，再落清单。反过来时编译失败会出现
      //    「界面说未保存、清单其实已经存了」—— 新的挂载点已生效、跑的还是旧脚本，
      //    正是「插件启用了却一次不跑」最典型的形状。
      if (hooksRepo.isAvailable()) {
        const checked = await hooksRepo.checkScript(script)
        if (!checked.ok) {
          setCompileDiagnostics(checked.diagnostics ?? [])
          // 诊断列表挂在脚本页里：与下面写盘失败的分支一样把人送过去，
          // 否则用户只看得到一句 toast，不知道错在哪一行（脚本页也可能是**还没建过**的）。
          selectTab('script')
          showToast(t('脚本编译失败，未保存'))
          return
        }
      }
      await hooksRepo.upsert(manifest)
      // 脚本总是写：清空后保存应该真的变成空脚本，而不是“台上空了、磁盘上还是旧的”。
      // ⚠️ 写盘时后端**再编译一次**（不通过也不落盘）：上面那次只是给用户的先验，
      //    校验与写盘之间脚本仍可能被别人改掉。
      const written = await hooksRepo.writeScript(manifest.id, script)
      if (!written.ok) {
        setCompileDiagnostics(written.diagnostics ?? [])
        // 诊断列表挂在脚本页里：切过去，否则用户只看得到一句 toast，不知道错在哪一行
        selectTab('script')
        showToast(written.error || t('脚本编译失败，未保存'))
        return
      }
      setCompileDiagnostics([])
      setScriptLegacy(false)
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

  // 还没填 id 时不能写 "id.ts"（那看起来就像一个叫 id 的文件）
  const scriptFile = `${id.trim() || '<插件 id>'}.ts`
  // 已勾挂载点的入口函数：写在脚本页状态条上，省得为了「我该实现哪几个函数」切回上一页
  const selectedEntries = knownHooks
    .filter((point) => hooks.includes(point.hook))
    .map((point) => point.entry)
  // 脚本页有编译错误（保存被拒）：页签上给一个点，切走之后也知道那边还有事
  const scriptBlocked = compileDiagnostics.length > 0

  return (
    <Modal
      visible={visible}
      title={
        isEdit
          ? tpl('编辑插件：$__name__', { name: entry?.name || entry?.id || '' })
          : t('新建 Hook 插件')
      }
      /* 960 是表单两列 + 编辑器都舒服的宽度；窗口更窄时跟视口收（Modal 的 width 接受 CSS 字符串） */
      width="min(960px, calc(100vw - 48px))"
      className="hook-editor-modal"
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
        {/* Tab 行：左「基本信息 / 脚本」，右「启用」 —— 启停是整份插件的状态，写脚本时也得看得见 */}
        <div className="hook-tabs-row">
          <div
            className="hook-tabs"
            role="tablist"
            aria-label={t('插件编辑分页')}
            onKeyDown={onTabKeyDown}>
            {TABS.map((item) => (
              <button
                key={item.key}
                ref={(el) => {
                  tabRefs.current[item.key] = el
                }}
                type="button"
                id={`hook-tab-${item.key}`}
                role="tab"
                aria-selected={tab === item.key}
                /* 脚本页首次进入前它还不存在，指向一个没有的 id 是无效引用 —— 建好之后再挂上 */
                aria-controls={
                  item.key === 'script' && !scriptReady ? undefined : `hook-panel-${item.key}`
                }
                /* 只有当前页签可 Tab 到（ARIA 惯例：Tab 键离开整组，组内用方向键走） */
                tabIndex={tab === item.key ? 0 : -1}
                className={`hook-tab${tab === item.key ? ' is-active' : ''}${
                  item.key === 'script' && scriptBlocked ? ' has-error' : ''
                }`}
                onClick={() => selectTab(item.key)}>
                {t(item.label)}
                {item.key === 'script' && scriptBlocked && (
                  <span className="hook-tab-dot" aria-hidden="true" />
                )}
              </button>
            ))}
          </div>
          <div className="hook-enable">
            <span className={`hook-enable-text${enabled ? ' is-on' : ''}`}>
              {enabled ? t('已启用') : t('未启用')}
            </span>
            <Toggle
              size="sm"
              checked={enabled}
              onChange={setEnabled}
              ariaLabel={t('启用')}
              title={
                enabled
                  ? t('保存后，下一次模型请求就会跑它（引擎每次请求都重读清单，不用重启）。')
                  : t('先保存但不挂到请求上，随时可以打开。')
              }
            />
          </div>
        </div>

        {/* ── 基本信息：这个插件是什么（清单字段 + 挂载点） ── */}
        <div
          className="hook-tab-panel"
          role="tabpanel"
          id="hook-panel-basic"
          aria-labelledby="hook-tab-basic"
          hidden={tab !== 'basic'}>
          <div className="hook-form-grid">
            <div className="form-group">
              <label htmlFor="hook-id">{t('插件 id')}</label>
              <input
                id="hook-id"
                ref={idRef}
                type="text"
                spellCheck={false}
                value={id}
                disabled={isEdit}
                /* 新建时先落到 id 上：它是这个插件的第一个也是唯一不可改的决定 */
                autoFocus={!isEdit}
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
            <div className="form-group is-wide">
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
            <div className="form-group">
              <label htmlFor="hook-timeout">{t('超时（ms）')}</label>
              <input
                id="hook-timeout"
                ref={timeoutRef}
                type="number"
                min={limits.minTimeoutMs}
                max={limits.maxTimeoutMs}
                value={timeoutMs}
                onChange={(e) => setTimeoutMs(Number(e.target.value))}
              />
              <p className="form-hint">
                {tpl('超出 $__min__–$__max__ ms 会被拒绝。', {
                  min: limits.minTimeoutMs,
                  max: limits.maxTimeoutMs,
                })}
              </p>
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
              <p className="form-hint">
                {t('屏蔽词 / 脱敏这类安全插件必须选「拦截」，否则脚本写坏就等于静默失效。')}
              </p>
            </div>
          </div>

          {/* 挂载点多选：一个插件一份脚本，可以同时挂在多个点上（每个点调自己的入口函数） */}
          <section className="hook-section">
            <div className="hook-section-head">
              <h4>{t('挂载点')}</h4>
              <span className="hook-editor-muted" title={dir}>
                {tpl('脚本文件：$__file__', { file: scriptFile })}
              </span>
            </div>
            <div className="hook-points" ref={pointsRef}>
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
        </div>

        {/* ── 脚本：这个插件做什么（正文 + 模板 + 诊断） ── */}
        {scriptReady && (
          <div
            className="hook-tab-panel is-script"
            role="tabpanel"
            id="hook-panel-script"
            aria-labelledby="hook-tab-script"
            hidden={tab !== 'script'}>
            {/* 一行搞定「用什么模板」和「放大编辑」：模板是次要动作（chip），全屏贴右边缘 */}
            <div className="hook-script-bar">
              <div className="hook-templates">
                <span className="hook-templates-label">{t('模板')}</span>
                {HOOK_TEMPLATES.map((template, index) => (
                  <button
                    type="button"
                    key={template.title}
                    className="hook-template-btn"
                    title={t(template.description)}
                    onClick={() => applyTemplate(index)}>
                    {t(template.title)}
                  </button>
                ))}
              </div>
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
            <CodeEditor
              value={script}
              onChange={(next) => {
                setScript(next)
                // 一改就把上次的编译诊断清掉：那是「上一版」的结论，留着只会误导
                setCompileDiagnostics((prev) => (prev.length > 0 ? [] : prev))
              }}
              language={HOOK_SCRIPT_LANGUAGE}
              /* 页签里没有两栏了，编辑器可以长一点；窗口矮时跟视口收，不至于把弹窗撑出屏幕 */
              height="clamp(300px, 46vh, 560px)"
              readOnly={loadingScript}
              ariaLabel={t('脚本')}
              suggest
              /* 真实 TS 语言服务：类型错误直接标红线（懒加载，只在本编辑器打开期间生效） */
              typeCheck
              onMarkers={(markers) => setTypeErrors(countErrorMarkers(markers))}
              fullscreen={scriptFullscreen}
              onFullscreenChange={setScriptFullscreen}
              /* Ctrl/Cmd+S 与全屏工具条上的「保存」都走同一条保存链路（校验 → 清单 → 正文） */
              onSave={() => {
                if (!saving && !loadingScript) void handleSave()
              }}
            />
            {/* 状态条：类型诊断（编辑器算的）与编译诊断（后端 oxc 算的）分两行，语义不同不能混 */}
            <div className="hook-script-status">
              <span
                className={`hook-script-status-item${typeErrors > 0 ? ' is-error' : ''}`}
                aria-live="polite">
                {typeErrors > 0
                  ? tpl('$__n__ 处类型错误', { n: typeErrors })
                  : t('类型检查：没有问题')}
              </span>
              {/* 该实现哪几个入口函数，由上一页勾的挂载点决定 —— 在这里再说一遍，省得来回切 */}
              {selectedEntries.length > 0 && (
                <span className="hook-script-status-item is-muted">
                  {tpl('入口函数：$__fn__', { fn: selectedEntries.join(' · ') })}
                </span>
              )}
              {scriptLegacy && (
                <span className="hook-script-status-item is-muted">
                  {t('这个脚本还是旧版 .js，保存后会写成 .ts')}
                </span>
              )}
            </div>
            {compileDiagnostics.length > 0 && (
              <ul className="hook-script-diags">
                {compileDiagnostics.map((diag) => (
                  <li key={`${diag.line}:${diag.column}:${diag.message}`}>
                    {tpl('第 $__line__ 行第 $__column__ 列：$__message__', {
                      line: diag.line,
                      column: diag.column,
                      message: diag.message,
                    })}
                  </li>
                ))}
              </ul>
            )}
            <p className="form-hint">
              {t(
                '脚本是 TypeScript：类型错误会当场标红，保存时后端再编译一遍（编译不过是不会落盘的，磁盘上仍是上一版）。运行时只有 virlen.* 这组原生接口（hash / base64 / uuid / time / readText / fetch）—— 没有 fs、没有定时器、没有 DOM。',
              )}
            </p>
          </div>
        )}
      </div>
    </Modal>
  )
}
