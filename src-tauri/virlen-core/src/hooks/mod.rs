//! Hook 插件 —— 用户可写的扩展点（请求 / 消息 / 工具 / 回复 / 会话）。
//! 脚本是 **TypeScript**（`hooks/<id>.ts`）：由 oxc 剥掉类型后交给进程内 QuickJS（rquickjs）执行，
//! 并可以直接调一组 Rust 实现的原生接口（`console` / `virlen.*` / `fetch`）。
//!
//! ```text
//! hooks/
//! ├── mod.rs      对外出口（本文件）
//! ├── config.rs   清单（manifest）：挂载点数组 / 超时 / 出错策略 + 校验（id 即文件名，挡路径穿越）
//! ├── ts.rs       TS → JS 编译（oxc）：parse / 剥类型 / codegen + 行列诊断（不做类型检查）
//! ├── native.rs   原生接口：console / hash / base64 / uuid / 时间 / 阻塞 fetch / 只读插件目录的 readText
//! ├── runtime.rs  受限求值核心：每次新建 runtime / 内存 48MB / 栈 1MB / 中断超时 / 白名单 host / 支持 async 入口
//! ├── input.rs    六个挂载点的快照构造（各自只给必要字段，体积有界）
//! ├── outcome.rs  返回值 → 各挂载点的补丁（`HookPatch` 一族）
//! ├── registry.rs 加载链：配置 → 校验 → 读脚本(mtime 缓存 + 编译结果缓存) → spawn_blocking 逐个求值 → 合并 → apply
//! └── host.rs     引擎出口：`HookHost` trait + 全局 attach（未 attach 时 Noop）
//! ```
//!
//! ## 脚本语言
//! * **写 TS，跑 JS**：类型标注、`interface`、`type`、枚举都在 [`ts::compile_script`] 里处理完，
//!   QuickJS 永远不会看到它们。编译结果按文件 mtime 缓存，一次请求里跑 16 个插件也不会重复 parse。
//! * **类型错误由编辑器负责**（Monaco 的 TS 语言服务 + 注入的 `.d.ts`，见 `src/monaco/tsService.ts`）：
//!   oxc 没有类型检查器，后端不假装自己有。
//! * **原生接口是白名单**（[`native`]）：空手摸不到 fs / 进程 / 模块加载器 / 定时器。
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
//! 六个挂载点，收口位置与语义各不相同（清单见 [`config::KNOWN_HOOKS`]）：
//!
//! | 挂载点 | 入口函数 | 收口位置 | 能改什么 |
//! |---|---|---|---|
//! | `request.before` | `onRequest` | 每次模型请求前（对话 / 压缩 / 标题 / 裁决） | 额外头 / 系统提示词 / 拦截 |
//! | `message.before` | `onMessage` | 发请求前，**只给最新一条**消息 | 该条文本 / 拦截 |
//! | `tool.before` | `onToolBefore` | 工具执行前 | 工具参数 / 拦截这次调用 |
//! | `tool.after` | `onToolAfter` | 工具执行后 | 工具结果文本 |
//! | `response.after` | `onResponse` | 本轮模型回复完成 | 最终回复文本 |
//! | `session.before` | `onSession` | 一轮对话开始前 | 拦截 / 追加本轮系统提示词 |
//!
//! `request.before` 靠快照里的 `kind`（`chat` / `compress` / `title` / `adjudicate`）区分四种调用场景，见 [`HookKind`]。
//! 其余挂载点各只有一种语义（`tool` / `session`）。

pub mod config;
pub mod host;
pub mod input;
pub mod native;
pub mod outcome;
pub mod registry;
pub mod runtime;
pub mod ts;

pub use config::{
    entry_function, known_hooks, HookErrorPolicy, HookManifest, HookPointInfo, DEFAULT_TIMEOUT_MS,
    ENTRY_ON_MESSAGE, ENTRY_ON_REQUEST, ENTRY_ON_RESPONSE, ENTRY_ON_SESSION, ENTRY_ON_TOOL_AFTER,
    ENTRY_ON_TOOL_BEFORE, HOOK_MESSAGE_BEFORE, HOOK_REQUEST_BEFORE, HOOK_RESPONSE_AFTER,
    HOOK_SESSION_BEFORE, HOOK_TOOL_AFTER, HOOK_TOOL_BEFORE, KNOWN_HOOKS, MAX_TIMEOUT_MS,
    MIN_TIMEOUT_MS, SETTINGS_KEY,
};
pub use host::{
    attach, detach, host, is_attached, HookHost, HookKind, HookMeta, NoopHookHost, ProviderFacts,
    RequestHookOutcome, SessionFacts,
};
pub use outcome::{
    HookPatch, MessagePatch, RequestPatch, ResponsePatch, SessionPatch, ToolPatch,
};
pub use registry::{
    hooks_dir, invalidate_manifests, load_manifests, read_script_file, remove_script_file,
    save_manifests, script_path, write_script_file, LocalHookHost, HOOKS_DIR, MAX_SCRIPT_BYTES,
};
pub use ts::{compile_error_text, compile_script, ScriptDiagnostic, MAX_DIAGNOSTICS};
pub use native::{HookLog, HookNativeEnv, LogSink, MAX_FETCH_BYTES, MAX_READ_BYTES};