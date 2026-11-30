/**
 * 工具初始化 —— 前端只剩「注册 UI 文案」这一件事。
 *
 * 39 个工具**全部**是 Rust 原生实现（`src-tauri/virlen-core/src/agent/native_tools/*`），
 * 定义来自同一份权威契约（`agent/tool_defs/definitions.json`）。前端既不再有执行器，
 * 也不再需要按分类 `import` 一遍去触发注册副作用 —— 那份镜像（每个工具一份「英文正文 + uiData」
 * 的手写投影，与 Rust 逐字对齐）已于 2026-10 删除，见 docs/AGENTS.md §6 铁律 5。
 *
 * 保留这个入口而不是让 `main.ts` 直接调 `registerToolLabels()`：启动序列里它仍然是一个
 * 独立的 step（失败可见、顺序可控），换成 label 之后调用点无需再改。
 */
import { registerToolLabels } from './labels'

export const toolsInit = async () => {
  registerToolLabels()
}
