/**
 * ServicesView — 「后台服务」视图（与对话 / 轨迹同一层级的第三种 tab 内容）。
 *
 * 布局：左侧终端输出（选中那一行）+ **右侧**服务列表（运行中 / 已结束两组，条数挂在组标题上）。
 * 终端是用户要操作的主区（敲键盘 / 看日志），所以吃满左侧；列表是导航副区，靠右、灰面、限宽可滚动。
 * - **列表只有一份数据**：ChatView 统一轮询后传进来（`services` / `refresh`），与 tab 上那个
 *   「运行中数量」徽标同源；这里不再自己轮询一遍列表。
 * - **点右侧行** = 切换左侧的终端（`ServiceTerminal`：运行中可敲键盘、已结束只读回放）。
 * - 行内只留「扫一眼就能判断」的信息（名字 / 状态 / 命令 / 运行时长或退出码 / 未读 / 归属会话）；
 *   服务 ID、进程号、沙盒徽标交给终端头部 —— 同一屏有一处就够，不在列表里重复堆。
 * - **终止** = 直接杀（不二次确认）+ 立刻对账（`useServiceKill`，与终端头部那颗共用一套口径）。
 *
 * 两种范围（P4）：`sessionId` 是字符串 = 本会话（仅本对话）；`null` = 新对话页的全局视图
 *（列出所有会话的服务，行头标归属会话）。全局视图里终止 / 终端都带**行自己的**会话 id，
 * 绝不拿「当前会话」硬套 —— 服务 id 只在会话内唯一。
 *
 * 选中状态：`selectedKey` 为空 / 指向的行已不在列表（被 AI 清理 / 过了留档期）时自动回落到
 * 第一条运行中的服务（没有就第一条），不会停在空白上。
 */
import { useEffect, useState } from 'react'
import { t, tpl } from '@/ui/i18n'
import { sessionStore } from '@/ui/store'
import type { BackgroundServiceInfo } from '@/infrastructure/backgroundService'
import { serviceStatusLabel } from '../tool-call/service-status'
import ServiceTerminal from './ServiceTerminal'
import { useServiceKill } from './use-service-kill'
import './style.scss'

/** 外部要求聚焦某个服务（工具卡片「打开终端」）：nonce 变了才重新选一次 */
export interface ServiceFocusRequest {
  sessionId: string
  serviceId: string
  nonce: number
}

interface Props {
  /** 归属会话；`null` = 新对话页 → 全局视图（列出所有会话的服务） */
  sessionId: string | null
  /** ChatView 统一轮询的服务列表（含已结束但仍在表里的条目） */
  services: BackgroundServiceInfo[]
  /** 立刻对一次账（终止完不等下一个 tick） */
  refresh: () => Promise<void>
  /** 外部聚焦请求（工具卡片「打开终端」）；同一服务再点一次 nonce 会变，要能重新选回它 */
  focus?: ServiceFocusRequest | null
}

/** 一行的身份：会话 + 服务 id（服务 id 只在会话内唯一，全局视图里必须带会话） */
function keyOf(
  svc: { id: string; sessionId?: string },
  fallbackSessionId: string | null,
): string {
  return `${svc.sessionId ?? fallbackSessionId ?? ''}\u0000${svc.id}`
}

/** 归属会话标签：标题优先，查不到（已删除 / 未加载）退回 id —— 全局视图里每行都要说得清「这条是谁的」 */
function sessionLabelOf(sessionId: string): string {
  return sessionStore.getSession(sessionId)?.title || sessionId
}

export default function ServicesView({
  sessionId,
  services,
  refresh,
  focus = null,
}: Props) {
  const globalView = sessionId === null
  const [selectedKey, setSelectedKey] = useState<string | null>(null)
  const { killing, kill } = useServiceKill(refresh)

  // 外部聚焦（工具卡片「打开终端」）：nonce 变了才生效 —— 否则用户自己点了别的行，
  // 父组件重渲染把同一个 focus 再传下来时会被拽回去
  const focusNonce = focus?.nonce ?? 0
  useEffect(() => {
    if (!focus) return
    setSelectedKey(`${focus.sessionId}\u0000${focus.serviceId}`)
  }, [focusNonce])

  const running = services.filter((s) => s.status === 'running')
  const exited = services.filter((s) => s.status !== 'running')
  const selected =
    (selectedKey ? services.find((s) => keyOf(s, sessionId) === selectedKey) : undefined) ??
    running[0] ??
    services[0] ??
    null
  const selectedKeyNow = selected ? keyOf(selected, sessionId) : null

  /** 终止一个服务：全局视图里用**行自己的**会话 id；本会话视图的行不带 sessionId → 回落到视图的会话 */
  const handleKill = (svc: BackgroundServiceInfo) => {
    const sid = svc.sessionId ?? sessionId
    if (!sid) return
    void kill(sid, svc)
  }

  const renderRow = (svc: BackgroundServiceInfo) => {
    const status = serviceStatusLabel(svc.status, svc.killed)
    const isRunning = svc.status === 'running'
    const key = keyOf(svc, sessionId)
    const active = selectedKeyNow === key
    const sessionLabel =
      globalView && svc.sessionId ? sessionLabelOf(svc.sessionId) : undefined
    // 元信息全空时连盒子也不画（否则行底多出一段 4px 的 margin-top）
    const hasMeta =
      Boolean(sessionLabel) ||
      (isRunning ? Boolean(svc.uptime) : svc.returnCode != null) ||
      svc.unreadChars > 0

    return (
      <div
        key={key}
        className={`service-row${active ? ' is-selected' : ''}`}
        role="button"
        tabIndex={0}
        aria-pressed={active}
        onClick={() => setSelectedKey(key)}
        onKeyDown={(e) => {
          if (e.key === 'Enter' || e.key === ' ') {
            e.preventDefault()
            setSelectedKey(key)
          }
        }}>
        <div className="service-row-head">
          <span className="service-row-name" title={svc.name}>
            {svc.name}
          </span>
          <span className={`service-status ${status.className}`}>
            {status.label}
          </span>
          {isRunning && (
            <button
              type="button"
              className="service-kill-btn"
              disabled={killing === svc.id}
              onClick={(e) => {
                // 只终止，不切选中（否则点一下两件事）
                e.stopPropagation()
                handleKill(svc)
              }}
              title={
                killing === svc.id
                  ? t('终止中')
                  : tpl('终止 $__name__', { name: svc.name })
              }
              aria-label={tpl('终止 $__name__', { name: svc.name })}>
              ■
            </button>
          )}
        </div>
        <div className="service-row-cmd" title={svc.cmd}>
          <span className="service-row-prompt" aria-hidden="true">
            $
          </span>{' '}
          {svc.cmd}
        </div>
        {hasMeta && (
          <div className="service-row-meta">
            {sessionLabel && (
              <span className="service-row-session" title={sessionLabel}>
                {tpl('对话：$__name__', { name: sessionLabel })}
              </span>
            )}
            {isRunning
              ? svc.uptime && (
                  <span>{tpl('已运行 $__uptime__', { uptime: svc.uptime })}</span>
                )
              : svc.returnCode != null && (
                  <span>{tpl('退出码 $__code__', { code: svc.returnCode })}</span>
                )}
            {svc.unreadChars > 0 && (
              <span className="service-row-unread">
                {tpl('未读输出 $__n__ 字符', { n: svc.unreadChars })}
              </span>
            )}
          </div>
        )}
      </div>
    )
  }

  const selectedSessionId = selected ? selected.sessionId ?? sessionId : null

  return (
    <div className="services-view">
      <section className="services-main">
        {selected && selectedKeyNow && selectedSessionId ? (
          <ServiceTerminal
            // 换服务 = 换一份终端（xterm 实例 / 控制台偏移都按服务独立，不共用）
            key={selectedKeyNow}
            sessionId={selectedSessionId}
            serviceId={selected.id}
            service={selected}
            refresh={refresh}
            sessionLabel={
              globalView && selected.sessionId
                ? sessionLabelOf(selected.sessionId)
                : undefined
            }
            active
          />
        ) : (
          // 占位：居中一句 + 极淡的终端提示符（只是一个视觉锚点，不放插画）
          <div className="services-main-empty">
            <span className="services-main-empty-glyph" aria-hidden="true">
              {'>_'}
            </span>
            <span>{t('AI 启动的后台服务会显示在这里')}</span>
          </div>
        )}
      </section>

      <aside className="services-side" aria-label={t('后台服务')}>
        <div className="services-side-head">
          <span className="services-side-title">{t('后台服务')}</span>
          <span className="service-scope">
            {globalView ? t('全部对话') : t('仅本对话')}
          </span>
        </div>

        <div className="services-list">
          {services.length === 0 ? (
            <div className="services-empty">{t('暂无后台服务')}</div>
          ) : (
            <>
              <div className="services-group">
                <div className="services-group-title">
                  {t('运行中')}
                  <span className="services-group-count">{running.length}</span>
                </div>
                {running.length === 0 ? (
                  <div className="services-group-empty">
                    {t('暂无运行中的后台服务')}
                  </div>
                ) : (
                  running.map(renderRow)
                )}
              </div>
              {exited.length > 0 && (
                <div className="services-group">
                  <div className="services-group-title">
                    {t('已结束')}
                    <span className="services-group-count">{exited.length}</span>
                  </div>
                  {exited.map(renderRow)}
                </div>
              )}
            </>
          )}
        </div>

        {/* 空列表时那句说明是噪声（没有已结束服务可解释）→ 有内容才画 */}
        {services.length > 0 && (
          <div className="services-side-foot">
            {t('已结束的服务仍可被 AI 读取输出；下次启动新服务时会自动清理')}
          </div>
        )}
      </aside>
    </div>
  )
}
