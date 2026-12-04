//! Hook 插件 —— 用户可写的「请求发送前」扩展点，脚本用进程内 QuickJS（rquickjs）执行。
//!
//! ```text
//! hooks/
//! ├── mod.rs      对外出口（本文件）
//! ├── config.rs   清单（manifest）：挂载点数组 / 超时 / 出错策略 + 校验（id 即文件名，挡路径穿越）
//! ├── runtime.rs  受限求值核心：每次新建 runtime / 内存 32MB / 栈 512KB / 中断超时 / 零 host
//! ├── input.rs    请求快照：ChatRequest → JSON（不含 messages，只给条数与 kind）
//! ├── outcome.rs  返回值 → RequestPatch（block / headers / systemPrompt）
//! ├── registry.rs 加载链：配置 → 校验 → 读脚本(mtime 缓存) → spawn_blocking 逐个求值 → 合并 → apply
//! └── host.rs     引擎出口：`HookHost` trait + 全局 attach（未 attach 时 Noop）
//! ```
//!
//! ## 三条不变量
//! 1. **只改请求副本，绝不回写库**：插件改过的 systemPrompt 不能变成会话的持久设定
//!    （与 `llm_round` 里 `repair_tool_protocol` 只修副本同一纪律）。
//! 2. **插件不是新的能力来源**：不能注册工具定义（铁律 5：`definitions.json` / MCP 才是权威源），
//!    也不构成安全绕过（工具参数仍过 `native_tools::resolve_safe_path`，请求头仍过保留头拦截）。
//! 3. **失败语义由清单声明**：`onError: continue | block`。安全型插件（关键字屏蔽）必须用 `block`，
//!    否则脚本写坏 = 静默失效。
//!
//! ## 接入点
//!
//! 三条发请求的路径全都过 `request.before`（都用同一个入口函数 `onRequest`）：
//! 正常对话（`agent::llm_round`）、上下文压缩（`agent::compress::ai`）、生成标题（`agent::title`）。
//! 它们靠快照里的 `kind`（`chat` / `compress` / `title`）区分，见 [`HookKind`]。

pub mod config;
pub mod host;
pub mod input;
pub mod outcome;
pub mod registry;
pub mod runtime;

pub use config::{
    entry_function, known_hooks, HookErrorPolicy, HookManifest, HookPointInfo, DEFAULT_TIMEOUT_MS,
    ENTRY_ON_REQUEST, HOOK_REQUEST_BEFORE, KNOWN_HOOKS, MAX_TIMEOUT_MS, MIN_TIMEOUT_MS, SETTINGS_KEY,
};
pub use host::{
    attach, detach, host, is_attached, HookHost, HookKind, HookMeta, NoopHookHost, ProviderFacts,
    RequestHookOutcome,
};
pub use outcome::RequestPatch;
pub use registry::{
    hooks_dir, load_manifests, read_script_file, remove_script_file, save_manifests, script_path,
    write_script_file, LocalHookHost, HOOKS_DIR, MAX_SCRIPT_BYTES,
};
