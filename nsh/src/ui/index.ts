// 控件层的唯一入口（M7 §5）：页面只 import `ui/`，不直接用 `nsh/base`。
//
// 缺一个外观 → 先在对应控件里加变体，不要在页面里重设样式。

export { Badge, type BadgeShape, type BadgeVariant } from './badge'
export { Banner } from './banner'
export { Button, type ButtonSize, type ButtonVariant } from './button'
export { Card, type CardVariant } from './card'
export { Drawer, type DrawerProps } from './drawer'
export { EmptyState } from './empty-state'
export { Icon, type IconName } from './icon'
export { IconButton, tooltipBubble } from './icon-button'
export { markdownStyles, type MarkdownStyleOptions } from './markdown'
export { Logo } from './logo'
export { ContextMenu, type ContextMenuProps, type MenuAction } from './menu'
export { NavTabs, type NavTabItem, type NavTabsProps } from './nav-tabs'
export { Popover, type PopoverProps } from './popover'
export { Segmented, type SegmentedItem, type SegmentedProps } from './segmented'
export { SETTINGS_PADDING, SettingRow, SettingSection } from './settings-form'
export { TextField } from './text-field'
export { TokenRing, type TokenRingProps } from './token-ring'
export { Toggle } from './toggle'
export { TitleBar, TITLE_BAR_HEIGHT } from './title-bar'
export { LAYER } from './layers'
export { ToastHost, showToast } from './toast'
export {
  FONT,
  FONT_LEVELS,
  LINE,
  MONO_FONT,
  RADIUS,
  RADIUS_BUBBLE,
  RADIUS_BUBBLE_CORNER,
  RADIUS_INNER,
  RADIUS_MD,
  RADIUS_SM,
  RADIUS_XS,
  UI_FONT,
  color,
  font,
  fontLevel,
  lineHeightOf,
  rgbaOf,
  setFontLevel,
  shadowDrawer,
  shadowMd,
  type FontLevel,
  type FontTier,
} from './tokens'
