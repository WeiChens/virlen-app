/**
 * 列表视图图标（三行「点 + 横线」）：模型下拉里「切回列表视图」的按钮用。
 * fill 缺省 currentColor —— 图标颜色一律由 CSS 的 color 决定（{fill} 传值仍可覆盖）。
 */
export default ({
  fill = 'currentColor',
  className,
}: {
  fill?: string
  className?: string
}) => {
  return (
    <svg
      className={className}
      viewBox="0 0 24 24"
      width="24"
      height="24"
      xmlns="http://www.w3.org/2000/svg">
      <circle cx="4.5" cy="6" r="1.7" fill={fill} />
      <rect x="9" y="4.8" width="12" height="2.4" rx="1.2" fill={fill} />
      <circle cx="4.5" cy="12" r="1.7" fill={fill} />
      <rect x="9" y="10.8" width="12" height="2.4" rx="1.2" fill={fill} />
      <circle cx="4.5" cy="18" r="1.7" fill={fill} />
      <rect x="9" y="16.8" width="12" height="2.4" rx="1.2" fill={fill} />
    </svg>
  )
}
