/**
 * model-switcher — 模型切换下拉
 * 从 settingsState 读取 providers，从 store 获取当前会话的模型
 *
 * 供应商 / 模型一多（「自动获取」一次就是几十上百个模型）时靠滚动找是不可用的，
 * 所以面板顶部固定一条检索框：输入即过滤（同时命中供应商名与模型名），
 * 键盘 ↑↓ 移动高亮、Enter 选中。过滤与「一维序列」的换算见 ./model-options。
 *
 * 两种视图（检索框右侧的图标按钮切换，选择记在 localStorage）：
 * - 列表：一行一个模型，适合「记得名字、按供应商往下找」；
 * - 标签：每个模型是一个 chip，横向铺开自动换行，面板同时放大一档（更宽更高）——
 *   短模型名不再各占一整行，同一屏能扫到的模型多出几倍。
 */
import { useState, useRef, useEffect } from 'react'
import type { KeyboardEvent as ReactKeyboardEvent } from 'react'
import { observer } from 'mobx-react-lite'
import { settingsState, sessionStore, chatState } from '@/ui/store'
import DropDownSvg from '@/ui/components/icons/DropDownSvg'
import SearchSvg from '@/ui/components/icons/SearchSvg'
import CloseSvg from '@/ui/components/icons/CloseSvg'
import GridViewSvg from '@/ui/components/icons/GridViewSvg'
import ListViewSvg from '@/ui/components/icons/ListViewSvg'
import { t, tpl } from '@/ui/i18n'
import { filterModelOptions } from './model-options'
import './model-switcher.scss'

/** `.dropdown-provider-header` 的高度：它 sticky 在列表顶部，会盖住一条可视区 */
const STICKY_HEADER_H = 30

/** 面板视图：两档，无第三态（取值不认识就回落到列表） */
type ViewMode = 'list' | 'chips'
const VIEW_STORAGE_KEY = '_model_switcher_view'

function readViewMode(): ViewMode {
  try {
    return localStorage.getItem(VIEW_STORAGE_KEY) === 'chips' ? 'chips' : 'list'
  } catch {
    // 存储被禁用时读会抛：偏好拿不到就用默认视图，不该拦住整个面板
    return 'list'
  }
}

function saveViewMode(mode: ViewMode) {
  try {
    localStorage.setItem(VIEW_STORAGE_KEY, mode)
  } catch {
    // 存不下只是「下次回到默认视图」，不影响本次切换
  }
}

function ModelSwitcher() {
  const [open, setOpen] = useState(false)
  /** 面板视图（持久化）：标签视图的宽度 / 高度与行内布局都跟着它变 */
  const [view, setView] = useState<ViewMode>(readViewMode)
  /** 检索关键词（只作用于本面板，不进任何 store） */
  const [keyword, setKeyword] = useState('')
  /** 键盘光标：`filtered.flat` 的下标，-1 = 无（鼠标悬停也会同步过来，高亮始终只有一条） */
  const [cursor, setCursor] = useState(-1)
  const containerRef = useRef<HTMLDivElement>(null)
  const listRef = useRef<HTMLDivElement>(null)
  const searchRef = useRef<HTMLInputElement>(null)
  // 当前选中项的 DOM 节点：每次打开列表都要把它滚进可视区（见下方 effect）
  const activeItemRef = useRef<HTMLButtonElement | null>(null)

  const isChipView = view === 'chips'

  const enabledProviders = settingsState.value.providers.filter(
    (p) => p.enabled,
  )

  const sessionId = chatState.value.currentSessionId
  const defaultModel = chatState.value.selectModel

  // 有会话时从 session 读取，无会话时从 defaultModel 读取
  const session = sessionId ? sessionStore.getSession(sessionId) : null
  const currentProviderId = sessionId
    ? session?.providerConfigId || ''
    : defaultModel?.providerConfigId
  const currentModelId = sessionId
    ? session?.modelId || ''
    : defaultModel?.modelId

  const currentProvider = enabledProviders.find(
    (p) => p.id === currentProviderId,
  )
  const currentModel = currentProvider?.models.find((m) => m === currentModelId)

  // 当前选中项在「全量序列」里的位置：打开面板时把光标落在这里，
  // 用户按一下 ↓ 就能从自己正在用的模型往下挑，而不是从第一家第一个开始。
  const currentIndex = filterModelOptions(enabledProviders, '').flat.findIndex(
    (o) => o.providerId === currentProviderId && o.model === currentModelId,
  )

  const filtered = filterModelOptions(enabledProviders, keyword)
  // 关键词为空且一个模型都没有时，不是「没匹配到」而是「各家都还没拉模型」，
  // 那种情况仍要按分组渲染（每组自带「暂无模型，请先获取模型列表」）
  const noMatch = keyword.trim() !== '' && filtered.flat.length === 0

  // 自动选中第一个可用模型（首次加载无默认值时）
  useEffect(() => {
    if (!defaultModel?.providerConfigId) {
      const firstProvider = enabledProviders.find((p) => p.models.length > 0)
      if (!firstProvider) return
      const firstModel = firstProvider.models[0]
      chatState.setValue('selectModel', {
        providerConfigId: firstProvider.id,
        modelId: firstModel,
      })
    }
  }, [])

  // 打开即聚焦检索框：省掉「先点开、再点一下输入框」这一步，
  // 键盘用户可以直接输入关键词。输入框随面板挂载，所以放在 effect 里。
  useEffect(() => {
    if (!open) return
    searchRef.current?.focus()
  }, [open])

  // 打开时把选中项滚到列表中间
  //
  // 为什么不能只靠 CSS：
  // - `.dropdown-list` 是 `overflow-y: auto` 的独立滚动容器，`scrollTop` 在列表**重新挂载**时
  //   （`open && …` 每次开都重新创建）恒为 0，于是选中项在 provider 多 / 模型多时永远停在
  //   可视区之外 —— 用户看到的是「一打开就是第一家的第一个模型」，而不是自己当前用的那个。
  // - 也不能用 `scrollIntoView()`：它会把**所有**祖先滚动容器一起滚（聊天输入框、侧栏都会
  //   跟着跳），列表向上弹出时还会连带滚整个页面。所以这里只在 `.dropdown-list` 自己的
  //   `scrollTop` 上算偏移。
  //
  // 偏移怎么算：**不要**用 `offsetTop` 相减 —— 选中项的 `offsetParent` 是 `.model-dropdown`
  // （`.dropdown-list` 没有定位），而 `.dropdown-list` 的 `offsetTop` 是「相对 dropdown 的
  // 内边距」，两者原点不同，减出来的值会多算或少算一段。用 `getBoundingClientRect()` 求差
  // 最省事：`active.top - list.top` 就是「选中项顶部在内容里的位置 − 当前已滚动量」，
  // 加上 `list.scrollTop` 就得到它相对**内容顶部**的偏移。
  //
  // 用 `useEffect`（不是 `useLayoutEffect`）：列表在挂载后才拿到布局；即便晚一帧也不会闪，
  // 因为这个 effect 在首帧绘制之前就跑完了。
  //
  // 依赖里带 `view`：切视图会把行高 / 换行全变一遍（chip 只有一行的一半高），
  // 不重算就会停在切之前那个滚位，选中项又跑出可视区。
  useEffect(() => {
    if (!open) return
    const list = listRef.current
    if (!list) return
    // 选中项可能不在列表里：它的 provider 被停用了（`enabledProviders` 过滤掉了）、或
    // `currentModelId` 指向一个已被删除的模型。此时前面根本没有机会看到列表，
    // 就停在列表顶端（`scrollTop = 0`）—— 与「没选中项」的观感一致。
    const active = activeItemRef.current
    if (!active || !list.contains(active)) {
      list.scrollTop = 0
      return
    }
    // 量不到布局（元素高 0 / 容器高 0，典型如测试环境的假 rect）时不动 —— 拿 0 当真值
    // 会算出一笔凭空位移，把列表滚到莫名其妙的位置。
    if (list.clientHeight === 0) return
    const itemHeight = active.offsetHeight
    if (itemHeight === 0) return
    const listRect = list.getBoundingClientRect()
    const itemRect = active.getBoundingClientRect()
    const itemTop = itemRect.top - listRect.top + list.scrollTop
    // 居中：上半的留白与下半的留白尽量相等，选中项落在能一眼看到的位置。
    // 首尾两项会自然贴边（浏览器会把 scrollTop 夹到 [0, scrollHeight - clientHeight]）。
    const target = itemTop - (list.clientHeight - itemHeight) / 2
    list.scrollTop = target > 0 ? target : 0
  }, [open, currentProviderId, currentModelId, view])

  function closeDropdown() {
    setOpen(false)
    setKeyword('')
    setCursor(-1)
  }

  function openDropdown() {
    setKeyword('')
    setCursor(currentIndex)
    setOpen(true)
  }

  /**
   * 切视图：关键词与光标位置都保留（用户往往正用关键词筛着再换视图看），
   * 焦点还给检索框 —— 否则焦点会留在按钮上，接着敲字就无效，↑↓ Enter 也不生效。
   */
  function toggleView() {
    const next: ViewMode = isChipView ? 'list' : 'chips'
    setView(next)
    saveViewMode(next)
    searchRef.current?.focus()
  }

  // 外部点击关闭
  useEffect(() => {
    if (!open) return
    function handleClickOutside(e: MouseEvent) {
      if (
        containerRef.current &&
        !containerRef.current.contains(e.target as Node)
      ) {
        closeDropdown()
      }
    }
    document.addEventListener('mousedown', handleClickOutside)
    return () => document.removeEventListener('mousedown', handleClickOutside)
  }, [open])

  // ESC 关闭（检索框有内容时由输入框自己先拦一层，见 handleSearchKeyDown）
  useEffect(() => {
    if (!open) return
    function handleEsc(e: KeyboardEvent) {
      if (e.key === 'Escape') {
        closeDropdown()
      }
    }
    document.addEventListener('keydown', handleEsc)
    return () => document.removeEventListener('keydown', handleEsc)
  }, [open])

  function handleSelect(providerId: string, modelId: string) {
    if (sessionId) {
      sessionStore.updateSession(sessionId, {
        providerConfigId: providerId,
        modelId,
      })
    } else {
      chatState.setValue('selectModel', {
        providerConfigId: providerId,
        modelId,
      })
    }
    closeDropdown()
  }

  /**
   * 光标移动只做「滚到看得见」，不做居中：每按一次方向键就把列表跳半屏，眼睛跟不住。
   * 不做虚拟列表，节点全在 DOM 里，因此可以直接查 —— 不必等这次 setState 渲染完。
   */
  function scrollCursorIntoView(index: number) {
    const list = listRef.current
    const el = list?.querySelector<HTMLElement>(`[data-model-index="${index}"]`)
    if (!list || !el) return
    if (list.clientHeight === 0 || el.offsetHeight === 0) return
    const listRect = list.getBoundingClientRect()
    const itemRect = el.getBoundingClientRect()
    const top = listRect.top
    const bottom = top + list.clientHeight
    // 向上滚时把 sticky 表头占掉的那条算进边界，否则高亮行会被表头压住
    if (itemRect.top < top + STICKY_HEADER_H) {
      list.scrollTop += itemRect.top - (top + STICKY_HEADER_H)
    } else if (itemRect.bottom > bottom) {
      list.scrollTop += itemRect.bottom - bottom
    }
  }

  function moveCursor(delta: number) {
    const total = filtered.flat.length
    if (total === 0) return
    const next =
      cursor < 0
        ? delta > 0
          ? 0
          : total - 1
        : Math.min(total - 1, Math.max(0, cursor + delta))
    setCursor(next)
    scrollCursorIntoView(next)
  }

  function changeKeyword(next: string) {
    setKeyword(next)
    // 关键词一变，光标回到第一条匹配项（可以立刻回车），列表回到顶部
    if (next.trim() === '') {
      setCursor(currentIndex)
    } else {
      const hits = filterModelOptions(enabledProviders, next).flat.length
      setCursor(hits > 0 ? 0 : -1)
    }
    if (listRef.current) listRef.current.scrollTop = 0
  }

  function handleSearchKeyDown(e: ReactKeyboardEvent<HTMLInputElement>) {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault()
      // 不让按键冒泡到聊天会话级快捷键（文本框外的全局处理）
      e.stopPropagation()
      moveCursor(e.key === 'ArrowDown' ? 1 : -1)
      return
    }
    if (e.key === 'Enter') {
      e.preventDefault()
      e.stopPropagation()
      const pick = filtered.flat[cursor] ?? filtered.flat[0]
      if (pick) handleSelect(pick.providerId, pick.model)
      return
    }
    if (e.key === 'Escape') {
      // 第一下只清关键词（多半是想重搜，别把面板一起关掉）；清空了再按才关
      e.stopPropagation()
      if (keyword) changeKeyword('')
      else closeDropdown()
    }
  }

  function getDisplayLabel(): { provider: string; model: string } {
    if (currentProvider && currentModel) {
      return {
        provider: currentProvider.name,
        model: currentModel,
      }
    }
    if (enabledProviders.length === 0) {
      return { provider: t('未配置'), model: t('请先添加模型服务') }
    }
    return { provider: t('选择模型'), model: t('点击选择') }
  }

  const label = getDisplayLabel()

  /**
   * 一个模型项：两种视图只差外壳 —— 列表是整行的 `.dropdown-model-item`，
   * 标签是自适应宽度的 `.dropdown-model-chip`。`data-model-index` / 光标态 / 选中态
   * 两处必须完全一致：键盘光标走的是 `flat` 上的一维下标，外壳一套就错位。
   */
  function renderModelItem(providerId: string, model: string, index: number) {
    const isActive = providerId === currentProviderId && model === currentModelId
    const stateClass = `${isActive ? ' active' : ''}${index === cursor ? ' is-cursor' : ''}`
    return (
      <button
        key={`${providerId}-${model}`}
        data-model-index={index}
        ref={isActive ? activeItemRef : undefined}
        className={`${isChipView ? 'dropdown-model-chip' : 'dropdown-model-item'}${stateClass}`}
        onMouseEnter={() => setCursor(index)}
        onClick={() => handleSelect(providerId, model)}
        title={model}>
        <span className="model-name">{model}</span>
        {isActive && <span className="check-mark">✓</span>}
      </button>
    )
  }

  return (
    <div className="model-switcher" ref={containerRef}>
      <button
        className={`model-switcher-trigger ${open ? 'open' : ''} ${!currentProviderId ? 'empty' : ''}`}
        onClick={() => (open ? closeDropdown() : openDropdown())}
        title={t('切换模型')}>
        {/* <div className="trigger-icon-wrap">
          {currentProvider && getProviderIcon(currentProvider.type, 16)}
        </div> */}
        <div className="trigger-labels">
          {/* <span className="trigger-provider">{label.provider}</span> */}
          <span className="trigger-model">{label.model}</span>
        </div>
        <DropDownSvg className="trigger-arrow" />
      </button>

      {open && (
        <div className={`model-dropdown${isChipView ? ' is-chip-view' : ''}`}>
          {enabledProviders.length === 0 ? (
            <div className="dropdown-empty">
              <p>{t('暂无可用模型服务')}</p>
              <p className="hint">{t('请先在设置中添加并启用模型服务')}</p>
            </div>
          ) : (
            <>
              <div className="dropdown-search">
                <div className="dropdown-search-field">
                  <SearchSvg className="dropdown-search-icon" fill="currentColor" />
                  <input
                    ref={searchRef}
                    type="text"
                    value={keyword}
                    onChange={(e) => changeKeyword(e.target.value)}
                    onKeyDown={handleSearchKeyDown}
                    placeholder={t('搜索模型或供应商')}
                    aria-label={t('搜索模型或供应商')}
                    autoComplete="off"
                    spellCheck={false}
                  />
                  {keyword && (
                    <button
                      type="button"
                      className="dropdown-search-clear"
                      onClick={() => {
                        changeKeyword('')
                        searchRef.current?.focus()
                      }}
                      title={t('清空输入')}
                      aria-label={t('清空输入')}
                      tabIndex={-1}>
                      <CloseSvg fill="currentColor" />
                    </button>
                  )}
                </div>
                {/* 视图切换：图标是「点下去会变成什么」（列表时给网格，标签时给列表） */}
                <button
                  type="button"
                  className={`dropdown-view-toggle${isChipView ? ' is-active' : ''}`}
                  onClick={toggleView}
                  title={isChipView ? t('切换为列表视图') : t('切换为标签视图')}
                  aria-label={isChipView ? t('切换为列表视图') : t('切换为标签视图')}
                  aria-pressed={isChipView}>
                  {isChipView ? <ListViewSvg /> : <GridViewSvg />}
                </button>
              </div>

              <div className="dropdown-list" ref={listRef}>
                {noMatch ? (
                  <div className="dropdown-no-match">
                    {tpl('没有匹配「$__kw__」的模型', { kw: keyword.trim() })}
                  </div>
                ) : (
                  filtered.groups.map((group) => {
                    return (
                      <div key={group.providerId} className="dropdown-provider-group">
                        <div className="dropdown-provider-header">
                          <span className="provider-group-name">
                            {group.providerName}
                          </span>
                        </div>

                        {group.models.length === 0 ? (
                          <div className="dropdown-no-models">
                            {t('暂无模型，请先获取模型列表')}
                          </div>
                        ) : isChipView ? (
                          // 标签视图：chip 横向铺开、装不下自动换行（分组头仍 sticky）
                          <div className="dropdown-model-chips">
                            {group.models.map((model, i) =>
                              renderModelItem(group.providerId, model, group.start + i),
                            )}
                          </div>
                        ) : (
                          group.models.map((model, i) =>
                            renderModelItem(group.providerId, model, group.start + i),
                          )
                        )}
                      </div>
                    )
                  })
                )}
              </div>
            </>
          )}
        </div>
      )}
    </div>
  )
}

export default observer(ModelSwitcher)
