// 主题色的运行期派生（桌面端 `src/ui/theme/accentPalette.ts` 的镜像）。
//
// 为什么本端要自己算一遍：nsh 的 token 是构建期的（theme.json），色板之外的任意色只有运行期
// 才知道；而 `setTheme()` 是**整份替换**，所以「换主题色」= `BASE_THEME` 全量 + 下面这几个
// token 换值（`BASE_THEME` 由 `scripts/gen-theme.mjs` 从 theme.json 生成）。
//
// ⚠️ 派生系数与桌面端逐字一致（`ACCENT_MIX` ↔ theme.scss 的 `$accent-mix-*`，`DARK_BG_PRIMARY`
// ↔ `$dark-bg-primary`）：两边算出的值不同的话，同一个主题色在两端的观感就是两个颜色。
// 只是 token 名不同 —— 桌面端叫 `--primary-fg` / `--primary-bar-fg`，本端叫 `primary-foreground`。

import type { Theme } from 'nsh'
import { normalizeHex } from '../domain/hex-color'
import { BASE_THEME } from './base-theme'

/** 规范化实现只在 `domain/hex-color.ts` 一处（设置表单也要它）；这里转出去，原来 import 这里的地方不用改。 */
export { normalizeHex }

/** 亮 / 暗两档（取值与 `colorScheme()` 一致）。 */
export type AccentTheme = 'light' | 'dark'

/** 受主题色影响的 token（**只有这些**；其余一律照 `BASE_THEME` 原样）。 */
export const ACCENT_TOKENS = [
  'primary',
  'primary-foreground',
  'primary-hover',
  'primary-soft',
  'primary-fill',
  'primary-bar',
  'focus-ring',
  'focus-shadow',
] as const

export type AccentToken = (typeof ACCENT_TOKENS)[number]

export type AccentTokens = Record<AccentToken, string>

/**
 * 派生系数（权重 = `mix(前者, 后者, 权重)` 里前者的占比）。与桌面端 `ACCENT_MIX` 一一对应。
 */
export const ACCENT_MIX = {
  /** 亮色：primary-hover = mix(brand, #000, 87%) 压暗一档 */
  lightHoverBrand: 0.87,
  /** 亮色：primary-soft = mix(brand, #fff, 8%) 薄涂 */
  lightSoftBrand: 0.08,
  /** 暗色：primary = mix(brand, #fff, 82%) 提亮一档（深底上深色不够跳） */
  darkPrimaryBrand: 0.82,
  /** 暗色：primary-hover = mix(brand, #fff, 66%) */
  darkHoverBrand: 0.66,
  /** 暗色：primary-soft = mix(primary, 暗色底, 21%) */
  darkSoftPrimary: 0.21,
  /** 暗色：primary-bar = mix(primary, #000, 45%) */
  darkBarPrimary: 0.45,
  /** 暗色：primary-fill = mix(primary, #000, 62%) */
  darkFillPrimary: 0.62,
} as const

/** 暗色档的底（theme.json 的 `dark.background`）：`primary-soft` 往它上面薄涂。 */
export const DARK_BG_PRIMARY = '#1e1e2e'

/** 默认品牌基色（与 theme.json 的 light.primary 同值）；设置为空串 = 用它。 */
export const DEFAULT_ACCENT = '#4f46e5'

/** 预设色板（与桌面端 `ACCENT_PRESETS` 同名同色，顺序即界面上的顺序）。全部是中深色 —— 前景判定后都是白字。 */
export const ACCENT_PRESETS: ReadonlyArray<{ name: string; label: string; color: string }> = [
  { name: 'indigo', label: '靛蓝', color: '#4f46e5' },
  { name: 'blue', label: '蓝', color: '#2563eb' },
  { name: 'cyan', label: '青', color: '#0e7490' },
  { name: 'teal', label: '蓝绿', color: '#0f766e' },
  { name: 'green', label: '绿', color: '#15803d' },
  { name: 'orange', label: '橙', color: '#c2410c' },
  { name: 'purple', label: '紫', color: '#9333ea' },
  { name: 'pink', label: '粉', color: '#db2777' },
  { name: 'graphite', label: '石墨', color: '#475569' },
]

/** 品牌底上两个前景候选（与桌面端 `-on-color` 同值）。 */
const FG_ON_LIGHT = '#ffffff'
const FG_ON_DARK = '#1a1a1a'

interface Rgb {
  r: number
  g: number
  b: number
}

const WHITE: Rgb = { r: 255, g: 255, b: 255 }
const BLACK: Rgb = { r: 0, g: 0, b: 0 }
const FG_DARK_RGB: Rgb = { r: 26, g: 26, b: 26 }

/**
 * 规范化用户输入：支持 `#rgb` / `#rrggbb`（`#` 可省）→ `#rrggbb` 小写；不是合法颜色返回 `null`。
 *
 * 实现与文档在 `domain/hex-color.ts`：那边是唯一源，Rust 侧 `host_settings.rs::normalize_accent`
 * 与它逐字对齐。
 */

function parseRgb(hex: string): Rgb | null {
  const normalized = normalizeHex(hex)
  if (!normalized) return null
  return {
    r: Number.parseInt(normalized.slice(1, 3), 16),
    g: Number.parseInt(normalized.slice(3, 5), 16),
    b: Number.parseInt(normalized.slice(5, 7), 16),
  }
}

/** RGB → `#rrggbb` 小写（先取整再转，与 SCSS 侧一致）。 */
function toHex(c: Rgb): string {
  const pair = (n: number) => Math.round(n).toString(16).padStart(2, '0')
  return `#${pair(c.r)}${pair(c.g)}${pair(c.b)}`
}

/** 带 alpha 的十六进制（框架吃 `#rrggbbaa`；`rgba()` 在这里不会被解析成颜色）。 */
function withAlpha(hex: string, alpha: string): string {
  return `${hex}${alpha}`
}

/** sRGB 空间线性混合（= SCSS 的 `color.mix`）：逐通道加权，**不取整**（下一级派生基于它）。 */
function mixSrgb(a: Rgb, b: Rgb, weightOfA: number): Rgb {
  const w = weightOfA
  return {
    r: a.r * w + b.r * (1 - w),
    g: a.g * w + b.g * (1 - w),
    b: a.b * w + b.b * (1 - w),
  }
}

function linearChannel(v: number): number {
  const s = v / 255
  return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4)
}

function relativeLuminance(c: Rgb): number {
  return 0.2126 * linearChannel(c.r) + 0.7152 * linearChannel(c.g) + 0.0722 * linearChannel(c.b)
}

function contrastRatio(a: Rgb, b: Rgb): number {
  const la = relativeLuminance(a)
  const lb = relativeLuminance(b)
  const hi = Math.max(la, lb)
  const lo = Math.min(la, lb)
  return (hi + 0.05) / (lo + 0.05)
}

/** 底色 → 前景色：黑 / 白里对比度更高的那一档（按对比度而不是亮度阈值：阈值在某段颜色上必然选错）。 */
export function onColor(bg: Rgb): string {
  return contrastRatio(bg, WHITE) >= contrastRatio(bg, FG_DARK_RGB) ? FG_ON_LIGHT : FG_ON_DARK
}

/**
 * 派生整套品牌 token（与桌面端 `accentTokens()` 逐值等价）。
 * @param baseHex 品牌基色（`#rrggbb`）；@param theme light / dark
 */
export function accentTokens(baseHex: string, theme: AccentTheme): AccentTokens {
  const base = parseRgb(baseHex)
  if (!base) throw new Error(`accentTokens: 非法颜色 ${baseHex}`)
  const dark = parseRgb(DARK_BG_PRIMARY)
  if (!dark) throw new Error('accentTokens: DARK_BG_PRIMARY 不是合法颜色')

  let primary = base
  let hover = mixSrgb(base, BLACK, ACCENT_MIX.lightHoverBrand)
  let soft = mixSrgb(base, WHITE, ACCENT_MIX.lightSoftBrand)
  let bar = base
  let fill = base

  if (theme === 'dark') {
    primary = mixSrgb(base, WHITE, ACCENT_MIX.darkPrimaryBrand)
    hover = mixSrgb(base, WHITE, ACCENT_MIX.darkHoverBrand)
    soft = mixSrgb(primary, dark, ACCENT_MIX.darkSoftPrimary)
    bar = mixSrgb(primary, BLACK, ACCENT_MIX.darkBarPrimary)
    fill = mixSrgb(primary, BLACK, ACCENT_MIX.darkFillPrimary)
  }

  const primaryHex = toHex(primary)
  return {
    primary: primaryHex,
    'primary-foreground': onColor(fill),
    'primary-hover': toHex(hover),
    'primary-soft': toHex(soft),
    'primary-fill': toHex(fill),
    'primary-bar': toHex(bar),
    // 焦点环 / 焦点投影：主色 + 固定 alpha（与 theme.json 的 #4f46e5a6 / #4f46e526 同档）
    'focus-ring': withAlpha(primaryHex, 'a6'),
    'focus-shadow': withAlpha(primaryHex, '26'),
  }
}

/**
 * 生成要交给 `setTheme()` 的整份主题。
 *
 * `baseHex` 为空 / 不是合法颜色 → `null`（= `setTheme(null)`，回到 nsh.json 构建时的那份）。
 * 否则交上 `BASE_THEME` 全量、只换 `ACCENT_TOKENS` 这 8 个 —— 少交一个 token，
 * 它就会掉回 shadcn 默认值（探针实测，见 `docs/nsh-client/08` §8.43）。
 */
export function themeWithAccent(baseHex: string): Theme | null {
  const hex = normalizeHex(baseHex)
  if (!hex) return null
  const light = accentTokens(hex, 'light')
  const dark = accentTokens(hex, 'dark')
  return {
    cssVars: {
      theme: { ...BASE_THEME.cssVars.theme },
      light: { ...BASE_THEME.cssVars.light, ...light },
      dark: { ...BASE_THEME.cssVars.dark, ...dark },
    },
  }
}
