/**
 * workspace-display — 输入区左侧那枚「工作目录」按钮（文件夹名 + 下拉历史）。
 *
 * 左键：有会话 = 打开文件夹；无会话 = 选目录（写入「下一条新建会话」的目录）。
 * **右键**：两项 —— 切换工作目录 / 编辑器打开（用设置里的编辑器打开这个目录）。
 *
 * 两处刻意的边界：
 * 1. 有会话时的「换目录」只把路径交给父层（`onSwitchWorkspace`）：确认草稿、关掉旧目录的右侧标签、
 *    落库（core `agent::workspace`）都要用到 `ChatView` 一家的状态，本组件不碰；
 * 2. 目录的「编辑器打开」不走 `openFile`（那套模板带 `:${line}`，会把目录当成「第 0 行的文件」），
 *    走 `editorService.openDirectory`。
 */
import { useEffect, useRef, useState } from 'react'
import { openPath } from '@tauri-apps/plugin-opener'
import * as dialog from '@tauri-apps/plugin-dialog'
import { chatState } from '@/ui/store'
import { showToast } from '@/ui/components/shared/Toast'
import ContextMenu, { useContextMenu } from '@/ui/components/shared/ContextMenu'
import type { ContextMenuItem } from '@/ui/components/shared/ContextMenu'
import FolderSvg from '@/ui/components/icons/FolderSvg'
import DropDownSvg from '@/ui/components/icons/DropDownSvg'
import { t, tpl } from '@/ui/i18n'
import { editorService } from '@/services/editor-service'

export function WorkspaceDisplay({
  value,
  setValue,
  workspaces,
  onSwitchWorkspace,
}: {
  value?: string
  setValue: (v: string) => void
  /** 可用的历史工作目录（无会话时下拉切换） */
  workspaces?: string[]
  /**
   * 有会话时的「切换工作目录」：确认草稿 / 关旧目录的标签 / 落库都在父层
   *（右侧面板状态归 `ChatView` 一家所有，本组件不碰）。
   */
  onSwitchWorkspace?: (dir: string) => void | Promise<void>
}) {
  const sessionId = chatState.value.currentSessionId
  const [dropdownOpen, setDropdownOpen] = useState(false)
  const dropdownRef = useRef<HTMLDivElement>(null)
  const menu = useContextMenu()

  // 点击外部关闭下拉
  useEffect(() => {
    if (!dropdownOpen) return
    function handleClickOutside(e: MouseEvent) {
      if (
        dropdownRef.current &&
        !dropdownRef.current.contains(e.target as Node)
      ) {
        setDropdownOpen(false)
      }
    }
    document.addEventListener('mousedown', handleClickOutside)
    return () => document.removeEventListener('mousedown', handleClickOutside)
  }, [dropdownOpen])

  async function handleClick() {
    if (sessionId) {
      // 有会话 → 打开文件夹
      if (!value) return
      await openPath(value)
    } else {
      // 无会话 → 选择工作目录
      const dir = await pickDirectory()
      if (dir) setValue(dir)
    }
  }

  /** 弹目录选择器；取消 / 非 Tauri 环境返回 null（不改任何状态） */
  async function pickDirectory(): Promise<string | null> {
    try {
      const selected = await dialog.open({
        directory: true,
        multiple: false,
        defaultPath: value,
      })
      return selected ? selected.replace(/\\/g, '/') : null
    } catch {
      // 非 Tauri 环境忽略
      return null
    }
  }

  const label = value
    ? value.split('/').pop()?.split('\\').pop()
    : t('选择文件夹')

  /**
   * 右键菜单（左键仍然只做「打开 / 选择」）：两项 —— 换目录、用编辑器打开。
   * 「换目录」在有会话时交给父层（确认草稿 / 关旧标签 / 落库都在那边）。
   */
  const menuItems: ContextMenuItem[] = [
    {
      key: 'switch-workspace',
      label: t('切换工作目录'),
      onClick: async () => {
        const dir = await pickDirectory()
        if (!dir) return
        if (sessionId) await onSwitchWorkspace?.(dir)
        else setValue(dir)
      },
    },
    {
      key: 'open-in-editor',
      label: t('编辑器打开'),
      disabled: !value,
      onClick: async () => {
        if (!value) return
        const result = await editorService.openDirectory(value)
        if (!result.ok) {
          showToast(
            editorService.isEnabled()
              ? t('打开失败')
              : t('请先在「设置 → 编辑器」中启用「打开编辑器」'),
          )
        }
      },
    },
  ]

  const showDropdown = !sessionId && workspaces && workspaces.length > 0
  return (
    <div
      className={`workspace-display${dropdownOpen ? ' menu-open' : ''}`}
      ref={dropdownRef}
      onContextMenu={(e) => menu.openAt(e, undefined)}>
      <button
        className={`workspace-btn ${value ? 'has-path' : ''} ${showDropdown ? 'has-dropdown' : ''}`}
        onClick={handleClick}
        title={
          sessionId
            ? value
              ? tpl('打开工作目录：$__path__', { path: value })
              : t('此对话未设置工作目录')
            : value
              ? `${tpl('当前工作目录：$__path__', { path: value })}\n${t('点击更换')}`
              : t('点击选择工作目录')
        }
        type="button">
        <FolderSvg />
        {value && <span className="workspace-label">{label}</span>}
        {!value && <span className="workspace-placeholder">{label}</span>}
      </button>

      {/* 无会话时显示历史工作目录下拉按钮 */}
      {showDropdown && (
        <>
          <button
            className="workspace-dropdown-toggle"
            onClick={(e) => {
              e.stopPropagation()
              setDropdownOpen((prev) => !prev)
            }}
            title={t('切换历史工作目录')}
            type="button">
            <DropDownSvg />
          </button>
          {dropdownOpen && (
            <div
              className="workspace-dropdown-menu"
              onClick={(e) => e.stopPropagation()}>
              {workspaces.map((wp) => (
                <button
                  key={wp}
                  className={`workspace-dropdown-item ${wp === value ? 'active' : ''}`}
                  onClick={(e) => {
                    e.stopPropagation()
                    setValue(wp)
                    setDropdownOpen(false)
                  }}
                  type="button"
                  title={wp}>
                  <FolderSvg />
                  <span className="workspace-dropdown-label">
                    {wp.split('/').pop()?.split('\\').pop()}
                  </span>
                  <span className="workspace-dropdown-path">{wp}</span>
                </button>
              ))}
              <div className="workspace-dropdown-divider" />
              <button
                className="workspace-dropdown-item browse"
                onClick={async (e) => {
                  e.stopPropagation()
                  setDropdownOpen(false)
                  const dir = await pickDirectory()
                  if (dir) setValue(dir)
                }}
                type="button">
                <span className="workspace-dropdown-label">
                  {t('选择其他文件夹...')}
                </span>
              </button>
            </div>
          )}
        </>
      )}
      {menu.state && (
        <ContextMenu
          position={menu.state.position}
          items={menuItems}
          onClose={menu.close}
        />
      )}
    </div>
  )
}
