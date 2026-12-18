//! execute — 代码执行分类（分类 id: execute）：`execute_command`（风险分类 → 审批 → 原生
//! spawn + 超时/取消）、`execute_script`（写脚本并执行，可选执行后删除）。
//!
//! `common/` 按职责拆子模块：终端输出解码 / 命令解析与风险分类 / 运行中命令注册表 / 终端输出处理 /
//! 统一运行器 `run_command_native`（沙盒 + 裸跑两条路径）。`pty_session.rs` 为 PTY 会话注册表
//! （`tool_call_id` → 伪控制台输入通道），支撑前端 `pty_write` / `pty_resize`。

// `common`：命令执行的公共设施（沙盒会话准备 / 风险分类 / 输出解码 / 运行中命令注册表）。
// `pub(crate)` 是因为**后台服务分类**（`native_tools/service`）要复用同一份实现。
pub(crate) mod common;
mod execute_command;
mod execute_script;
// `pub(crate)`：service（后台服务）的交互控制台要复用这里的 `SizeTracker`（尺寸去重）。
pub(crate) mod pty_session;

pub use common::kill_running_command;
// `run_command_native`：供前端经 `pty_run_command` Tauri 命令复用「沙盒 + ConPTY」运行器
// （docs/pty-research.md §7 #14）
pub(crate) use common::run_command_native;
// `SandboxBypass`：GUI 命令入口 `run_command_for_ts_engine` 的入参，需跨 crate 可见。
pub use common::SandboxBypass;
pub(crate) use execute_command::execute_command_tool;
pub(crate) use execute_command::ExecuteCommand;
pub(crate) use execute_script::execute_script_tool;
pub(crate) use execute_script::ExecuteScript;
// PTY 会话交互入口（供 `agent/mod.rs` 的 `pty_write` / `pty_resize` / `pty_key` / `pty_set_held` Tauri 命令转调）
pub use pty_session::{pty_key, pty_resize, pty_set_held, pty_write};
