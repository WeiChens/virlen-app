//! `virlen-core` —— Virlen 的核心库（**零 `tauri::` 依赖**），与 GUI（`virlen-app`）和 headless CLI
//! （`virlen-cli`）共用同一份实现：引擎、会话与配置持久化、沙盒、安全判定、RAG、视觉、宿主抽象。
//!
//! ⚠️ 唯一硬约束：不得出现 `tauri::`，一切宿主差异走 [`host::HostEnv`] 注入：
//!
//! | 能力 | 本 crate | `virlen-app`（GUI 壳） |
//! |---|---|---|
//! | 资源 / 数据目录 | [`host::HostEnv`] + [`host::CliHost`] | `TauriHost` |
//! | 事件出口 | [`agent::event_sink::EventSink`] | `TauriEventSink` |
//! | 埋点出口 | [`telemetry`] 的 `TelemetrySink` | `TauriTelemetrySink` |
//! | `#[tauri::command]` | —— | `src/commands/` |
//!
//! 即 GUI 与 CLI 的差异只允许来自宿主注入，不允许来自两份实现。headless CLI 入口在 `virlen-cli`。

pub mod agent;
/// 图片附件外置存放（内容寻址 + 落盘）：让 `messages.content` 里不再堆 base64
pub mod attachment;
pub mod doc_parse;
pub mod file_ops;
/// 源代码管理（图形化 Git）：`git` 子进程驱动 + porcelain 解析 —— 零新增依赖，GUI / CLI 共用
pub mod git;
pub mod host;
/// Hook 插件（进程内 JS）：用户可写的「请求发送前」扩展点 —— GUI / CLI 共用同一份实现
pub mod hooks;
/// 出网 URL 的小工具：本机地址判定（系统代理会劫持 `127.0.0.1`，且必须只有一份实现）
pub mod http_url;
/// MCP（Model Context Protocol）客户端：协议层（命名 / 配置 / schema / JSON-RPC / 传输 / 单连接）
pub mod mcp;
pub mod rag;
pub mod sandbox;
pub mod search;
pub mod security;
pub mod session_db;
pub mod telemetry;
pub mod vision;
