// 图标（M7 §5；B1 地基按 docs/nsh-client/ui-parity/06-icons.md 补齐）。
//
// 走 SVG 资源而不是字符（`←` / `✓` / `⌄`）：Windows 的 CJK 字体对 `⌄`(U+2304)、
// `✕`(U+2715) 这类符号的覆盖并不齐，缺字形会画成豆腐块 —— 而 SVG 在 nsh 的桌面后端
// 是当**模板**画的（只取 alpha），换成 `tintColor` 就能跟着深浅色走。
//
// 来源分两类：
// - `think` 与下面 36 个是**从桌面端 `src/ui/components/icons/` 原样抽出的 `d`**
//   （抽取口径见 06 篇 §2：填充 / 描边一律写 black，颜色靠 `tintColor` 遮罩来上色，
//   所以多色图标也会被压成单色 —— 这是框架行为，不是本端的选择）；
// - `back` / `check` / `close` / `expand` / `panel` / `send` / `stop` 是同族 24 画布描边图标（早期手写）。
//
// 加一个图标 = 在 `icons/` 加一个 svg + 在 `GLYPHS` 加一行（`IconName` 会自动多一个字面量）。
// **不要把 `IconName` 放宽成 `string`**：那样 `name="serach"` 拼错也不报错，表现成「一个看不见的空图标」。

import { Image } from 'nsh'
import type { ImageAsset } from 'nsh'
import { color } from './tokens'
import add from './icons/add.svg'
import agent from './icons/agent.svg'
import alert from './icons/alert.svg'
import arrowRight from './icons/arrow-right.svg'
import back from './icons/back.svg'
import chat from './icons/chat.svg'
import check from './icons/check.svg'
import chevronDown from './icons/chevron-down.svg'
import chevronRight from './icons/chevron-right.svg'
import close from './icons/close.svg'
import code from './icons/code.svg'
import compass from './icons/compass.svg'
import copy from './icons/copy.svg'
import deleteIcon from './icons/delete.svg'
import drag from './icons/drag.svg'
import edit from './icons/edit.svg'
import expand from './icons/expand.svg'
import file from './icons/file.svg'
import folder from './icons/folder.svg'
import globe from './icons/globe.svg'
import history from './icons/history.svg'
import image from './icons/image.svg'
import info from './icons/info.svg'
import lock from './icons/lock.svg'
import mcp from './icons/mcp.svg'
import message from './icons/message.svg'
import more from './icons/more.svg'
import panel from './icons/panel.svg'
import panelLeft from './icons/panel-left.svg'
import phone from './icons/phone.svg'
import pin from './icons/pin.svg'
import quickInput from './icons/quick-input.svg'
import quote from './icons/quote.svg'
import refresh from './icons/refresh.svg'
import reload from './icons/reload.svg'
import search from './icons/search.svg'
import send from './icons/send.svg'
import settings from './icons/settings.svg'
import skill from './icons/skill.svg'
import stats from './icons/stats.svg'
import stop from './icons/stop.svg'
import storage from './icons/storage.svg'
import system from './icons/system.svg'
import think from './icons/think.svg'
import tool from './icons/tool.svg'
import user from './icons/user.svg'

/**
 * 图标表。键是**语义名**（kebab-case），不是桌面端的组件名（`XxxSvg`）——
 * 页面写 `<Icon name="search" />`，实现细节留在这一层。
 */
const GLYPHS = {
  add,
  agent,
  alert,
  'arrow-right': arrowRight,
  back,
  chat,
  check,
  'chevron-down': chevronDown,
  'chevron-right': chevronRight,
  close,
  code,
  compass,
  copy,
  delete: deleteIcon,
  drag,
  edit,
  expand,
  file,
  folder,
  globe,
  history,
  image,
  info,
  lock,
  mcp,
  message,
  more,
  panel,
  'panel-left': panelLeft,
  phone,
  pin,
  'quick-input': quickInput,
  quote,
  refresh,
  reload,
  search,
  send,
  settings,
  skill,
  stats,
  stop,
  storage,
  system,
  think,
  tool,
  user,
} as const

export type IconName = keyof typeof GLYPHS

export interface IconProps {
  name: IconName
  /** 边长（点）；默认 16，与正文同高。档位见 06 篇 §4.1（12 / 14 / 16 / 18 / 20 / 24）。 */
  size?: number
  /** 已解析的颜色（`color('foreground')`）；默认跟随正文。 */
  color?: string
  testID?: string
}

export function Icon(props: IconProps) {
  return (
    <Image
      src={GLYPHS[props.name]}
      testID={props.testID}
      style={{
        width: props.size ?? 16,
        height: props.size ?? 16,
        tintColor: props.color ?? color('foreground'),
      }}
    />
  )
}
