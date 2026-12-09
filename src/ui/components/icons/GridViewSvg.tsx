/**
 * 网格视图图标（2×2 方块）：模型下拉里「切成标签视图」的按钮用。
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
      <rect x="3" y="3" width="8" height="8" rx="2" fill={fill} />
      <rect x="13" y="3" width="8" height="8" rx="2" fill={fill} />
      <rect x="3" y="13" width="8" height="8" rx="2" fill={fill} />
      <rect x="13" y="13" width="8" height="8" rx="2" fill={fill} />
    </svg>
  )
}
