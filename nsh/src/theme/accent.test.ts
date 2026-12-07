// 主题色派生的两条底线：**镜像不走样**（默认色算出来必须等于 theme.json 里现有的值）、
// **只动该动的 token**（其余一律照 BASE_THEME，少交一个就掉回 shadcn 默认）。

import { expect, test } from 'nsh/test'
import { BASE_THEME } from './base-theme'
import {
  ACCENT_TOKENS,
  DEFAULT_ACCENT,
  accentTokens,
  normalizeHex,
  onColor,
  themeWithAccent,
} from './accent'

test('默认色派生 = theme.json 现有值（亮 / 暗两档逐项对拍）', () => {
  for (const theme of ['light', 'dark'] as const) {
    const derived = accentTokens(DEFAULT_ACCENT, theme)
    const actual = (theme === 'light' ? BASE_THEME.cssVars.light : BASE_THEME.cssVars.dark)!
    for (const token of ACCENT_TOKENS) {
      expect(derived[token]).toBe(String(actual[token]))
    }
  }
})

test('换主题色只换那 8 个 token，其余（card / sidebar / tool / radius）原样', () => {
  const themed = themeWithAccent('#C2410C')
  expect(themed).not.toBe(null)
  const light = themed!.cssVars.light!
  const dark = themed!.cssVars.dark!
  expect(light.primary).toBe('#c2410c')
  expect(dark.primary === BASE_THEME.cssVars.dark!.primary).toBe(false)
  // 不是品牌的那些：一个字都不能动
  for (const token of ['card', 'sidebar', 'tool', 'assistant-bubble', 'border', 'search-hit']) {
    expect(light[token]).toBe(BASE_THEME.cssVars.light![token])
    expect(dark[token]).toBe(BASE_THEME.cssVars.dark![token])
  }
  // `cssVars.theme` 必须跟着交上去：漏了它 radius 会变 0（圆角全平）
  expect(themed!.cssVars.theme).toEqual(BASE_THEME.cssVars.theme)
})

test('空串 / 非法色 → null（= setTheme(null)，回到构建时那份主题）', () => {
  expect(themeWithAccent('')).toBe(null)
  expect(themeWithAccent('   ')).toBe(null)
  expect(themeWithAccent('nope')).toBe(null)
  expect(themeWithAccent('#12345')).toBe(null)
})

test('normalizeHex：#RGB 展开、# 可省、大小写归一', () => {
  expect(normalizeHex('#4f46e5')).toBe('#4f46e5')
  expect(normalizeHex('4F46E5')).toBe('#4f46e5')
  expect(normalizeHex('#4F4')).toBe('#44ff44')
  expect(normalizeHex('#12345')).toBe(null)
  expect(normalizeHex('')).toBe(null)
})

test('前景色按对比度选（白底配深字、黑底配白字）', () => {
  expect(onColor({ r: 255, g: 255, b: 255 })).toBe('#1a1a1a')
  expect(onColor({ r: 0, g: 0, b: 0 })).toBe('#ffffff')
  // 品牌预设色全是中深色：主色上的字都该是白色（与桌面端「预设色板全配白字」一致）
  for (const preset of ['#4f46e5', '#2563eb', '#0e7490', '#0f766e', '#15803d', '#c2410c', '#9333ea', '#db2777', '#475569']) {
    expect(accentTokens(preset, 'light')['primary-foreground']).toBe('#ffffff')
  }
})
