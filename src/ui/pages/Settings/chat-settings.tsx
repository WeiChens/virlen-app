/**
 * chat-settings — 聊天设置页面
 *
 * 从原「通用设置」页里**拆出来**的独立菜单：聊天相关条目已经很多，混在通用设置里越来越挤。
 * 原「会话管理」分组只剩「侧边栏分组」一项，已并入本页（会话管理分组随之取消）。
 *
 * 样式复用 `general-settings.scss`（其顶层选择器为 `.general-settings, .chat-settings`）。
 */
import { useEffect, useState } from 'react'
import { observer } from 'mobx-react-lite'
import { settingsState, resolveDefaultWorkspace } from '@/ui/store'
import type { SettingsStore } from '@/ui/store'
import { showToast } from '@/ui/components/shared/Toast'
import FolderSvg from '@/ui/components/icons/FolderSvg'
import Select from '@/ui/components/shared/Select'
import { t, tpl } from '@/ui/i18n'
import {
  AUTO_ARCHIVE_MAX_DAYS,
  AUTO_ARCHIVE_MIN_DAYS,
  resolveAutoArchiveDays,
  runAutoArchiveOnce,
} from '@/services/chat/auto-archive'
import {
  AUTO_COMPRESS_THRESHOLD_MAX,
  AUTO_COMPRESS_THRESHOLD_MIN,
  CONTEXT_THRESHOLD_MAX,
  CONTEXT_THRESHOLD_MIN,
  contextThresholdTokens,
  normalizeAutoCompressThreshold,
  normalizeContextThresholdPercent,
} from '@/domain/usage/context-occupancy'
import {
  MODEL_RETRY_COUNT_MAX,
  MODEL_RETRY_COUNT_MIN,
  MODEL_RETRY_DELAY_MS,
  normalizeModelRetryCount,
} from '@/domain/provider/retry'
import {
  AUTO_RESPOND_TIMEOUT_SECS_MAX,
  AUTO_RESPOND_TIMEOUT_SECS_MIN,
  normalizeAutoRespondTimeoutSeconds,
} from '@/domain/chat/auto-respond'
import './general-settings.scss'

function formatMaxTokens(v: number): string {
  return v >= 1024 ? (v / 1024).toFixed(0) + 'K' : String(v)
}

/** 250000 → 250k，12500 → 12.5k（阈值换算后的 token 数展示用） */
function formatTokenCount(v: number): string {
  if (v < 1000) return String(v)
  const k = v / 1000
  return `${Number.isInteger(k) ? k.toFixed(0) : k.toFixed(1)}k`
}

function ChatSettings() {
  const s = settingsState.value
  const [resolvedWorkspace, setResolvedWorkspace] = useState('')
  /** 上下文窗口的本地草稿（k 为单位）—— onChange 不设限，blur / 回车时才校正提交 */
  const [windowKInput, setWindowKInput] = useState(() =>
    String(s.contextWindowTokens / 1000),
  )
  /** 自动归档天数的本地草稿 —— 与上下文窗口同一套做法（onChange 不校正，失焦才提交） */
  const [archiveDaysInput, setArchiveDaysInput] = useState(() =>
    String(s.sessionAutoArchiveDays),
  )
  /** 自动压缩阈值的本地草稿（百分比）—— 同上 */
  const [compressThresholdInput, setCompressThresholdInput] = useState(() =>
    String(s.contextAutoCompressThreshold),
  )
  /** 上下文硬阈值的本地草稿（百分比）—— 同上 */
  const [contextThresholdInput, setContextThresholdInput] = useState(() =>
    String(s.contextThresholdPercent),
  )
  /** 请求失败重试次数的本地草稿 —— 同上 */
  const [retryCountInput, setRetryCountInput] = useState(() =>
    String(s.modelRequestRetryCount),
  )
  /** AI 自动回应倒计时（秒）的本地草稿 —— 同上 */
  const [autoRespondTimeoutInput, setAutoRespondTimeoutInput] = useState(() =>
    String(s.autoRespondTimeoutSeconds),
  )

  const MAX_TOKENS_OPTIONS: { value: number; label: string }[] = [
    { value: 8192, label: '8K' },
    { value: 32768, label: '32K' },
    { value: 131072, label: '128K' },
    { value: 262144, label: '256K' },
  ]

  const MAX_TOOL_ROUNDS_OPTIONS: { value: number; label: string }[] = [
    { value: 10, label: t('10 轮') },
    { value: 20, label: t('20 轮') },
    { value: 30, label: t('30 轮') },
    { value: 50, label: t('50 轮') },
    { value: 100, label: t('100 轮') },
    { value: 99999999, label: t('无限') },
  ]

  const SESSION_GROUP_OPTIONS: {
    value: 'agent' | 'workspace'
    label: string
  }[] = [
      { value: 'agent', label: t('按 Agent') },
      { value: 'workspace', label: t('按工作目录') },
    ]

  const COMPRESS_MODE_OPTIONS: {
    value: SettingsStore['contextCompressMode']
    label: string
    title: string
  }[] = [
      {
        value: 'ai',
        label: t('AI 摘要'),
        title: t('让 AI 将历史对话总结为一段，最省 token，但需额外调用一次模型（较慢、计费）'),
      },
      {
        value: 'raw',
        label: t('正文压缩'),
        title: t('本地处理，不产生费用；去除思考过程，将工具调用与返回压成每工具一行摘要，保留用户消息与正文回复'),
      },
      {
        value: 'prune',
        label: t('工具剪枝'),
        title: t('本地处理，不产生费用；将工具调用与返回压成每工具一行摘要，保留用户消息、AI 思考与正文回复'),
      },
    ]

  /** 发图前的格式选项：三者体积/兼容性互有取舍，title 给出“什么时候该选它” */
  const IMAGE_FORMAT_OPTIONS: {
    value: SettingsStore['imageConvertFormat']
    label: string
    title: string
  }[] = [
      {
        value: 'jpeg',
        label: 'JPEG',
        title: t('体积最小，适合照片与截图；不支持透明（透明区域会变白）'),
      },
      {
        value: 'png',
        label: 'PNG',
        title: t('无损、支持透明，但体积最大（截图文字的保真度最好）'),
      },
      {
        value: 'webp',
        label: 'WebP',
        title: t('同画质下比 JPEG 再小一截，支持透明；个别接口可能不认'),
      },
    ]

  /** 最长边选项：同时影响请求体字节与视觉 token */
  const IMAGE_MAX_DIMENSION_OPTIONS: { value: number; label: string; title: string }[] = [
    { value: 1024, label: '1024', title: t('最省 token，细节损失明显') },
    { value: 1568, label: '1568', title: t('推荐：常见视觉模型的分档上限') },
    { value: 2048, label: '2048', title: t('保留更多细节，体积与 token 更大') },
  ]

  useEffect(() => {
    if (!s.defaultWorkspace) {
      resolveDefaultWorkspace().then(setResolvedWorkspace)
    }
  }, [s.defaultWorkspace])

  function update<K extends keyof SettingsStore>(
    key: K,
    value: SettingsStore[K],
  ) {
    settingsState.setValue(key, value)
  }

  // 设置值被外部改变（水合 / 其它入口）时同步草稿，避免显示与真值不一致
  useEffect(() => {
    setWindowKInput(String(s.contextWindowTokens / 1000))
  }, [s.contextWindowTokens])

  /** 提交上下文窗口（k）：blur / 回车时校正；非法则回退到当前设置值 */
  function commitContextWindow() {
    const k = Number(windowKInput)
    if (Number.isFinite(k) && k > 0) {
      const tokens = Math.round(k * 1000)
      update('contextWindowTokens', tokens)
      setWindowKInput(String(tokens / 1000))
    } else {
      setWindowKInput(String(s.contextWindowTokens / 1000))
    }
  }

  // 设置值被外部改变（水合 / 其它入口）时同步草稿
  useEffect(() => {
    setArchiveDaysInput(String(s.sessionAutoArchiveDays))
  }, [s.sessionAutoArchiveDays])

  /**
   * 提交自动归档天数：blur / 回车时校正（越界夹到 1–3650）；非法则回退。
   * 提交后立即跑一次 —— 否则把 30 改成 1 要等到下一次定时检查才生效。
   */
  function commitAutoArchiveDays() {
    const raw = Number(archiveDaysInput)
    if (Number.isFinite(raw) && raw > 0) {
      const days = resolveAutoArchiveDays(raw)
      update('sessionAutoArchiveDays', days)
      setArchiveDaysInput(String(days))
      runAutoArchiveOnce()
    } else {
      setArchiveDaysInput(String(s.sessionAutoArchiveDays))
    }
  }

  // 设置值被外部改变（水合 / 其它入口）时同步草稿
  useEffect(() => {
    setCompressThresholdInput(String(s.contextAutoCompressThreshold))
  }, [s.contextAutoCompressThreshold])

  /** 提交自动压缩阈值：blur / 回车时夹到 1–100；非法则回退（判据侧还有一次校正） */
  function commitCompressThreshold() {
    const threshold = normalizeAutoCompressThreshold(compressThresholdInput)
    update('contextAutoCompressThreshold', threshold)
    setCompressThresholdInput(String(threshold))
  }

  // 设置值被外部改变（水合 / 其它入口）时同步草稿
  useEffect(() => {
    setContextThresholdInput(String(s.contextThresholdPercent))
  }, [s.contextThresholdPercent])

  /** 提交上下文硬阈值：blur / 回车时夹到 1–1000（空串 / 非法回默认 250，引擎侧判据再校正一次） */
  function commitContextThreshold() {
    const threshold = normalizeContextThresholdPercent(contextThresholdInput)
    update('contextThresholdPercent', threshold)
    setContextThresholdInput(String(threshold))
  }

  // 设置值被外部改变（水合 / 其它入口）时同步草稿
  useEffect(() => {
    setRetryCountInput(String(s.modelRequestRetryCount))
  }, [s.modelRequestRetryCount])

  /** 提交重试次数：blur / 回车时夹到 0–10；空值 / 非法回默认（Rust 侧还会再校正一次） */
  function commitRetryCount() {
    const count = normalizeModelRetryCount(retryCountInput)
    update('modelRequestRetryCount', count)
    setRetryCountInput(String(count))
  }

  // 设置值被外部改变（水合 / 其它入口）时同步草稿
  useEffect(() => {
    setAutoRespondTimeoutInput(String(s.autoRespondTimeoutSeconds))
  }, [s.autoRespondTimeoutSeconds])

  /** 提交自动回应倒计时：blur / 回车时夹到 1–120；空值 / 非法回默认 10（Rust 侧也会再校正） */
  function commitAutoRespondTimeout() {
    const secs = normalizeAutoRespondTimeoutSeconds(autoRespondTimeoutInput)
    update('autoRespondTimeoutSeconds', secs)
    setAutoRespondTimeoutInput(String(secs))
  }

  async function pickFolder() {
    try {
      const { open } = await import('@tauri-apps/plugin-dialog')
      const selected = await open({ directory: true, multiple: false })
      if (selected) {
        update('defaultWorkspace', selected.replace(/\\/g, '/'))
      }
    } catch {
      showToast(t('无法打开文件夹选择器'), 1500)
    }
  }

  return (
    <div className="chat-settings">
      <h2 className="section-title">{t('聊天设置')}</h2>

      <div className="section">
        <div className="setting-row">
          <div className="setting-label">
            <span className="label-text">{t('单次回复长度')}</span>
            <span className="label-desc">
              {t('单次回复的最大长度')}（{t('当前')}:{' '}
              {formatMaxTokens(s.maxTokens)}）
            </span>
          </div>
          <div className="setting-control">
            <Select
              value={s.maxTokens}
              onChange={(v) => update('maxTokens', v)}
              options={MAX_TOKENS_OPTIONS}
              width={120}
            />
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-label">
            <span className="label-text">{t('请求失败重试次数')}</span>
            <span className="label-desc">
              {tpl('模型请求失败后自动重试的次数（每次间隔 $__secs__ 秒）；0 = 不重试', {
                secs: MODEL_RETRY_DELAY_MS / 1000,
              })}
            </span>
          </div>
          <div className="setting-control">
            <div className="unit-input">
              <input
                type="number"
                min={MODEL_RETRY_COUNT_MIN}
                max={MODEL_RETRY_COUNT_MAX}
                step="1"
                aria-label={t('请求失败重试次数')}
                value={retryCountInput}
                onChange={(e) => setRetryCountInput(e.target.value)}
                onBlur={commitRetryCount}
                onKeyDown={(e) => {
                  // 同上下文窗口：number 输入框里回车不提交，主动失焦触发校正
                  if (e.key === 'Enter') {
                    (e.target as HTMLInputElement).blur()
                  }
                }}
              />
              <span className="unit">{t('次')}</span>
            </div>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-label">
            <span className="label-text">{t('默认工作目录')}</span>
            <span className="label-desc">{t('新建对话的默认工作目录')}</span>
          </div>
          <div className="setting-control">
            <div className="input-with-btn">
              <input
                type="text"
                className="text-input"
                value={s.defaultWorkspace}
                onChange={(e) => update('defaultWorkspace', e.target.value)}
                placeholder={resolvedWorkspace || t('未设置')}
                autoComplete="off"
              />
              <button
                className="folder-btn"
                onClick={pickFolder}
                title={t('选择文件夹')}>
                <FolderSvg fill="var(--text-secondary)" />
              </button>
            </div>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-label">
            <span className="label-text">{t('图片内容提取（本地）')}</span>
            <span className="label-desc">
              {t('在本地提取图片中的文字与界面元素后发送给模型，比直接发送图片更省 token')}
            </span>
          </div>
          <div className="setting-control">
            <label className="toggle">
              <input
                type="checkbox"
                aria-label={t('图片内容提取（本地）')}
                checked={s.imageVisionAnalyzeOptimize}
                onChange={(e) =>
                  update('imageVisionAnalyzeOptimize', e.target.checked)
                }
              />
              <span className="toggle-slider" />
            </label>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-label">
            <span className="label-text">{t('图片发送格式')}</span>
            <span className="label-desc">
              {t('图片按该格式存储；超出尺寸时等比缩小')}
            </span>
          </div>
          <div className="setting-control">
            <Select
              value={s.imageConvertFormat}
              onChange={(v) => update('imageConvertFormat', v)}
              options={IMAGE_FORMAT_OPTIONS}
              width={120}
            />
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-label">
            <span className="label-text">{t('图片最长边')}</span>
            <span className="label-desc">
              {t('发送前将长边缩至该尺寸以内，以减小请求体积与 token 消耗')}
            </span>
          </div>
          <div className="setting-control">
            <Select
              value={s.imageMaxDimension}
              onChange={(v) => update('imageMaxDimension', v)}
              options={IMAGE_MAX_DIMENSION_OPTIONS}
              width={120}
            />
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-label">
            <span className="label-text">{t('图片预览自动识别文字')}</span>
          </div>
          <div className="setting-control">
            <label className="toggle">
              <input
                type="checkbox"
                aria-label={t('图片预览自动识别文字')}
                checked={s.imageOcrAutoPreview}
                onChange={(e) =>
                  update('imageOcrAutoPreview', e.target.checked)
                }
              />
              <span className="toggle-slider" />
            </label>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-label">
            <span className="label-text">{t('隐藏思考过程')}</span>
            <span className="label-desc">
              {t('隐藏工具调用的思考过程消息，让对话更简洁')}
            </span>
          </div>
          <div className="setting-control">
            <label className="toggle">
              <input
                type="checkbox"
                aria-label={t('隐藏思考过程')}
                checked={s.hideToolCallThink}
                onChange={(e) => update('hideToolCallThink', e.target.checked)}
              />
              <span className="toggle-slider" />
            </label>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-label">
            <span className="label-text">{t('AI 生成标题')}</span>
            <span className="label-desc">
              {t('根据对话内容自动生成标题；关闭后用首条消息代替')}
            </span>
          </div>
          <div className="setting-control">
            <label className="toggle">
              <input
                type="checkbox"
                aria-label={t('AI 生成标题')}
                checked={s.aiGenerateTitle}
                onChange={(e) => update('aiGenerateTitle', e.target.checked)}
              />
              <span className="toggle-slider" />
            </label>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-label">
            <span className="label-text">{t('上下文压缩方式')}</span>
            <span className="label-desc">
              {t('点击 token 环压缩上下文时采用的方式')}
            </span>
          </div>
          <div className="setting-control">
            <Select
              value={s.contextCompressMode}
              onChange={(v) =>
                update(
                  'contextCompressMode',
                  v as SettingsStore['contextCompressMode'],
                )
              }
              options={COMPRESS_MODE_OPTIONS}
              width={160}
            />
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-label">
            <span className="label-text">{t('上下文自动压缩')}</span>
            <span className="label-desc">
              {t('AI 回复结束后若上下文占用达到下面的阈值，自动用上面的压缩方式压缩一次')}
            </span>
          </div>
          <div className="setting-control">
            <label className="toggle">
              <input
                type="checkbox"
                aria-label={t('上下文自动压缩')}
                checked={s.contextAutoCompress}
                onChange={(e) =>
                  update('contextAutoCompress', e.target.checked)
                }
              />
              <span className="toggle-slider" />
            </label>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-label">
            <span className="label-text">{t('自动压缩阈值')}</span>
            <span className="label-desc">
              {t('上下文占用达到该比例时自动压缩（100% = token 环满环）')}
            </span>
          </div>
          <div className="setting-control">
            <div className="unit-input">
              <input
                type="number"
                min={AUTO_COMPRESS_THRESHOLD_MIN}
                max={AUTO_COMPRESS_THRESHOLD_MAX}
                step="1"
                aria-label={t('自动压缩阈值')}
                value={compressThresholdInput}
                onChange={(e) => setCompressThresholdInput(e.target.value)}
                onBlur={commitCompressThreshold}
                onKeyDown={(e) => {
                  // 回车在 number 输入框里不提交表单 —— 主动失焦即触发校正
                  if (e.key === 'Enter') {
                    (e.target as HTMLInputElement).blur()
                  }
                }}
              />
              <span className="unit">%</span>
            </div>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-label">
            <span className="label-text">{t('上下文阈值')}</span>
            <span className="label-desc">
              {tpl(
                '上下文占用超过该比例时：自动继续开启则先自动压缩再继续本轮，否则立即终止本轮对话（100% = 上下文窗口，默认 250% = 窗口的 2.5 倍）；当前阈值约 $__tokens__',
                {
                  tokens: formatTokenCount(
                    contextThresholdTokens(
                      s.contextWindowTokens,
                      s.contextThresholdPercent,
                    ),
                  ),
                },
              )}
            </span>
          </div>
          <div className="setting-control">
            <div className="unit-input">
              <input
                type="number"
                min={CONTEXT_THRESHOLD_MIN}
                max={CONTEXT_THRESHOLD_MAX}
                step="1"
                aria-label={t('上下文阈值')}
                value={contextThresholdInput}
                onChange={(e) => setContextThresholdInput(e.target.value)}
                onBlur={commitContextThreshold}
                onKeyDown={(e) => {
                  // 回车在 number 输入框里不提交表单 —— 主动失焦即触发校正
                  if (e.key === 'Enter') {
                    (e.target as HTMLInputElement).blur()
                  }
                }}
              />
              <span className="unit">%</span>
            </div>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-label">
            <span className="label-text">{t('上下文窗口')}</span>
            <span className="label-desc">
              {t('token 环显示 100% 时对应的 token 数')}
            </span>
          </div>
          <div className="setting-control">
            <div className="unit-input">
              <input
                type="number"
                min="1"
                step="1"
                aria-label={t('上下文窗口')}
                value={windowKInput}
                onChange={(e) => setWindowKInput(e.target.value)}
                onBlur={commitContextWindow}
                onKeyDown={(e) => {
                  // 回车在 number 输入框里不提交表单 —— 主动失焦即触发校正
                  if (e.key === 'Enter') {
                    (e.target as HTMLInputElement).blur()
                  }
                }}
              />
              <span className="unit">k</span>
            </div>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-label">
            <span className="label-text">{t('提问在对话内回答')}</span>
            <span className="label-desc">
              {t('开启后，提问显示在所属对话下方，进入该对话时作答；关闭则弹窗提醒')}
            </span>
          </div>
          <div className="setting-control">
            <label className="toggle">
              <input
                type="checkbox"
                aria-label={t('提问在对话内回答')}
                checked={s.userChoiceInline}
                onChange={(e) => update('userChoiceInline', e.target.checked)}
              />
              <span className="toggle-slider" />
            </label>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-label">
            <span className="label-text">{t('授权请求在对话内处理')}</span>
            <span className="label-desc">
              {t('开启后，授权请求显示在所属对话下方，进入该对话时处理')}
            </span>
          </div>
          <div className="setting-control">
            <label className="toggle">
              <input
                type="checkbox"
                aria-label={t('授权请求在对话内处理')}
                checked={s.authorizationInline}
                onChange={(e) => update('authorizationInline', e.target.checked)}
              />
              <span className="toggle-slider" />
            </label>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-label">
            <span className="label-text">{t('AI 自动回应倒计时')}</span>
            <span className="label-desc">
              {t(
                '开启自动继续或 AI 自动回应后，交互弹窗会倒计时，期间后台调裁决器；超时无人应答即自动恢复（默认 10 秒，范围 1–120）—— 单选取第一项、多选回复「由你决定」、授权类拒绝',
              )}
            </span>
          </div>
          <div className="setting-control">
            <div className="unit-input">
              <input
                type="number"
                min={AUTO_RESPOND_TIMEOUT_SECS_MIN}
                max={AUTO_RESPOND_TIMEOUT_SECS_MAX}
                step="1"
                aria-label={t('AI 自动回应倒计时')}
                value={autoRespondTimeoutInput}
                onChange={(e) => setAutoRespondTimeoutInput(e.target.value)}
                onBlur={commitAutoRespondTimeout}
                onKeyDown={(e) => {
                  // 回车在 number 输入框里不提交表单 —— 主动失焦即触发校正
                  if (e.key === 'Enter') {
                    (e.target as HTMLInputElement).blur()
                  }
                }}
              />
              <span className="unit">s</span>
            </div>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-label">
            <span className="label-text">{t('自动切换到前台')}</span>
            <span className="label-desc">
              {t('AI 回复完成或需要选择时，若窗口未激活则自动置前')}
            </span>
          </div>
          <div className="setting-control">
            <label className="toggle">
              <input
                type="checkbox"
                aria-label={t('自动切换到前台')}
                checked={s.forceWindowActive}
                onChange={(e) =>
                  update('forceWindowActive', e.target.checked)
                }
              />
              <span className="toggle-slider" />
            </label>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-label">
            <span className="label-text">{t('关闭窗口时隐藏到托盘')}</span>
            <span className="label-desc">
              {t('点关闭仅隐藏窗口，AI 继续在后台运行；从托盘菜单可退出')}
            </span>
          </div>
          <div className="setting-control">
            <label className="toggle">
              <input
                type="checkbox"
                aria-label={t('关闭窗口时隐藏到托盘')}
                checked={s.closeToTray}
                onChange={(e) => update('closeToTray', e.target.checked)}
              />
              <span className="toggle-slider" />
            </label>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-label">
            <span className="label-text">{t('回复完成时提醒我')}</span>
            <span className="label-desc">
              {t('窗口未显示或未激活时提醒你')}
            </span>
          </div>
          <div className="setting-control">
            <label className="toggle">
              <input
                type="checkbox"
                aria-label={t('回复完成时提醒我')}
                checked={s.notifyOnComplete}
                onChange={(e) => update('notifyOnComplete', e.target.checked)}
              />
              <span className="toggle-slider" />
            </label>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-label">
            <span className="label-text">{t('预加载技能元数据')}</span>
            <span className="label-desc">
              {t('启动时预加载技能描述，响应更快，但会提前消耗 token')}
            </span>
          </div>
          <div className="setting-control">
            <label className="toggle">
              <input
                type="checkbox"
                aria-label={t('预加载技能元数据')}
                checked={s.skillMetaPreload}
                onChange={(e) => update('skillMetaPreload', e.target.checked)}
              />
              <span className="toggle-slider" />
            </label>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-label">
            <span className="label-text">{t('最大工具调用轮数')}</span>
            <span className="label-desc">
              {t('单次对话中连续调用工具的最大轮数')}
            </span>
          </div>
          <div className="setting-control">
            <Select
              value={s.maxToolRounds}
              onChange={(v) => update('maxToolRounds', v)}
              options={MAX_TOOL_ROUNDS_OPTIONS}
              width={120}
            />
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-label">
            <span className="label-text">{t('侧边栏分组')}</span>
            <span className="label-desc">{t('对话列表的分组方式')}</span>
          </div>
          <div className="setting-control">
            <div className="segmented-control">
              {SESSION_GROUP_OPTIONS.map((opt) => (
                <button
                  key={opt.value}
                  className={`segment ${s.sessionGroupType === opt.value ? 'active' : ''}`}
                  onClick={() => update('sessionGroupType', opt.value)}>
                  {opt.label}
                </button>
              ))}
            </div>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-label">
            <span className="label-text">{t('自动归档闲置对话')}</span>
            <span className="label-desc">
              {t('超过设定天数没有新消息的对话自动归档；置顶、运行中以及当前打开的对话不受影响')}
            </span>
          </div>
          <div className="setting-control">
            <label className="toggle">
              <input
                type="checkbox"
                aria-label={t('自动归档闲置对话')}
                checked={s.sessionAutoArchiveEnabled}
                onChange={(e) => {
                  update('sessionAutoArchiveEnabled', e.target.checked)
                  // 打开开关本就期望「立刻清掉闲置的」，走一次判定（关闭时是空操作）
                  runAutoArchiveOnce()
                }}
              />
              <span className="toggle-slider" />
            </label>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-label">
            <span className="label-text">{t('自动归档天数')}</span>
            <span className="label-desc">
              {t('最后一条消息距今超过该天数即归档')}
            </span>
          </div>
          <div className="setting-control">
            <div className="unit-input">
              <input
                type="number"
                min={AUTO_ARCHIVE_MIN_DAYS}
                max={AUTO_ARCHIVE_MAX_DAYS}
                step="1"
                aria-label={t('自动归档天数')}
                value={archiveDaysInput}
                disabled={!s.sessionAutoArchiveEnabled}
                onChange={(e) => setArchiveDaysInput(e.target.value)}
                onBlur={commitAutoArchiveDays}
                onKeyDown={(e) => {
                  // 同上下文窗口：number 输入框里回车不提交，主动失焦触发校正
                  if (e.key === 'Enter') {
                    (e.target as HTMLInputElement).blur()
                  }
                }}
              />
              <span className="unit">{t('天')}</span>
            </div>
          </div>
        </div>
      </div>
    </div>
  )
}

export default observer(ChatSettings)
