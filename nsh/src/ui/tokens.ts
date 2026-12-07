// 控件层的外观常量（M7 §4；B1 地基按 docs/nsh-client/ui-parity 02–06 篇补齐）。
//
// ⚠️ 颜色**不许**写 `var(--token)`：nsh 的样式值是按颜色解析的，`var(...)` 会被当成
// 非法值**静默丢弃**（只在无头日志里留一行 `warn invalid value for style`），
// 页面看起来就是「什么都没上色」。两种合法写法只有：
// - 类名（`bg-card` / `text-muted-foreground`）—— 深浅色切换由引擎解析变量，不用重渲染；
// - `token('card')` —— 已解析成真实颜色，用在类名表达不了的地方（图标 tintColor、描边色）。
// 十六进制仍然只允许出现在 theme.json 里。
//
// 这里的常量分四组：**颜色**（`color()`）、**圆角 / 描边 / 投影**（02、04 篇）、
// **字号与行高**（03 篇）、**字体族**。改外观先改这里或 theme.json，页面不自己写数。

import { colorScheme, signal, token } from 'nsh'

/** 主题 token 的名字（`token()` 的参数）。 */
export type TokenName = Parameters<typeof token>[0]

/** 颜色型 token（去掉 `radius` 这类数值 token：`token()` 的返回类型是两者之并）。 */
export type ColorToken = Exclude<TokenName, 'radius'>

/** 取一个已解析的颜色。类名表达不了的地方（图标 tintColor、描边、光标）才用它。 */
export function color(name: ColorToken): string {
  return token(name) as string
}

/**
 * 主题色 → `rgba()`：投影这类值要带 alpha，而 token 本身是纯十六进制。
 *
 * 为什么不在页面里写 `rgba(...)`：那等于把品牌色再拄一份（改 theme.json 时投影不跟）。
 * 为什么不靠 `#rrggbbaa`：引擎的颜色解析器吃 8 位十六进制与否未验（B0 未测），这里自己拆。
 */
export function rgbaOf(name: ColorToken, alpha: number): string {
  const hex = color(name).trim()
  const short = /^#([0-9a-f])([0-9a-f])([0-9a-f])$/i.exec(hex)
  const full = short ? `#${short[1]}${short[1]}${short[2]}${short[2]}${short[3]}${short[3]}` : hex
  const matched = /^#([0-9a-f]{6})/i.exec(full)
  if (!matched) return hex
  const value = parseInt(matched[1], 16)
  const r = (value >> 16) & 0xff
  const g = (value >> 8) & 0xff
  const b = value & 0xff
  return `rgba(${r}, ${g}, ${b}, ${alpha})`
}

/** 主圆角（theme.json 的 `theme.radius`，0.625rem = 10px）：卡片、输入框、按钮的中档。 */
export const RADIUS = token('radius') as number

/**
 * 圆角阶梯（04 篇 §3 / §5.1）：桌面端是**按形状分档**，不是「一个主值加减」。
 *
 * ⚠️ `RADIUS` 本身不动（它来自 theme.json，改它会牵动全站）；
 * 下面这些只用在「明确对应桌面端某一档」的地方（菜单、工具卡、气泡……）。
 */
export const RADIUS_XS = 4 // 菜单项、行内代码、kbd
export const RADIUS_SM = 6 // 菜单外框、工具卡、图标按钮
export const RADIUS_MD = 8 // 思考块、代码块、tooltip、卡片、错误条
export const RADIUS_LG = 10 // 输入区大容器、feedback
export const RADIUS_XL = 12 // 检索面板（内层）
export const RADIUS_2XL = 14 // 检索面板（外框）
export const RADIUS_BUBBLE = 16 // 气泡的大角
export const RADIUS_BUBBLE_CORNER = 4 // 气泡朝头像那侧的尖角

/** 嵌套元素（选项行、确认面板）的圆角：比外层收 2pt，最小 2。 */
export const RADIUS_INNER = Math.max((RADIUS as number) - 2, 2)

/** 1px 描边（桌面端绝大多数边框）。 */
export const BORDER_WIDTH = 1

/** 焦点环 / 拖拽虚线的 2px。 */
export const BORDER_WIDTH_THICK = 2

/**
 * 三档字号表：**逐项拄桌面端** `theme.scss` 的 `[data-font-size=…]` 三组（不是乘系数：
 * 桌面端 small→large 不是同一个比例，2xl 以上两档都跳 2）。
 *
 * ⚠️ 唯一源就是这三组：页面里不许写裸 px（写死的那些已改成 `font('md')` 这类，
 * 否则换档时它们不跟，界面会出现「一半字大一半字小」）。
 */
export const FONT_LEVELS = {
  small: { '2xs': 9, xs: 10, sm: 11, md: 12, base: 13, lg: 14, xl: 15, '2xl': 16, '3xl': 18, '4xl': 20 },
  medium: { '2xs': 10, xs: 11, sm: 12, md: 13, base: 14, lg: 15, xl: 16, '2xl': 18, '3xl': 20, '4xl': 22 },
  large: { '2xs': 11, xs: 12, sm: 13, md: 14, base: 15, lg: 16, xl: 18, '2xl': 20, '3xl': 22, '4xl': 24 },
} as const

export type FontLevel = keyof typeof FONT_LEVELS
export type FontTier = keyof (typeof FONT_LEVELS)['medium']

/**
 * 当前档位（全局 signal，初始中档）。
 *
 * 为什么用 signal 而不是「重建整棵树」：`font()` 在渲染期读它，读过的地方会跟着重排
 * （探针实测，见 `docs/nsh-client/08` §8.43）；重建整棵树会连带丢掉输入框焦点与滚动位置。
 */
const level = signal<FontLevel>('medium')

/** 当前字号档位（设置页要显示它）。 */
export function fontLevel(): FontLevel {
  return level()
}

/** 换档（设置里改完立即生效；同值不写，避免无谓重排）。 */
export function setFontLevel(next: FontLevel): void {
  if (next !== level()) level.set(next)
}

/** 中档（基准档：与桌面端不带 `data-font-size` 时同一组数）。 */
export const FONT = FONT_LEVELS.medium

/** 取一档字号（**必须在渲染期调用**：它在渲染期读当前档位的 signal）。 */
export function font(tier: FontTier): number {
  return FONT_LEVELS[level()][tier]
}

/**
 * 相对行高（桌面端口径：`1.6` / `1.7` / `1.5`，见 03 篇 §1.2）。
 *
 * ⚠️ nsh 的 `lineHeight` 只有 `number` 一支（没有 em / 百分比），按**点**算，
 * 所以相对行高要自己乘：`lineHeight: lineHeightOf(font('sm'), LINE.reasoning)`。
 */
export const LINE = {
  /** 消息正文（`.message-content`） */
  body: 1.6,
  /** Markdown 正文（`.markdown-renderer`） */
  markdown: 1.7,
  /** 思考正文、代码 */
  reasoning: 1.5,
  /** 标题（`md-h1..h4`） */
  title: 1.35,
} as const

/** 相对行高 → 点数。`ratio` 用 `LINE` 里的档位。 */
export function lineHeightOf(size: number, ratio: number): number {
  return Math.round(size * ratio)
}

/**
 * 界面字体族：桌面端自带 `AlimamaAgileVF-Thin`（woff2），本端嵌不了 → 系统字体栈兜底。
 * 覆盖 Windows / macOS / Linux 的中英文首选，最后落 `sans-serif`。
 */
export const UI_FONT =
  '-apple-system, "Segoe UI Variable Text", "Segoe UI", "Microsoft YaHei UI", "PingFang SC", "Hiragino Sans GB", "Noto Sans CJK SC", sans-serif'

/**
 * 等宽字体族（diff 块、需要对齐的代码片段用）。
 * 顺序与字面**照抄桌面端** `--code-font-family`：第一个命中的就是实际用的。
 * **别在页面里手写字体名** —— 换字体只改这一处。
 */
export const MONO_FONT =
  "Consolas, 'JetBrains Mono', 'Fira Code', 'Cascadia Code', 'SF Mono', 'Courier New', monospace"

/**
 * 投影（桌面端 `--shadow-md` 与几处专用值，见 04 篇 §4.2 / §5.5）。
 *
 * ⚠️ 亮暗两档不一样（暗色要更深更大），**不要直接引常量**：用 `shadowMd()` 这类函数，
 * 它在渲染期读 `colorScheme()`，切主题时跟着变。
 * ⚠️ 只有「浮起来的东西」有投影（弹层、抽屉、toast、tooltip）；
 * **消息 / 气泡 / 工具卡 / 卡片绝对不要** —— 那会让消息流变成一叠浮着的盒子。
 */
const SHADOW_MD_LIGHT = '0 8px 24px rgba(0, 0, 0, 0.12)'
const SHADOW_MD_DARK = '0 12px 32px rgba(0, 0, 0, 0.5)'
const SHADOW_DRAWER_LIGHT = '-4px 0 20px rgba(0, 0, 0, 0.08)'
const SHADOW_DRAWER_DARK = '-4px 0 24px rgba(0, 0, 0, 0.45)'

/** 弹层的统一投影（右键菜单、对话框、下拉面板、检索面板）。 */
export function shadowMd(): string {
  return colorScheme() === 'dark' ? SHADOW_MD_DARK : SHADOW_MD_LIGHT
}

/** 右侧抽屉的投影：**带方向**（向左侧投），暗示「从右边推进来」。 */
export function shadowDrawer(): string {
  return colorScheme() === 'dark' ? SHADOW_DRAWER_DARK : SHADOW_DRAWER_LIGHT
}

/** toast 的小阴影（桌面端 `0 2px 5px rgba(0,0,0,.119)`，不分亮暗）。 */
export const SHADOW_SM = '0 2px 5px rgba(0, 0, 0, 0.119)'

/** tooltip 的阴影（桌面端 `0 4px 12px rgba(0,0,0,.15)`，不分亮暗）。 */
export const SHADOW_TOOLTIP = '0 4px 12px rgba(0, 0, 0, 0.15)'

/** 分段控件选中块的浅阴影（桌面端 `0 1px 3px rgba(0,0,0,.08)`）。 */
export const SHADOW_SEGMENT = '0 1px 3px rgba(0, 0, 0, 0.08)'
