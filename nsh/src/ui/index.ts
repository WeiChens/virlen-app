// 控件层的唯一入口（M7 §5）：页面只 import `ui/`，不直接用 `nsh/base`。
//
// 缺一个外观 → 先在对应控件里加变体，不要在页面里重设样式。

export { AppBar } from './app-bar'
export { Badge, type BadgeVariant } from './badge'
export { Banner } from './banner'
export { Button, type ButtonSize, type ButtonVariant } from './button'
export { Card, type CardVariant } from './card'
export { Drawer, type DrawerProps } from './drawer'
export { EmptyState } from './empty-state'
export { Icon, type IconName } from './icon'
export { IconButton } from './icon-button'
export { Logo } from './logo'
export { ContextMenu, type ContextMenuProps, type MenuAction } from './menu'
export { NavTabs, type NavTabItem, type NavTabsProps } from './nav-tabs'
export { Screen } from './screen'
export { TextField } from './text-field'
export { TitleBar, TITLE_BAR_HEIGHT } from './title-bar'
export { CONTENT_MAX_WIDTH, RADIUS, RADIUS_INNER } from './tokens'
