/**
 * model-tag — 模型列表里的一个可排序项（拖动柄 + 选中 + 删除）。
 *
 * 为什么拖动柄是**独立按钮**而不是整块 chip：chip 本体已经有两个动作（点=选中、×=删除），
 * 再让整块可拖会让「点一下」变成赌博（拖没拖起来取决于手抖了几像素）。
 * 柄常驻但低对比（不加宽、不改变布局），hover / 聚焦才提亮。
 *
 * ⚠️ 排序用 dnd-kit（pointer 事件）而**不是** SortableJS：本项目 `dragDropEnabled: true`，
 *    页面收不到 HTML5 drag / drop，基于原生拖拽的库在这里一次也不会触发（见 §11.8 / §11.54 ⑧）。
 */
import type {
  DraggableAttributes,
  DraggableSyntheticListeners,
} from '@dnd-kit/core'
import { useSortable } from '@dnd-kit/sortable'
import { CSS } from '@dnd-kit/utilities'
import { useCallback } from 'react'
import DragSvg from '@/ui/components/icons/DragSvg'
import { t, tpl } from '@/ui/i18n'

interface Props {
  model: string
  selected: boolean
  onToggleSelect: () => void
  onRemove: () => void
  /** 上报自己的 DOM 节点：宿主要按它量浮层宽度（见 provider-edit-modal 的 `tagNodes`） */
  registerNode: (model: string, node: HTMLElement | null) => void
}

export default function ModelTag({
  model,
  selected,
  onToggleSelect,
  onRemove,
  registerNode,
}: Props) {
  const {
    attributes,
    listeners,
    setNodeRef,
    transform,
    transition,
    isDragging,
  } = useSortable({ id: model })

  // 两件事一个 ref：dnd-kit 要节点做测量 / 位移，宿主要节点量宽度。
  // 用 useCallback 固化，否则每次渲染都会先 null 再重新挂（地图被无故清空一次）。
  const setRefs = useCallback(
    (node: HTMLDivElement | null) => {
      setNodeRef(node)
      registerNode(model, node)
    },
    [setNodeRef, registerNode, model],
  )

  return (
    <div
      ref={setRefs}
      className={`model-tag${selected ? ' is-selected' : ''}${
        isDragging ? ' is-dragging' : ''
      }`}
      // 拖动预览由 DragOverlay 承担，本体只做位移动画（它自己的 transform 负责让位）
      style={{ transform: CSS.Transform.toString(transform), transition }}>
      <ModelGrip attributes={attributes} listeners={listeners} model={model} />
      {/* 模型 ID 等宽单行：长短不一时仍能按列扫过去；全名放 title */}
      <button
        type="button"
        className="model-tag-pick"
        aria-pressed={selected}
        title={tpl('选中 $__model__', { model })}
        onClick={onToggleSelect}>
        <span className="model-tag-name">{model}</span>
      </button>
      <button
        type="button"
        className="model-tag-remove"
        onClick={onRemove}
        title={t('移除模型')}
        aria-label={tpl('移除模型 $__model__', { model })}>
        ×
      </button>
    </div>
  )
}

/**
 * 拖动柄。`attributes` / `listeners` 由 dnd-kit 提供：
 * 前者带 `role="button"` / `tabIndex` / 无障碍播报关联，后者是 PointerSensor 的事件；
 * 键盘排序（空格拿起 → 方向键移动 → 回车放下）也挂在这个柄上，所以它必须可聚焦。
 */
function ModelGrip({
  attributes,
  listeners,
  model,
}: {
  attributes: DraggableAttributes
  listeners?: DraggableSyntheticListeners
  model: string
}) {
  return (
    <button
      type="button"
      className="model-tag-grip"
      {...attributes}
      {...listeners}
      title={t('拖动排序（或用上下方向键）')}
      aria-label={tpl('拖动排序 $__model__', { model })}>
      <DragSvg />
    </button>
  )
}
