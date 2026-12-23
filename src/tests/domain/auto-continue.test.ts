/**
 * 自动继续（auto-continue）的前端口径 —— 与 Rust `agent/auto_continue.rs` / `agent/types.rs`
 * 同一组常量与默认值（铁律 1）。
 * 次数越界一律夹到 1–100（引擎侧同样夹取，这里只守前端输入框 / 落库前的规范化）；
 * 会话级配置缺省字段按默认（关 / 30 / 空串）。
 */
import { describe, it, expect } from 'vitest'
import {
  AUTO_CONTINUE_MAX_ROUNDS_MAX,
  AUTO_CONTINUE_MAX_ROUNDS_MIN,
  DEFAULT_AUTO_CONTINUE_MAX_ROUNDS,
  autoContinueOf,
  normalizeAutoContinue,
  normalizeAutoContinueMaxRounds,
} from '@/domain/chat/auto-continue'

describe('normalizeAutoContinueMaxRounds', () => {
  it('默认值与上下界与 Rust 一致（30 / 1 / 100）', () => {
    expect(DEFAULT_AUTO_CONTINUE_MAX_ROUNDS).toBe(30)
    expect(AUTO_CONTINUE_MAX_ROUNDS_MIN).toBe(1)
    expect(AUTO_CONTINUE_MAX_ROUNDS_MAX).toBe(100)
  })

  it('合法值取整保留', () => {
    expect(normalizeAutoContinueMaxRounds(1)).toBe(1)
    expect(normalizeAutoContinueMaxRounds(25)).toBe(25)
    expect(normalizeAutoContinueMaxRounds(100)).toBe(100)
    expect(normalizeAutoContinueMaxRounds('30')).toBe(30)
    expect(normalizeAutoContinueMaxRounds(2.6)).toBe(3)
  })

  it('越界夹到 1–100', () => {
    expect(normalizeAutoContinueMaxRounds(0)).toBe(1)
    expect(normalizeAutoContinueMaxRounds(-5)).toBe(1)
    expect(normalizeAutoContinueMaxRounds(999)).toBe(100)
  })

  it('非法输入回退默认值', () => {
    expect(normalizeAutoContinueMaxRounds('')).toBe(DEFAULT_AUTO_CONTINUE_MAX_ROUNDS)
    expect(normalizeAutoContinueMaxRounds('abc')).toBe(DEFAULT_AUTO_CONTINUE_MAX_ROUNDS)
    expect(normalizeAutoContinueMaxRounds(undefined)).toBe(DEFAULT_AUTO_CONTINUE_MAX_ROUNDS)
    expect(normalizeAutoContinueMaxRounds(null)).toBe(DEFAULT_AUTO_CONTINUE_MAX_ROUNDS)
    expect(normalizeAutoContinueMaxRounds(NaN)).toBe(DEFAULT_AUTO_CONTINUE_MAX_ROUNDS)
  })
})

describe('会话级自动继续配置（Session.autoContinue）', () => {
  it('缺省 / 老会话无该字段 → 关 / 30 / 空串（与 Rust AutoContinuePrefs::default 同口径）', () => {
    expect(normalizeAutoContinue(undefined)).toEqual({
      enabled: false,
      maxRounds: 30,
      stopPrompt: '',
    })
    expect(autoContinueOf(undefined)).toEqual({
      enabled: false,
      maxRounds: 30,
      stopPrompt: '',
    })
    expect(autoContinueOf({})).toEqual({ enabled: false, maxRounds: 30, stopPrompt: '' })
  })

  it('enabled 只认布尔 true；脏值按关；部分字段补默认', () => {
    expect(normalizeAutoContinue({ enabled: true }).enabled).toBe(true)
    expect(normalizeAutoContinue({ enabled: 'true' as unknown as boolean }).enabled).toBe(false)
    expect(normalizeAutoContinue({ enabled: 1 as unknown as boolean }).enabled).toBe(false)
    const partial = normalizeAutoContinue({ enabled: true })
    expect(partial.maxRounds).toBe(30)
    expect(partial.stopPrompt).toBe('')
  })

  it('次数越界校正；stopPrompt 取原串（trim 由提交方做）', () => {
    expect(normalizeAutoContinue({ maxRounds: 999 }).maxRounds).toBe(100)
    expect(normalizeAutoContinue({ maxRounds: 0 }).maxRounds).toBe(1)
    expect(normalizeAutoContinue({ stopPrompt: ' 条件 ' }).stopPrompt).toBe(' 条件 ')
  })
})
