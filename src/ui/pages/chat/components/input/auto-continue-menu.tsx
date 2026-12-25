/**
 * auto-continue-menu — 输入框工具条的「自动继续」入口（直接开关 + 选项浮层）。
 *
 * - 主按钮（`.auto-continue-btn`）：点一下**直接切换**当前会话的自动继续开关（不再先弹浮层）；
 * - 小箭头（`.auto-continue-caret`）：打开浮层改「最多继续次数 / 结束条件提示词」。
 *
 * 配置存在**会话级** `Session.autoContinue`（开关 / 次数 / 提示词，按会话隔离）—— Rust 引擎
 * 在每个停止点 / 轮次边界**现读会话行**，改完即时生效、切换会话互不影响。改完会触发
 * 「停止点重判」（`retryAutoContinueAfterSettingsChange`，它自己会把会话元数据落库 flush 掉）。
 *
 * **新对话页（还没有会话行）也可设**：先记在 `chatState.selectAutoContinue`，发第一条消息
 * 建会话时写进新会话并复位成默认（与模型 / 推理强度 / Agent 同一路）。
 *
 * 浮层关闭：✕ 按钮 / Esc / 点击外部（三种都先把草稿提交掉，避免改了忘失焦丢改动）。
 */
import { useEffect, useRef, useState } from 'react'
import { Observer } from 'mobx-react-lite'
import { chatState, sessionStore, updateSessionRuntime } from '@/ui/store'
import { retryAutoContinueAfterSettingsChange } from '@/services/chat-service'
import { hasPromptTexts, promptText } from '@/domain/agent'
import {
  AUTO_CONTINUE_MAX_ROUNDS_MAX,
  AUTO_CONTINUE_MAX_ROUNDS_MIN,
  autoContinueOf,
  normalizeAutoContinue,
  normalizeAutoContinueMaxRounds,
  type AutoContinueConfig,
} from '@/domain/chat/auto-continue'
import type { AutoContinueSettings } from '@/types'
import CloseSvg from '@/ui/components/icons/CloseSvg'
import { t } from '@/ui/i18n'

/** 默认「结束条件提示词」（Rust `prompts/auto-continue-stop.md` 的唯一物理源，经 promptTexts 水合） */
function defaultStopPrompt(): string {
  try {
    return hasPromptTexts() ? promptText('autoContinueStop') : ''
  } catch {
    return ''
  }
}

export default function AutoContinueMenu({ sessionId }: { sessionId?: string }) {
  const [open, setOpen] = useState(false)
  const [maxRoundsDraft, setMaxRoundsDraft] = useState('')
  const [stopPromptDraft, setStopPromptDraft] = useState('')
  const wrapperRef = useRef<HTMLDivElement>(null)

  // 切换会话：浮层收起（草稿属于原会话；失焦 / 关闭时已先提交）
  useEffect(() => {
    setOpen(false)
  }, [sessionId])

  /**
   * 会话级配置改动后的「停止点重判」：该会话上一轮正停在停止点时，让引擎按新配置再判一次。
   *
   * 为什么需要：引擎只在**停止点**现读会话配置（`auto_continue.rs`）。会话停住之后再改开关 /
   * 次数 / 结束条件，没有下一个停止点 → 「设了却没继续」（2026-12-23 用户报的那个现象）。
   */
  async function retryAfterConfigChange() {
    const sid = sessionId
    if (!sid) return
    await retryAutoContinueAfterSettingsChange(sid, {
      onError: (id, error) => {
        updateSessionRuntime(id, { error })
        if (id === chatState.value.currentSessionId) {
          chatState.setValue('error', error)
        }
      },
    })
  }

  /**
   * 当前可读的配置：有会话 → 该会话的；还没有会话（新对话页）→ `chatState` 里攒下的那份。
   * 会话 id 已失效（读不到会话行）时返回 undefined，所有写入口跟着变成 no-op。
   */
  function readConfig(): AutoContinueConfig | undefined {
    if (!sessionId) return normalizeAutoContinue(chatState.value.selectAutoContinue)
    const cur = sessionStore.getSession(sessionId)
    return cur ? autoContinueOf(cur) : undefined
  }

  /** 写配置（以最新值为基底合并，避免覆盖别处刚做的改动）；新对话页写暂存值，不触发重判 */
  function writeConfig(patch: Partial<AutoContinueSettings>) {
    const cur = readConfig()
    if (!cur) return
    const next = normalizeAutoContinue({ ...cur, ...patch })
    if (!sessionId) {
      chatState.setValue('selectAutoContinue', next)
      return
    }
    sessionStore.updateSession(sessionId, { autoContinue: next })
    void retryAfterConfigChange()
  }

  /** 主按钮：直接切换启用 / 禁用 */
  function toggleEnabled() {
    const cur = readConfig()
    if (!cur) return
    writeConfig({ enabled: !cur.enabled })
  }

  /** 提交最大继续次数（blur / 回车 / 关闭浮层时校正；值没变不写库） */
  function commitMaxRounds() {
    const cur = readConfig()
    if (!cur) return
    const n = normalizeAutoContinueMaxRounds(maxRoundsDraft)
    if (n !== cur.maxRounds) writeConfig({ maxRounds: n })
    setMaxRoundsDraft(String(n))
  }

  /** 提交结束条件提示词（trim 后写入；空串 = 用默认正文） */
  function commitStopPrompt() {
    const cur = readConfig()
    if (!cur) return
    const v = stopPromptDraft.trim()
    if (v !== cur.stopPrompt) writeConfig({ stopPrompt: v })
    setStopPromptDraft(v)
  }

  // 关闭浮层前先提交草稿（用 ref 持有最新闭包：外部点击监听只注册一次）
  const closeRef = useRef<() => void>(() => {})
  closeRef.current = () => {
    commitMaxRounds()
    commitStopPrompt()
    setOpen(false)
  }

  /** 小箭头：打开 / 关闭选项浮层 */
  function togglePopover() {
    if (open) {
      closeRef.current()
      return
    }
    const cur = readConfig()
    if (!cur) return
    // 打开时草稿同步成当前值（可能被别处改过）
    setMaxRoundsDraft(String(cur.maxRounds))
    setStopPromptDraft(cur.stopPrompt)
    setOpen(true)
  }

  // 外部点击 / Esc 关闭
  useEffect(() => {
    if (!open) return
    function handleDown(e: MouseEvent) {
      if (wrapperRef.current && !wrapperRef.current.contains(e.target as Node)) {
        closeRef.current()
      }
    }
    function handleKey(e: KeyboardEvent) {
      if (e.key === 'Escape') closeRef.current()
    }
    document.addEventListener('mousedown', handleDown)
    document.addEventListener('keydown', handleKey)
    return () => {
      document.removeEventListener('mousedown', handleDown)
      document.removeEventListener('keydown', handleKey)
    }
  }, [open])

  return (
    <Observer>
      {() => {
        // 新对话页（还没有会话行）也有配置可改：读 `chatState` 里攒下的那份
        const cur = readConfig()
        const enabled = cur?.enabled === true
        // 只有会话 id 失效（读不到会话行）时才禁用
        const usable = !!cur
        const isNewSession = !sessionId
        const stopPromptDefault = defaultStopPrompt()
        const mainTitle = !usable
          ? t('会话不可用')
          : enabled
            ? isNewSession
              ? t('自动继续（新会话）：已开启（点击关闭）')
              : t('自动继续：已开启（点击关闭）')
            : isNewSession
              ? t('自动继续（新会话）：已关闭（点击开启）')
              : t('自动继续：已关闭（点击开启）')
        return (
          <div className="auto-continue-wrapper" ref={wrapperRef}>
            <div
              className="auto-continue-split"
              role="group"
              aria-label={t('自动继续')}>
              <button
                className={`auto-continue-btn${enabled ? ' is-on' : ''}`}
                onClick={toggleEnabled}
                disabled={!usable}
                title={mainTitle}
                aria-label={mainTitle}
                aria-pressed={enabled}
                type="button">
                <svg
                  viewBox="0 0 1024 1024"
                  width="15"
                  height="15"
                  fill="currentColor"
                  aria-hidden="true">
                  <path d="M512 64a448 448 0 1 0 0 896 448 448 0 0 0 0-896z m0 816a368 368 0 1 1 0-736 368 368 0 0 1 0 736z" />
                  <path d="M448 320v384l256-192-256-192z" />
                </svg>
              </button>
              <button
                className={`auto-continue-caret${open ? ' open' : ''}`}
                onClick={togglePopover}
                disabled={!usable}
                title={t('自动继续选项')}
                aria-label={t('自动继续选项')}
                aria-haspopup="dialog"
                aria-expanded={open}
                type="button">
                <svg
                  viewBox="0 0 1024 1024"
                  width="10"
                  height="10"
                  fill="currentColor"
                  aria-hidden="true">
                  <path d="M512 690.6 192 370.6l45.2-45.2L512 600.2l274.8-274.8L832 370.6z" />
                </svg>
              </button>
            </div>
            {open && usable && (
              <div
                className="auto-continue-popover"
                role="dialog"
                aria-label={t('自动继续选项')}>
                <div className="auto-continue-popover-header">
                  <span className="auto-continue-title">
                    <span>{t('自动继续')}</span>
                    <span
                      className={`auto-continue-state${enabled ? ' is-on' : ''}`}>
                      {enabled ? t('已开启') : t('已关闭')}
                    </span>
                  </span>
                  <button
                    className="auto-continue-close"
                    onClick={() => closeRef.current()}
                    title={t('关闭')}
                    aria-label={t('关闭')}
                    type="button">
                    <CloseSvg />
                  </button>
                </div>
                <p className="auto-continue-desc">
                  {t(
                    '开启后，AI 在回复结束或工具轮次用尽时由裁决器判断是否继续；需要时先按进度压缩上下文，再自动发送「继续」',
                  )}
                </p>
                {isNewSession && (
                  <p className="auto-continue-desc auto-continue-pending">
                    {t('该配置将在发送第一条消息后应用到新会话')}
                  </p>
                )}
                <p className="auto-continue-warn">
                  {t(
                    '同时启用「AI 自动回应」：AI 会代答提问，并自动批准或拒绝命令执行、MCP 调用、脚本与后台服务的授权请求',
                  )}
                </p>
                <label className="auto-continue-row">
                  <span className="auto-continue-row-label">
                    {t('最多继续次数')}
                  </span>
                  <input
                    type="number"
                    className="auto-continue-number"
                    min={AUTO_CONTINUE_MAX_ROUNDS_MIN}
                    max={AUTO_CONTINUE_MAX_ROUNDS_MAX}
                    step="1"
                    aria-label={t('最多继续次数')}
                    value={maxRoundsDraft}
                    onChange={(e) => setMaxRoundsDraft(e.target.value)}
                    onBlur={commitMaxRounds}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') {
                        ;(e.target as HTMLInputElement).blur()
                      }
                    }}
                  />
                </label>
                <div className="auto-continue-field">
                  <div className="auto-continue-field-head">
                    <span className="auto-continue-row-label">
                      {t('结束条件提示词')}
                    </span>
                    <button
                      className="auto-continue-reset"
                      onClick={() => {
                        setStopPromptDraft('')
                        if (readConfig()?.stopPrompt) {
                          writeConfig({ stopPrompt: '' })
                        }
                      }}
                      disabled={!stopPromptDraft.trim() && !readConfig()?.stopPrompt}
                      title={t('恢复默认')}
                      type="button">
                      {t('恢复默认')}
                    </button>
                  </div>
                  <textarea
                    className="auto-continue-textarea"
                    aria-label={t('结束条件提示词')}
                    rows={4}
                    value={stopPromptDraft}
                    placeholder={stopPromptDefault}
                    onChange={(e) => setStopPromptDraft(e.target.value)}
                    onBlur={commitStopPrompt}
                  />
                  <span className="auto-continue-hint">
                    {t('留空即使用默认结束条件（占位所示）')}
                  </span>
                </div>
              </div>
            )}
          </div>
        )
      }}
    </Observer>
  )
}
