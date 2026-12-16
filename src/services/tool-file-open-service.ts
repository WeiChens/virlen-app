/**
 * 工具结果里的「打开文件」请求 → 右侧面板文件标签的**唯一出口**。
 *
 * 为什么转一手：标签状态在 `chat-view` 的 state + ref 里（`handleOpenFiles`），工具卡片
 * 离得很远，往下传 props 一路击穿 memo；与 `present-service` / `browser-open-service` 同款，
 * 宿主挂载时把入口登记进来，渲染层只管调。
 *
 * ⚠️ 没有宿主（不在聊天页 / 用例里没注入）返回 false —— 调用方自己决定兜底（退回编辑器），
 * 而不是静默空点。
 */
export type ToolFileOpenHandler = (path: string) => void

let handler: ToolFileOpenHandler | null = null

/** 登记入口；返回注销函数（聊天页卸载时调，别把上一个实例的 handler 留着） */
export function setToolFileOpenHandler(next: ToolFileOpenHandler | null): () => void {
  handler = next
  return () => {
    if (handler === next) handler = null
  }
}

/** 在右侧面板打开文件（已有标签就切过去）。没有宿主 / 空路径返回 false。 */
export function openFileInPanel(path: string): boolean {
  if (!handler || !path) return false
  handler(path)
  return true
}
