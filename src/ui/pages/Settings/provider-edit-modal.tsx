/**
 * provider-edit-modal — Provider 编辑 / 添加表单。纯 UI 组件，不依赖 store，通过 props 传值。
 * 表单按「基础信息 / 模型 / 高级设置」三段分组；必填项、禁用原因与校验错误均就近提示。
 */
import { useCallback, useEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import {
  DndContext,
  DragOverlay,
  KeyboardSensor,
  PointerSensor,
  closestCenter,
  useSensor,
  useSensors,
  type Announcements,
  type DragEndEvent,
  type DragStartEvent,
} from '@dnd-kit/core'
import {
  SortableContext,
  rectSortingStrategy,
  sortableKeyboardCoordinates,
} from '@dnd-kit/sortable'
import Modal from '@/ui/components/shared/Modal'
import type { ModelInfo, ProviderConfig, ProviderType } from '@/types'
import './provider-edit-modal.scss'
import { showToast } from '@/ui/components/shared/Toast'
import { t, tpl } from '@/ui/i18n'
import PwdShow from '@/ui/components/icons/pwdShow'
import PwdHide from '@/ui/components/icons/pwdHide'
import Select from '@/ui/components/shared/Select'
import { openUrl } from '@tauri-apps/plugin-opener'
import { isURL } from '@/utils/common'
import { fetchProviderModels } from '@/services/provider-health-service'
import { providerService } from '@/services/provider-service'
import {
  reasoningEffortUnion,
  defaultReasoningEffortList,
  sortReasoningEfforts,
} from '@/domain/provider/catalog'
import { protocolLabel } from '@/ui/constants/providerVocabulary'
import { dedupeModels, moveVisibleItem } from '@/domain/provider/model-order'
import DragSvg from '@/ui/components/icons/DragSvg'
import ModelTag from './model-tag'

/**
 * 拖动排序的朗读文案（dnd-kit 只提供英文默认值）。
 * 写成「取用时才调 t」的函数：界面切语言后无需重建上下文。
 */
const SORT_ANNOUNCEMENTS: Announcements = {
  onDragStart: ({ active }) =>
    tpl('已拿起 $__model__，用方向键移动，回车放下，Esc 取消', {
      model: String(active.id),
    }),
  onDragOver: ({ active, over }) =>
    over
      ? tpl('$__model__ 移到 $__over__ 的位置', {
          model: String(active.id),
          over: String(over.id),
        })
      : tpl('$__model__ 已离开列表', { model: String(active.id) }),
  onDragEnd: ({ active }) =>
    tpl('已放下 $__model__', { model: String(active.id) }),
  onDragCancel: ({ active }) =>
    tpl('已取消排序，$__model__ 回到原位', { model: String(active.id) }),
}

/**
 * 老数据迁移：只有单个 reasoningEffort 时，候选项用默认基础档位 + 该单值合成，
 * 保证已配置的默认值在下拉里选得中。
 */
function migrateReasoningEffortList(
  reasoningEffort?: string,
  list?: string[],
): string[] {
  if (list && list.length > 0) return [...list]
  const base = [...defaultReasoningEffortList()]
  if (reasoningEffort && !base.includes(reasoningEffort)) {
    base.push(reasoningEffort)
  }
  return base
}

/**
 * 模型输入框是「搜索 + 添加」合一的：
 * 输入即过滤列表；文字与现有模型**不相等**时，回车 / 点「添加」才会真的添加
 * ——也正因为如此，添加按钮在那种时候才高亮（告诉用户回车会生效）。
 */
interface Props {
  visible: boolean
  onClose: () => void
  onSave: (config: {
    name: string
    type: ProviderType
    apiKey: string
    baseUrl: string
    models: ModelInfo[]
    templateName: any
    reasoningEffortList?: string[]
    reasoningEffort?: string
  }) => void
  template?: {
    templateName: string
    type: ProviderType
    label: string
    baseUrl: string
  }
  initialConfig?: {
    name: string
    templateName: string
    type: ProviderType
    apiKey: string
    baseUrl: string
    models: ModelInfo[]
    reasoningEffortList?: string[]
    reasoningEffort?: string
  }
}

export default function ProviderEditModal({
  visible,
  onClose,
  onSave,
  template,
  initialConfig,
}: Props) {
  const isEdit = !!initialConfig

  const [label, setLabel] = useState('')
  const [templateName, setTemplateName] = useState('')
  const [type, setType] = useState('')
  const [apiKey, setApiKey] = useState('')
  const [baseUrl, setBaseUrl] = useState('')
  const [showKey, setShowKey] = useState(false)
  const [models, setModels] = useState<ModelInfo[]>([])
  const [modelInput, setModelInput] = useState('')
  /** 待批量删除的模型（草稿态：保存前的任何删除都不会落库） */
  const [selectedModels, setSelectedModels] = useState<string[]>([])
  const [fetching, setFetching] = useState(false)
  const [reasoningEffortList, setReasoningEffortList] = useState<string[]>([])
  const [reasoningEffort, setReasoningEffort] = useState('')
  const [baseUrlError, setBaseUrlError] = useState('')
  useEffect(() => {
    if (visible) {
      if (initialConfig) {
        setLabel(initialConfig.name)
        setType(initialConfig.type)
        setApiKey(initialConfig.apiKey)
        setBaseUrl(initialConfig.baseUrl)
        setTemplateName(initialConfig.templateName)
        setModels(dedupeModels(initialConfig.models || []))
        setReasoningEffortList(
          migrateReasoningEffortList(
            initialConfig.reasoningEffort,
            initialConfig.reasoningEffortList,
          ),
        )
        setReasoningEffort(initialConfig.reasoningEffort || '')
      } else if (template) {
        setLabel(t(template.label))
        setType(template.type)
        setApiKey('')
        setBaseUrl(template.baseUrl)
        setTemplateName(template.templateName)
        setModels([])
        setReasoningEffortList([...defaultReasoningEffortList()])
        setReasoningEffort('')
      } else {
        // 无模板时默认 openai 类型
        setType('openai')
        setApiKey('')
        setBaseUrl('')
        setTemplateName('custom')
        setModels([])
        setReasoningEffortList([...defaultReasoningEffortList()])
        setReasoningEffort('')
      }
      setShowKey(false)
      setModelInput('')
      setSelectedModels([])
      setBaseUrlError('')
    }
  }, [visible, initialConfig, template])

  const isValid = label.trim() && type && (template || baseUrl.trim())

  /** 模板自带类型/地址时，这两个字段不可编辑（"自定义"除外） */
  const isTemplateFixed = templateName !== 'custom'

  /**
   * 输入框同时是检索词与待添加的模型 ID：
   * - 有内容就过滤列表（子串匹配，大小写不敏感）；
   * - 与现有模型**不完全相等**时才算「可添加」，回车 / 按钮都走这里。
   */
  const modelKeyword = modelInput.trim()
  const visibleModels = modelKeyword
    ? models.filter((m) => m.toLowerCase().includes(modelKeyword.toLowerCase()))
    : models
  const canAddModel = modelKeyword !== '' && !models.includes(modelKeyword)
  const allVisibleSelected =
    visibleModels.length > 0 && visibleModels.every((m) => selectedModels.includes(m))

  function addModel() {
    if (!canAddModel) return
    setModels([...models, modelKeyword])
    // 清掉输入框：它同时是检索词，留着会把刚添加的那条（以及其余模型）挡在视图外
    setModelInput('')
  }

  function removeModel(modelId: string) {
    setModels(models.filter((m) => m !== modelId))
    setSelectedModels(selectedModels.filter((m) => m !== modelId))
  }

  /** 点 chip 本体 = 选中 / 取消选中（不是删除；× 才是删） */
  function toggleModelSelection(modelId: string) {
    setSelectedModels(
      selectedModels.includes(modelId)
        ? selectedModels.filter((m) => m !== modelId)
        : [...selectedModels, modelId],
    )
  }

  function removeSelectedModels() {
    const picked = new Set(selectedModels)
    setModels(models.filter((m) => !picked.has(m)))
    setSelectedModels([])
  }

  // ===== 拖动排序（dnd-kit：pointer 事件，不依赖 HTML5 拖拽，见 §11.8）=====
  /** 拖动中的模型：只用于给 DragOverlay 画浮层，不参与 state 写回 */
  const [activeModel, setActiveModel] = useState<string | null>(null)
  /** 浮层宽度 = 拖动起手那一刻的格子宽（不手动固定，否则换列数就会跳一下） */
  const [overlayWidth, setOverlayWidth] = useState<number | null>(null)
  /**
   * 每个 chip 的 DOM 节点（按模型名）。
   * 浮层宽度在这里量：`event.active.rect.current.initial` 在立即激活时可能还是 `null`，
   * 退回 auto 会让浮层变成「按内容撑」的宽度（与本体不等宽，浮起来看着像另一个东西）。
   */
  const tagNodes = useRef(new Map<string, HTMLElement>())
  const registerTagNode = useCallback((model: string, node: HTMLElement | null) => {
    if (node) tagNodes.current.set(model, node)
    else tagNodes.current.delete(model)
  }, [])

  /**
   * 不设距离阈值：手柄本来就没有点击动作，按下就该直接拿起来（要拖动才出现浮层的话，
   * 第一下手感是「按下去没反应」）。空格 / 回车键盘拿起的路径不受影响。
   */
  const sensors = useSensors(
    useSensor(PointerSensor),
    useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates }),
  )

  function handleDragStart(event: DragStartEvent) {
    const id = String(event.active.id)
    setActiveModel(id)
    const node = tagNodes.current.get(id)
    setOverlayWidth(
      node?.getBoundingClientRect().width ||
        event.active.rect.current.initial?.width ||
        null,
    )
  }

  function handleDragEnd(event: DragEndEvent) {
    setActiveModel(null)
    setOverlayWidth(null)
    const { active, over } = event
    if (!over) return
    const next = moveVisibleItem(models, visibleModels, String(active.id), String(over.id))
    if (next) setModels(next)
  }

  function handleDragCancel() {
    setActiveModel(null)
    setOverlayWidth(null)
  }

  /**
   * 全选 / 取消全选只作用于**当前筛选结果**（与工具白名单同一口径）。
   * 反过来说：输入框为空时就等于全选全部。
   */
  function toggleAllVisibleModels() {
    const visible = new Set(visibleModels)
    setSelectedModels(
      allVisibleSelected
        ? selectedModels.filter((m) => !visible.has(m))
        : [...new Set([...selectedModels, ...visibleModels])],
    )
  }

  /** 切换推理强度候选项（多选）；取消勾选时同步清掉失效的默认值 */
  function toggleReasoningEffort(val: string) {
    if (reasoningEffortList.includes(val)) {
      setReasoningEffortList(reasoningEffortList.filter((v) => v !== val))
      if (reasoningEffort === val) setReasoningEffort('')
    } else {
      setReasoningEffortList([...reasoningEffortList, val])
    }
  }

  // 编辑模式下：当外部 stores 更新了 models 时同步到弹窗内部 state
  useEffect(() => {
    if (isEdit && initialConfig?.models?.length) {
      setModels(dedupeModels(initialConfig.models))
    }
  }, [isEdit, initialConfig?.models?.length])

  function handleSave() {
    if (!isValid) return
    setBaseUrlError('')
    if (!baseUrl.trim()) {
      const msg = t('请输入 API 地址')
      setBaseUrlError(msg)
      showToast(msg)
      return
    }
    if (isURL(baseUrl.trim()) === false) {
      const msg = t('请输入正确的 API 地址')
      setBaseUrlError(msg)
      showToast(msg)
      return
    }
    onSave({
      name: label.trim(),
      type: type as ProviderType,
      apiKey: apiKey.trim(),
      baseUrl: baseUrl.trim(),
      models,
      templateName: templateName,
      reasoningEffortList:
        reasoningEffortList.length > 0
          ? sortReasoningEfforts(reasoningEffortList)
          : undefined,
      reasoningEffort: reasoningEffort || undefined,
    })
  }
  const onFetchModels = () => {
    if (!apiKey.trim()) {
      showToast(t('请输入 API Key'))
      return
    }
    const config: ProviderConfig = {
      name: label.trim(),
      type: type as ProviderType,
      apiKey: apiKey.trim(),
      baseUrl: baseUrl.trim(),
      models,
      reasoningEffortList:
        reasoningEffortList.length > 0 ? reasoningEffortList : undefined,
      reasoningEffort: reasoningEffort || undefined,
      templateName: templateName as any,
      id: initialConfig ? initialConfig.name : `temp-${templateName}`,
      enabled: true,
      // 仅用于拉取模型列表的临时配置：时间戳无实际语义，但类型上必须是 number
      createdAt: Date.now(),
      updatedAt: Date.now(),
    }
    // 走 Rust 命令（第三方网关常常不回 CORS 头，webview 里 fetch 会被拦）—— 见 provider-health-service
    setFetching(true)
    fetchProviderModels(config)
      .then((fetchedModels) => {
        // 上游网关会回重复 id（真机：`cn:hy4flash` 两次）→ 保序去重，否则 key={m} 撞车
        const uniqueModels = dedupeModels(fetchedModels)
        setModels(uniqueModels)
        // 换了一批模型：旧的选择 / 输入框里那个待添加的 ID 都可能已经过时
        setSelectedModels([])
        setModelInput('')
        // 拉取是异步的（按钮上只有一个转圈）：结果必须明确回报一声，
        // 否则用户看不出「到底是拉到了 0 个，还是自己没点到」
        showToast(
          uniqueModels.length > 0
            ? tpl('已获取 $__count__ 个模型', { count: uniqueModels.length })
            : t('未获取到模型，请检查 API Key 与地址'),
          uniqueModels.length > 0 ? 2500 : 4000,
        )
      })
      .catch((e) => {
        console.error('获取失败:', e.message || e.toString())
        showToast(
          tpl('获取失败: $__error__', { error: e.message || e.toString() }),
          3000,
        )
      })
      .finally(() => {
        setFetching(false)
      })
  }
  const currentTemplate = providerService
    .getDefaultProviderList()
    .find((t) => t.templateName === templateName)
  const allowTypeList = currentTemplate?.allowTypeList || []

  // 当模板切换时自动更新 type 和 baseUrl
  useEffect(() => {
    if (currentTemplate && !initialConfig) {
      // 仅新建时自动填充
      const tmplType = currentTemplate.type
      setType(tmplType)
      // 查找当前 type 对应的 baseUrl
      if (allowTypeList.length > 0) {
        const matched = allowTypeList.find((t) => t.type === tmplType)
        if (matched) setBaseUrl(matched.baseUrl)
      } else {
        setBaseUrl(currentTemplate.baseUrl)
      }
      setReasoningEffortList([...defaultReasoningEffortList()])
      setReasoningEffort('')
    }
  }, [templateName])

  return (
    <Modal
      visible={visible}
      title={isEdit ? t('编辑模型服务') : t('添加模型服务')}
      onClose={onClose}
      width={`min(94vw, 1000px)`}
      closeOnClickOutside={false}
      move
      footer={
        <div className="provider-edit-footer">
          {!isValid && (
            <span className="form-footer-hint">
              {t('请填写必填项（名称、API 地址）后保存')}
            </span>
          )}
          <button className="btn-cancel" onClick={onClose}>
            {t('取消')}
          </button>
          <button
            className="btn-confirm"
            onClick={handleSave}
            disabled={!isValid}>
            {isEdit ? t('保存') : t('添加')}
          </button>
        </div>
      }>
      <div className="provider-edit-form">
        <section className="form-section">
          <h4 className="form-section-title">{t('基础信息')}</h4>

          <div className="form-grid">
            <div className="form-group">
              <label htmlFor="pe-name">
                {t('名称')}
                <span className="required" aria-hidden="true">
                  *
                </span>
              </label>
              <input
                id="pe-name"
                type="text"
                value={label}
                onChange={(e) => setLabel(e.target.value)}
                placeholder={t('例如：我的 DeepSeek')}
                autoComplete="off"
              />
            </div>

            <div className="form-group">
              <label>{t('接口协议')}</label>
              {allowTypeList.length > 0 ? (
                <Select
                  value={type}
                  onChange={(v) => {
                    setType(v)
                    const baseUrl =
                      allowTypeList.find((t) => t.type === v)?.baseUrl || ''
                    setBaseUrl(baseUrl)
                  }}
                  options={allowTypeList.map((opt) => ({
                    value: opt.type,
                    label: protocolLabel(opt.type),
                  }))}
                  width="100%"
                />
              ) : (
                <Select
                  value={type}
                  onChange={(v) => setType(v)}
                  disabled={isTemplateFixed}
                  options={[
                    { value: 'openai', label: protocolLabel('openai') },
                    // Responses API 是独立协议（端点 / 请求体 / 事件名都不同），不是 chat/completions 的开关
                    { value: 'responses', label: protocolLabel('responses') },
                    { value: 'anthropic', label: protocolLabel('anthropic') },
                    { value: 'gemini', label: protocolLabel('gemini') },
                  ]}
                  width="100%"
                />
              )}
              {isTemplateFixed && (
                <span className="form-hint">
                  {t('由服务商模板预置，不可修改')}
                </span>
              )}
            </div>
          </div>

          <div className="form-group">
            <label htmlFor="pe-baseurl">
              {t('API 地址')}
              {!isTemplateFixed && (
                <span className="required" aria-hidden="true">
                  *
                </span>
              )}
            </label>
            <div className="api-input-wrapper">
              <input
                id="pe-baseurl"
                type="text"
                value={baseUrl}
                onChange={(e) => {
                  setBaseUrl(e.target.value)
                  if (baseUrlError) setBaseUrlError('')
                }}
                placeholder="https://api.openai.com/v1"
                disabled={isTemplateFixed}
                autoComplete="off"
                aria-invalid={!!baseUrlError}
              />
              {currentTemplate?.officialLink && (
                <button
                  type="button"
                  className="link"
                  onClick={() => {
                    openUrl(currentTemplate.officialLink!)
                  }}>
                  {t('服务商网址')}
                </button>
              )}
            </div>
            {baseUrlError && (
              <span className="field-error" role="alert">
                {baseUrlError}
              </span>
            )}
            {isTemplateFixed && (
              <span className="form-hint">
                {t('由服务商模板预置，不可修改')}
              </span>
            )}
          </div>

          <div className="form-group">
            <label htmlFor="pe-apikey">{t('API Key')}</label>
            <div className="input-with-action">
              <input
                id="pe-apikey"
                type={showKey ? 'text' : 'password'}
                value={apiKey}
                onChange={(e) => setApiKey(e.target.value)}
                placeholder="xx-..."
                autoComplete={showKey ? 'off' : 'new-password'}
              />
              <button
                type="button"
                className={`toggle-vis ${showKey ? 'active' : ''}`}
                onClick={() => setShowKey(!showKey)}
                title={showKey ? t('隐藏') : t('显示')}
                aria-label={showKey ? t('隐藏') : t('显示')}>
                {showKey ? <PwdShow fill="currentColor" /> : <PwdHide fill="currentColor" />}
              </button>
            </div>
          </div>
        </section>

        <section className="form-section">
          <div className="form-group">
            {/*
             * 表头行右侧常驻：全选与选中态操作都放这里（不在列表里）——
             * 弹窗高度不能因为「选了东西」而跳一下（那是明显的体验缺陷）。
             */}
            <div className="row">
              <label htmlFor="pe-model-input">
                {t('模型')}
                {models.length > 0 && (
                  <>
                    <span className="model-count">
                      {tpl('共 $__count__ 个', { count: models.length })}
                    </span>
                    {/* 「已选」跟在「共」后面：两个都是计数，拆到两侧会让视线来回跳；
                        右侧只留动作，也避免了整行因选中而重新洗牌 */}
                    {selectedModels.length > 0 && (
                      <span className="model-selection-count" role="status">
                        {tpl('已选 $__count__ 个', { count: selectedModels.length })}
                      </span>
                    )}
                  </>
                )}
              </label>
              <div className="model-row-actions">
                {/* 顺序：列表级动作（全选）→ 危险动作（删除所选）→ 退出（取消选择），
                    危险动作夹在两个中性动作之间最容易误点 */}
                <button
                  type="button"
                  className="clear model-select-all"
                  onClick={toggleAllVisibleModels}
                  disabled={visibleModels.length === 0}
                  title={t('仅作用于当前筛选结果')}>
                  {allVisibleSelected ? t('取消全选') : t('全选')}
                </button>
                {selectedModels.length > 0 && (
                  <>
                    <button
                      type="button"
                      className="model-bulk-remove"
                      onClick={removeSelectedModels}>
                      {t('删除所选')}
                    </button>
                    <button
                      type="button"
                      className="clear"
                      onClick={() => setSelectedModels([])}>
                      {t('取消选择')}
                    </button>
                  </>
                )}
              </div>
            </div>

            {/*
             * 一个输入框干两件事：输入即筛选，文字不是现有模型就能回车添加。
             * 右侧两个动作跟它同一行，列表本身只有网格（高度封顶，模型再多也不拉高弹窗）。
             */}
            <div className="model-input-row">
              <input
                id="pe-model-input"
                type="text"
                value={modelInput}
                onChange={(e) => setModelInput(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key !== 'Enter') return
                  e.preventDefault()
                  addModel()
                }}
                placeholder={t('搜索模型，或输入新模型 ID 后回车添加')}
                autoComplete="off"
              />
              <button
                type="button"
                className={`model-add-btn${canAddModel ? ' is-ready' : ''}`}
                onClick={addModel}
                disabled={!canAddModel}
                title={
                  canAddModel
                    ? tpl('添加到列表：$__model__', { model: modelKeyword })
                    : t('与已有模型完全相同，无需添加')
                }>
                {t('添加')}
              </button>
              <button
                type="button"
                className={`fetch-models-btn${fetching ? ' is-busy' : ''}`}
                onClick={onFetchModels}
                disabled={fetching}
                aria-busy={fetching}>
                {fetching ? t('获取中...') : t('自动获取模型列表')}
              </button>
            </div>

            {/*
             * 拖动排序的容器：`items` 给的是**当前可见子集**，所以过滤后再拖
             * 只会在这些模型原本占的位置之间互换，其余模型一个不动（见 domain/provider/model-order）。
             * DragOverlay 必须 portal 到 body：这里外层 `overflow: hidden` + 内层滚动，
             * 浮层留在容器里会被裁掉（与标签拖拽同一个坑，§11.54 ④）。
             */}
            <DndContext
              sensors={sensors}
              collisionDetection={closestCenter}
              accessibility={{ announcements: SORT_ANNOUNCEMENTS }}
              onDragStart={handleDragStart}
              onDragEnd={handleDragEnd}
              onDragCancel={handleDragCancel}>
              <div className="model-list-section">
                <SortableContext items={visibleModels} strategy={rectSortingStrategy}>
                  <div
                    className={`model-list-tags${
                      visibleModels.length === 0 ? ' is-empty' : ''
                    }`}>
                    {/* 一个模型都没有：直接把获取动作摆在中间 —— 空列表时用户唯一想做的事就是拉一批下来，
                        而「暂未添加模型」只是一句描述，读完还得自己回去找上面的按钮 */}
                    {models.length === 0 && (
                      <div className="model-empty">
                        <button
                          type="button"
                          className={`fetch-models-btn${fetching ? ' is-busy' : ''}`}
                          onClick={onFetchModels}
                          disabled={fetching}
                          aria-busy={fetching}>
                          {fetching ? t('获取中...') : t('自动获取模型列表')}
                        </button>
                      </div>
                    )}
                    {models.length > 0 && visibleModels.length === 0 && (
                      <span className="model-empty">
                        {tpl('没有匹配「$__kw__」的模型', { kw: modelKeyword })}
                      </span>
                    )}
                    {visibleModels.map((m) => (
                      <ModelTag
                        key={m}
                        model={m}
                        selected={selectedModels.includes(m)}
                        onToggleSelect={() => toggleModelSelection(m)}
                        onRemove={() => removeModel(m)}
                        registerNode={registerTagNode}
                      />
                    ))}
                  </div>
                </SortableContext>
              </div>

              {createPortal(
                <DragOverlay dropAnimation={null} style={{ width: overlayWidth ?? undefined }}>
                  {activeModel ? (
                    <div className="model-tag is-overlay">
                      <span className="model-tag-grip" aria-hidden="true">
                        <DragSvg />
                      </span>
                      <span className="model-tag-pick">
                        <span className="model-tag-name">{activeModel}</span>
                      </span>
                    </div>
                  ) : null}
                </DragOverlay>,
                document.body,
              )}
            </DndContext>
          </div>
        </section>

        <section className="form-section">
          <div className="form-group">
            <label>{t('推理强度候选项')}</label>
            <div className="effort-checkbox-list">
              {reasoningEffortUnion().map((val) => (
                <label
                  key={val}
                  className={`effort-checkbox ${reasoningEffortList.includes(val) ? 'checked' : ''}`}>
                  <input
                    type="checkbox"
                    checked={reasoningEffortList.includes(val)}
                    onChange={() => toggleReasoningEffort(val)}
                  />
                  {val}
                </label>
              ))}
            </div>
            <span className="form-hint">
              {t('勾选该服务商实际支持的档位，聊天界面里只能从勾选值中切换')}
            </span>
          </div>

          {reasoningEffortList.length > 0 && (
            <div className="form-group">
              <label>{t('默认推理强度')}</label>
              <Select
                value={reasoningEffort}
                onChange={(v) => setReasoningEffort(v)}
                options={[
                  { value: '', label: t('默认（不设置）') },
                  ...reasoningEffortList.map((val) => ({
                    value: val,
                    label: val,
                  })),
                ]}
                width="100%"
              />
              <span className="form-hint">
                {t('对话里没单独切换时，用这个默认值')}
              </span>
            </div>
          )}
        </section>
      </div>
    </Modal>
  )
}
