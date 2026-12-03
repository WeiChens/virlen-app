/**
 * settings-view — 设置面板主入口
 * 左侧导航切换各子页面（通用 / 模型服务 / 安全 / … / 关于）；从新的 store (settingsState) 读取/写入
 * 只负责面板本身：入口按钮在窗口状态栏（见 layout/WindowLayout），经 settingsEvent 打开
 */
import { useState, useEffect, useCallback, useRef } from 'react'
import GeneralSettings from './general-settings'
import BrowserSettings from './browser-settings'
import CodeDisplaySettings from './code-display-settings'
import ChatSettings from './chat-settings'
import ProviderSettings from './provider-settings'
import SecuritySettings from './security-settings'
import AgentSettings from './agent-settings'
import SkillSettings from './skill-settings'
import McpSettings from './mcp-settings'
import HooksSettings from './hooks-settings'
import QuickInputSettings from './quickinput-settings'
import SearchEngineSettings from './search-engine-settings'
import KnowledgeBaseSettings from './knowledge-base-settings'
import StorageSettings from './storage-settings'
import PhoneControlSettings from './phone-control-settings'
import MemorySettings from './memory-settings'
import AboutSettings from './about-settings'
import CloseSvg from '@/ui/components/icons/CloseSvg'
import SettingSvg from '@/ui/components/icons/SettingSvg'
import AboutSvg from '@/ui/components/icons/AboutSvg'
import SystemSvg from '@/ui/components/icons/SystemSvg'
import GlobeSvg from '@/ui/components/icons/GlobeSvg'
import MessageSvg from '@/ui/components/icons/MessageSvg'
import LockSvg from '@/ui/components/icons/LockSvg'
import AgentSvg from '@/ui/components/icons/AgentSvg'
import FolderSvg from '@/ui/components/icons/FolderSvg'
import QuickInputSvg from '@/ui/components/icons/QuickInputSvg'
import SearchSvg from '@/ui/components/icons/SearchSvg'
import CodeSvg from '@/ui/components/icons/CodeSvg'
import StorageSvg from '@/ui/components/icons/StorageSvg'
import PhoneSvg from '@/ui/components/icons/PhoneSvg'
import PinSvg from '@/ui/components/icons/PinSvg'
import McpSvg from '@/ui/components/icons/McpSvg'
import ToolSvg from '@/ui/components/icons/ToolSvg'
import settingsEvent from '@/events/settingsEvent'
import { t } from '@/ui/i18n'
import './settings-view.scss'

export type SettingsPage =
  | 'general'
  | 'code-display'
  | 'chat'
  | 'browser'
  | 'provider'
  | 'security'
  | 'agent'
  | 'skill'
  | 'mcp'
  | 'hooks'
  | 'quickinput'
  | 'search-engine'
  | 'knowledge-base'
  | 'storage'
  | 'phone-control'
  | 'memory'
  | 'about'

export default function SettingsView() {
  const [open, setOpen] = useState(false)
  const [closing, setClosing] = useState(false)
  const [page, setPage] = useState<SettingsPage>('general')
  const closeTimerRef = useRef<ReturnType<typeof setTimeout> | undefined>(
    undefined,
  )
  const panelRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    const unlisten = settingsEvent.on('openSettings', (targetPage) => {
      setClosing(false)
      setPage(targetPage as SettingsPage)
      setOpen(true)
    })
    return unlisten
  }, [])

  const handleClose = useCallback(() => {
    if (closing) return
    setClosing(true)
    closeTimerRef.current = setTimeout(() => {
      setOpen(false)
      setClosing(false)
    }, 200)
  }, [closing])

  // 组件卸载时清除定时器
  useEffect(() => {
    return () => clearTimeout(closeTimerRef.current)
  }, [])

  // Esc 关闭 + Tab 焦点圈定（面板是模态对话框，与 Modal 保持同一套习惯）
  useEffect(() => {
    if (!open) return
    const panel = panelRef.current
    if (!panel) return
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        // 面板内若有打开的 Modal，交出 Escape（Modal 自己会关）
        if (panel.querySelector('.modal-overlay')) return
        e.stopPropagation()
        handleClose()
        return
      }
      if (e.key !== 'Tab') return
      // 面板内有打开的 Modal 时，焦点圈定交给 Modal 自己
      if (panel.querySelector('.modal-overlay')) return
      const list = Array.from(
        panel.querySelectorAll<HTMLElement>(
          'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
        ),
      ).filter((n) => n.offsetWidth > 0 || n.offsetHeight > 0)
      if (list.length === 0) return
      const first = list[0]
      const last = list[list.length - 1]
      const active = document.activeElement as HTMLElement | null
      const outsideOrPanel = !active || active === panel || !panel.contains(active)
      if (e.shiftKey && (active === first || outsideOrPanel)) {
        e.preventDefault()
        last.focus()
      } else if (!e.shiftKey && active === last) {
        e.preventDefault()
        first.focus()
      }
    }
    document.addEventListener('keydown', onKeyDown, true)
    return () => document.removeEventListener('keydown', onKeyDown, true)
  }, [open, handleClose])

  // 打开时把焦点移入面板，键盘用户不必从窗口顶部逐个 Tab
  useEffect(() => {
    if (open) panelRef.current?.focus()
  }, [open])

  if (!open && !closing) return null

  return (
    <div
      className={`settings-overlay${closing ? ' closing' : ''}`}
      onClick={handleClose}>
      <div
        className={`settings-panel${closing ? ' closing' : ''}`}
        ref={panelRef}
        role="dialog"
        aria-modal="true"
        aria-label={t('设置')}
        tabIndex={-1}
        onClick={(e) => e.stopPropagation()}>
        <div className="settings-sidebar">
          <div className="settings-sidebar-header">
            <h3>{t('设置')}</h3>
            <button
              className="close-btn"
              onClick={handleClose}
              aria-label={t('关闭')}>
              <CloseSvg />
            </button>
          </div>
          <nav className="settings-nav">
            <button
              className={`nav-item ${page === 'general' ? 'active' : ''}`}
              onClick={() => setPage('general')}>
              <SystemSvg fill="var(--nav-item-color)" />
              <span>{t('通用')}</span>
            </button>
            <button
              className={`nav-item ${page === 'code-display' ? 'active' : ''}`}
              onClick={() => setPage('code-display')}>
              <CodeSvg fill="var(--nav-item-color)" />
              <span>{t('代码')}</span>
            </button>
            <button
              className={`nav-item ${page === 'chat' ? 'active' : ''}`}
              onClick={() => setPage('chat')}>
              <MessageSvg fill="var(--nav-item-color)" />
              <span>{t('聊天')}</span>
            </button>
            <button
              className={`nav-item ${page === 'browser' ? 'active' : ''}`}
              onClick={() => setPage('browser')}>
              <GlobeSvg fill="var(--nav-item-color)" />
              <span>{t('浏览器')}</span>
            </button>
            <button
              className={`nav-item ${page === 'storage' ? 'active' : ''}`}
              onClick={() => setPage('storage')}>
              <StorageSvg fill="var(--nav-item-color)" />
              <span>{t('存储')}</span>
            </button>
            <button
              className={`nav-item ${page === 'agent' ? 'active' : ''}`}
              onClick={() => setPage('agent')}>
              <AgentSvg fill="var(--nav-item-color)" />
              <span>{t('Agent')}</span>
            </button>
            <button
              className={`nav-item ${page === 'provider' ? 'active' : ''}`}
              onClick={() => setPage('provider')}>
              <SettingSvg fill="var(--nav-item-color)" />
              <span>{t('模型服务')}</span>
            </button>
            <button
              className={`nav-item ${page === 'security' ? 'active' : ''}`}
              onClick={() => setPage('security')}>
              <LockSvg fill="var(--nav-item-color)" />
              <span>{t('安全')}</span>
            </button>
            <button
              className={`nav-item ${page === 'phone-control' ? 'active' : ''}`}
              onClick={() => setPage('phone-control')}>
              <PhoneSvg  />
              <span>{t('手机控制')}</span>
            </button>
            <button
              className={`nav-item ${page === 'skill' ? 'active' : ''}`}
              onClick={() => setPage('skill')}>
              <FolderSvg fill="var(--nav-item-color)" />
              <span>{t('技能')}</span>
            </button>
            <button
              className={`nav-item ${page === 'mcp' ? 'active' : ''}`}
              onClick={() => setPage('mcp')}>
              <McpSvg fill="var(--nav-item-color)" />
              <span>MCP</span>
            </button>
            <button
              className={`nav-item ${page === 'hooks' ? 'active' : ''}`}
              onClick={() => setPage('hooks')}>
              <ToolSvg fill="var(--nav-item-color)" />
              <span>{t('Hook 插件')}</span>
            </button>
            <button
              className={`nav-item ${page === 'quickinput' ? 'active' : ''}`}
              onClick={() => setPage('quickinput')}>
              <QuickInputSvg fill="var(--nav-item-color)" />
              <span>{t('快捷输入')}</span>
            </button>
            <button
              className={`nav-item ${page === 'search-engine' ? 'active' : ''}`}
              onClick={() => setPage('search-engine')}>
              <SearchSvg fill="var(--nav-item-color)" />
              <span>{t('搜索引擎')}</span>
            </button>
            <button
              className={`nav-item ${page === 'knowledge-base' ? 'active' : ''}`}
              onClick={() => setPage('knowledge-base')}>
              <FolderSvg fill="var(--nav-item-color)" />
              <span>{t('知识库')}</span>
            </button>
            <button
              className={`nav-item ${page === 'memory' ? 'active' : ''}`}
              onClick={() => setPage('memory')}>
              <PinSvg fill="var(--nav-item-color)" />
              <span>{t('记忆')}</span>
            </button>
            <button
              className={`nav-item ${page === 'about' ? 'active' : ''}`}
              onClick={() => setPage('about')}>
              <AboutSvg fill="var(--nav-item-color)" />
              <span>{t('关于')}</span>
            </button>
          </nav>
        </div>
        <div className="settings-content">
          {page === 'general' && <GeneralSettings />}
          {page === 'code-display' && <CodeDisplaySettings />}
          {page === 'chat' && <ChatSettings />}
          {page === 'browser' && <BrowserSettings />}
          {page === 'storage' && <StorageSettings />}
          {page === 'phone-control' && <PhoneControlSettings />}
          {page === 'agent' && <AgentSettings />}
          {page === 'provider' && <ProviderSettings />}
          {page === 'security' && <SecuritySettings />}
          {page === 'skill' && <SkillSettings />}
          {page === 'mcp' && <McpSettings />}
          {page === 'hooks' && <HooksSettings />}
          {page === 'quickinput' && <QuickInputSettings />}
          {page === 'search-engine' && <SearchEngineSettings />}
          {page === 'knowledge-base' && <KnowledgeBaseSettings />}
          {page === 'memory' && <MemorySettings />}
          {page === 'about' && <AboutSettings />}
        </div>
      </div>
    </div>
  )
}
