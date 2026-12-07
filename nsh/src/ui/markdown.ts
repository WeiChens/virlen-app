// Markdown 的**读数排版**：把桌面端 `markdown-renderer.scss` + `code-block.scss` 的那套数字
// 落成 `TextView` 的 `styles.*`（13 篇 §4 路径 A）。
//
// 为什么集中在这里：本端有三处渲染 Markdown（消息正文、思考正文、摘要/工具输出），
// 三处各写一份 `styles` 就会出现「代码块底色改了一处、另一处还是旧的」——
// 而这类差异在无头用例里看不出来（`TextView` 的部件不是可查询视图），只能靠人眼。
//
// ⚠️ 三条硬约束：
// 1. **颜色只能用 `color()`**（已解析值）——`styles` 是对象不是 class，`bg-*` 写进去会被静默丢弃；
// 2. `lineHeight` 只有**点**这一支（没有 em，见 03 篇 §1.2），所以相对行高自己乘；
// 3. 只覆盖**看得见的差**：桌面端标题的 `1.35/1.2/1.1/1.05em` 用 `em` 就能表达，
//    但标题的 `line-height: 1.35` 表达不了（会继承 root 的点数），这一条记在 13 篇小差异里。

import type { TextStyle, ViewStyle } from 'nsh'
import type { TextViewStyles } from 'nsh/base'
import { MONO_FONT, LINE, RADIUS_MD, RADIUS_SM, RADIUS_XS, color, font, lineHeightOf } from './tokens'

/** 代码块的三个数（桌面端 `--code-font-size: 13px` / `--code-line-height: 1.5` / 内距 `14 16`）。 */
const CODE_SIZE = font('md')
const CODE_PADDING_V = 14
const CODE_PADDING_H = 16

/** 表格单元格内距（桌面端 `th, td { padding: 8px 12px }`）。 */
const CELL_PADDING_V = 8
const CELL_PADDING_H = 12

/**
 * 代码块的**外壳**：底 / 圆角 / 描边 / 内距 / 外距。
 *
 * ⚠️ 唯一源：Markdown 代码块（下面的 `codeBlock`）与 ANSI 输出（`ui/ansi-text.tsx`）共用它 ——
 * 两边各写一份就会出现「底色改了一处、另一处还是旧的」，而这类差在无头用例里看不出来。
 */
export function codeBlockSurface(): ViewStyle {
  return {
    backgroundColor: color('code-body-bg'),
    borderRadius: RADIUS_MD,
    borderWidth: 1,
    borderColor: color('border'),
    marginVertical: 10,
    paddingVertical: CODE_PADDING_V,
    paddingHorizontal: CODE_PADDING_H,
  }
}

/** 代码块正文的字体三件套（等宽 / 13 / 行高 1.5 / 字色 `code-body-color`）。 */
export function codeBlockTextStyle(): TextStyle {
  return {
    fontFamily: MONO_FONT,
    fontSize: CODE_SIZE,
    lineHeight: lineHeightOf(CODE_SIZE, LINE.reasoning),
    color: color('code-body-color'),
  }
}

export interface MarkdownStyleOptions {
  /** 正文字号（消息 14 / 思考 12 / 摘要 13）。 */
  size: number
  /** 相对行高（消息 `LINE.body` 1.6 / 思考 `LINE.reasoning` 1.5 / 独立 Markdown `LINE.markdown` 1.7）。 */
  lineRatio: number
  /** 正文色（用户气泡要用前景色，其余用 `foreground` / `muted-foreground`）。 */
  foreground: string
  /** 整体透明度（思考正文 0.4：它是旁注，不与答案同权重）。 */
  opacity?: number
  /** 表格与引用块要不要底色（思考块里不铺底色，否则一长段旁注里会出现两块色斑）。 */
  surfaces?: boolean
}

/**
 * 一套 `styles`（键名与 `nsh/base` 的 `TextViewStyles` 逐项对应）。
 *
 * ⚠️ 调用点必须在**渲染期**调用（不是模块顶层算一次）：它读 `color()`，
 * 切深浅色时要跟着重算（与 `tokens.ts` 里 `shadowMd()` 的理由相同）。
 */
export function markdownStyles(options: MarkdownStyleOptions): TextViewStyles {
  const base: TextStyle = {
    fontSize: options.size,
    lineHeight: lineHeightOf(options.size, options.lineRatio),
    color: options.foreground,
  }
  if (options.opacity !== undefined) base.opacity = options.opacity
  const surfaces = options.surfaces !== false

  return {
    root: base,
    // 段落下距 2（桌面端 `p { margin: 0 0 2px }`）
    paragraph: { marginBottom: 2 },
    // 标题：`16 0 8` + 600；字号用 em 跟着正文档位等比缩（与桌面端 `1.35/1.2/1.1/1.05em` 同值）
    heading: { marginTop: 16, marginBottom: 8, fontWeight: 600 },
    heading1: { fontSize: '1.35em' },
    heading2: { fontSize: '1.2em' },
    heading3: { fontSize: '1.1em' },
    heading4: { fontSize: '1.05em' },
    // 行内代码：底 `code` / 字 `code-foreground` / 圆角 4 / 内距 `1 6` / 0.9em 等宽
    code: {
      backgroundColor: color('code'),
      color: color('code-foreground'),
      fontFamily: MONO_FONT,
      fontSize: '0.9em',
      borderRadius: RADIUS_XS,
      paddingHorizontal: 6,
      paddingVertical: 1,
    },
    // 代码块：桌面端**不分明暗**的深色底（`#282c34`），圆角 8、1px 描边、外距 10
    codeBlock: codeBlockSurface(),
    codeBlockCode: codeBlockTextStyle(),
    // 链接：主色、无下划线（桌面端悬停才加下划线 —— `styles` 表达不了悬停，见小差异）
    link: { color: color('primary'), textDecorationLine: 'none' },
    strong: { fontWeight: 600 },
    // 引用块：左边 3px 主色 + 右侧两角 6 + `8 14` 内距 + 斜体（桌面端同一组数）
    blockquote: surfaces
      ? {
          backgroundColor: color('blockquote-bg'),
          borderLeftWidth: 3,
          borderLeftColor: color('primary'),
          borderTopRightRadius: RADIUS_SM,
          borderBottomRightRadius: RADIUS_SM,
          paddingVertical: 8,
          paddingHorizontal: 14,
          marginVertical: 10,
          fontStyle: 'italic',
        }
      : { borderLeftWidth: 3, borderLeftColor: color('primary'), fontStyle: 'italic' },
    // 列表：缩进 20 + `3 0`
    list: { paddingLeft: 20, marginVertical: 3 },
    listItem: { marginVertical: 3 },
    // 分隔线：16 上下 + 1px（桌面端 `border-top`）
    rule: { marginVertical: 16, borderTopWidth: 1, borderTopColor: color('border') },
    // 表格：外框 1px + 圆角 6；表头 `table-header-bg`、正文 `table-item-bg`
    table: surfaces
      ? {
          marginVertical: 10,
          borderWidth: 1,
          borderColor: color('border'),
          borderRadius: RADIUS_SM,
        }
      : { marginVertical: 10 },
    tableHead: surfaces ? { backgroundColor: color('table-header-bg') } : {},
    tableHeaderCell: surfaces
      ? {
          backgroundColor: color('table-header-bg'),
          fontWeight: 600,
          paddingVertical: CELL_PADDING_V,
          paddingHorizontal: CELL_PADDING_H,
        }
      : { fontWeight: 600, paddingVertical: CELL_PADDING_V, paddingHorizontal: CELL_PADDING_H },
    tableCell: surfaces
      ? {
          backgroundColor: color('table-item-bg'),
          paddingVertical: CELL_PADDING_V,
          paddingHorizontal: CELL_PADDING_H,
        }
      : { paddingVertical: CELL_PADDING_V, paddingHorizontal: CELL_PADDING_H },
    // 图片：圆角 8、上下 8（桌面端 `max-width: 100%`，本端由框架按自然尺寸排）
    image: { borderRadius: RADIUS_MD, marginVertical: 8 },
    strikethrough: { color: color('muted-foreground') },
  }
}
