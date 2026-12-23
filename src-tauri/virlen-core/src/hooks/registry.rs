//! 插件加载与执行链 —— `HookHost` 的生产实现（GUI / CLI 共用）。
//!
//! ```text
//! 配置（app_settings.hooks）──► 清单校验 ──► 脚本（<data_dir>/hooks/<id>.ts，编译后按 mtime 缓存）
//!                                                   │
//! ChatRequest ──► 快照(瘦身) ──► spawn_blocking(逐插件求值 + 合并补丁) ──► 一次性 apply
//! ```
//!
//! 三条纪律：
//! 1. **顺序确定**：按 `id` 字典序串联（不按配置数组顺序）—— 同一份配置在任何机器上跑出同一结果；
//! 2. **拦截即停**：任一插件返回 `block` 就中断后续插件（安全类插件不该被后面的插件覆盖）；
//! 3. **出错看清单**：`onError: continue` 跳过该插件，`onError: block` 阻断整次请求。
//!
//! ⚠️ 求值整条链放在 `spawn_blocking`：QuickJS runtime 不是 `Send`，而且单个插件最多阻塞到
//! 它的 `timeoutMs`（默认 200ms）—— 直接在 reactor 线程上跑会卡住同进程的其它会话。

use super::config::{self, HookErrorPolicy, HookManifest};
use super::host::{HookHost, HookMeta, RequestHookOutcome, SessionFacts};
use super::input::{
    message_snapshot, request_snapshot, response_snapshot, session_snapshot, tool_after_snapshot,
    tool_before_snapshot,
};
use super::outcome::{
    HookPatch, MessagePatch, RequestPatch, ResponsePatch, SessionPatch, ToolPatch,
};
use super::runtime;
use crate::agent::types::{ChatRequest, Message, Session, ToolStep};
use crate::host::HostEnv;
use crate::session_db::SettingsRepo;
use async_trait::async_trait;
use serde_json::json;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// 数据目录下的插件目录名（`<data_dir>/hooks/`）
pub const HOOKS_DIR: &str = "hooks";
/// 单个脚本正文的大小上限。插件是「贴在每一次请求前面」的小变换，超过这个量级通常是把
/// 整段词典 / 数据表塞进了脚本（应改成按需生成，而不是每次求值都解析 256 KB 源码）。
pub const MAX_SCRIPT_BYTES: usize = 256 * 1024;
/// 同一挂载点最多串联多少个插件（装了一堆插件时，别把每次请求拖成秒级）
const MAX_HOOKS_PER_POINT: usize = 16;

/// 清单缓存的有效期。
///
/// 正常路径是 [`invalidate_manifests`]（保存后立即失效）；这个 TTL 只是兵卒：
/// CLI / 手改库 / 另一个进程写配置时不走 `save_manifests`，靠它自愈。
const MANIFEST_CACHE_TTL: Duration = Duration::from_millis(1000);

/// 清单版本号：`save_manifests` 成功后 +1，所有 host 实例的缓存立即作废
static MANIFEST_EPOCH: AtomicU64 = AtomicU64::new(1);

/// 清单变了（保存后调用）。不调也能靠 TTL 自愈，只是「改完下一次请求生效」会退成
/// 「最多晚 [`MANIFEST_CACHE_TTL`]」。
pub fn invalidate_manifests() {
    MANIFEST_EPOCH.fetch_add(1, Ordering::SeqCst);
}

/// 插件目录：`<data_dir>/hooks/`。命令层与引擎侧都从这里取名，不各写一份。
pub fn hooks_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(HOOKS_DIR)
}

/// 脚本绝对路径。
///
/// ⚠️ 先校验清单再拼路径：`id` / `entry` 可能是用户手改的配置，未校验就 join 等于把 `../`
/// 当合法文件名。校验逻辑只在 `HookManifest::validate` 一处，这里不另判一份。
pub fn script_path(data_dir: &Path, manifest: &HookManifest) -> Result<PathBuf, String> {
    manifest.validate()?;
    Ok(hooks_dir(data_dir).join(manifest.script_file()))
}

/// 读脚本正文（不存在 → `Ok(None)`，由调用方区分「没写」和「读失败」）
pub async fn read_script_file(
    data_dir: &Path,
    manifest: &HookManifest,
) -> Result<Option<String>, String> {
    let path = script_path(data_dir, manifest)?;
    match tokio::fs::read_to_string(&path).await {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("读取插件脚本 {} 失败: {}", path.display(), e)),
    }
}

/// 写脚本正文（目录不存在时自建），返回绝对路径
pub async fn write_script_file(
    data_dir: &Path,
    manifest: &HookManifest,
    content: &str,
) -> Result<PathBuf, String> {
    if content.len() > MAX_SCRIPT_BYTES {
        return Err(format!(
            "脚本 {} 字节，超过上限 {} 字节",
            content.len(),
            MAX_SCRIPT_BYTES
        ));
    }
    let path = script_path(data_dir, manifest)?;
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("创建插件目录 {} 失败: {}", parent.display(), e))?;
    }
    tokio::fs::write(&path, content.as_bytes())
        .await
        .map_err(|e| format!("写入插件脚本 {} 失败: {}", path.display(), e))?;
    Ok(path)
}

/// 删掉脚本正文（不存在视为成功）；调用方负责把文件送进回收站或直接删
pub async fn remove_script_file(data_dir: &Path, manifest: &HookManifest) -> Result<Option<PathBuf>, String> {
    let path = script_path(data_dir, manifest)?;
    match tokio::fs::remove_file(&path).await {
        Ok(()) => Ok(Some(path)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("删除插件脚本 {} 失败: {}", path.display(), e)),
    }
}

/// 把整份插件清单写回 `app_settings.hooks`（GUI 设置页与将来的 CLI 子命令共用）
pub async fn save_manifests(
    settings: &dyn SettingsRepo,
    manifests: &[HookManifest],
) -> Result<(), String> {
    let value = serde_json::to_value(manifests)
        .map_err(|e| format!("插件清单序列化失败: {}", e))?;
    let mut entries = serde_json::Map::new();
    entries.insert(config::SETTINGS_KEY.to_string(), value);
    settings.upsert(entries).await?;
    // 写成功才失效：写失败时缓存里的旧清单正是库里的真实状态
    invalidate_manifests();
    Ok(())
}

/// 从应用配置读出插件清单。解析失败 → 空表（**不**让一份坏配置打死所有插件调用）。
pub async fn load_manifests(settings: &dyn SettingsRepo) -> Vec<HookManifest> {
    let all = match settings.get_all().await {
        Ok(map) => map,
        Err(e) => {
            eprintln!("[hooks] 读取插件配置失败: {}", e);
            return Vec::new();
        }
    };
    let Some(raw) = all.get(config::SETTINGS_KEY) else {
        return Vec::new();
    };
    match serde_json::from_value::<Vec<HookManifest>>(raw.clone()) {
        Ok(list) => list,
        Err(e) => {
            eprintln!("[hooks] 插件清单解析失败（本次按无插件处理）: {}", e);
            Vec::new()
        }
    }
}

struct CachedScript {
    mtime_ms: u64,
    /// **编译后的 JS**（不是磁盘上的 TS 正文）。
    ///
    /// 插件在每次 LLM 请求前都要跑，而剥类型要 parse 整篇 AST —— 不能每次都做。
    /// 缓存以**文件 mtime** 为键：用户在编辑器里一保存，下次请求就重新编译。
    compiled: String,
}

/// 一份清单缓存（按 epoch + TTL 失效）
struct ManifestCache {
    /// 读到它的时刻（TTL 兜底）
    at: Instant,
    /// 读之前的 epoch（保存会 bump，这时缓存已经不可信）
    epoch: u64,
    list: Vec<HookManifest>,
}

/// 生产实现：配置来自 `app_settings`，脚本来自宿主数据目录
pub struct LocalHookHost {
    host: Arc<dyn HostEnv>,
    settings: Arc<dyn SettingsRepo>,
    /// 脚本正文缓存（按文件 mtime 失效）：插件在每次 LLM 请求前都要跑，不能每次都读盘
    cache: Mutex<HashMap<String, CachedScript>>,
    /// 清单缓存：`collect` 在**每个挂载点**都被调（一轮对话 20+ 次），
    /// 而 `get_all` 是一次 `SELECT * FROM app_settings` + 逐行 JSON 解析 —— 不能每次都做
    manifests: Mutex<Option<ManifestCache>>,
}

impl LocalHookHost {
    pub fn new(host: Arc<dyn HostEnv>, settings: Arc<dyn SettingsRepo>) -> Self {
        Self {
            host,
            settings,
            cache: Mutex::new(HashMap::new()),
            manifests: Mutex::new(None),
        }
    }

    /// 读清单（带缓存）。
    ///
    /// 失效条件两条：`save_manifests` bump 过 epoch（GUI 保存立即生效），或缓存超过 TTL。
    /// 读盘期间若有人保存：**不写回缓存** —— 否则刚存的新清单会被这次读到的旧快照顶掉。
    async fn manifests(&self) -> Vec<HookManifest> {
        let epoch = MANIFEST_EPOCH.load(Ordering::SeqCst);
        if let Ok(guard) = self.manifests.lock() {
            if let Some(cached) = guard.as_ref() {
                if cached.epoch == epoch && cached.at.elapsed() < MANIFEST_CACHE_TTL {
                    return cached.list.clone();
                }
            }
        }
        let list = load_manifests(self.settings.as_ref()).await;
        if MANIFEST_EPOCH.load(Ordering::SeqCst) == epoch {
            if let Ok(mut guard) = self.manifests.lock() {
                *guard = Some(ManifestCache {
                    at: Instant::now(),
                    epoch,
                    list: list.clone(),
                });
            }
        }
        list
    }

    /// 读出插件脚本的**可执行 JS**（TS → 剥类型后的 JS），按文件 mtime 缓存。
    ///
    /// 两种失败语义必须分开（调用方靠 `Result` 区分不了，所以都进同一张表）：
    /// * 文件不存在 → 插件还没写，按出错策略处理（`onError: block` 的插件不能静默失效）；
    /// * 编译失败 → 同上，且错误文案带上「第 N 行第 M 列」。
    ///
    /// ⚠️ 找不到 `<id>.ts` 时回退到旧版的 `<id>.js`：升级不能把已写好的插件变成失效。
    ///    两个都在时**永远以 `.ts` 为准**（保存只写 `.ts`，`.js` 从此是历史文件）。
    async fn read_script(&self, manifest: &HookManifest) -> Result<String, String> {
        let data_dir = self.host.data_dir();
        let path = script_path(data_dir.as_path(), manifest)?;
        let (path, meta) = match tokio::fs::metadata(&path).await {
            Ok(meta) => (path, meta),
            Err(_) => {
                let legacy = hooks_dir(data_dir.as_path()).join(manifest.legacy_script_file());
                match tokio::fs::metadata(&legacy).await {
                    Ok(meta) => (legacy, meta),
                    Err(_) => {
                        return Err(format!(
                            "插件「{}」还没有脚本文件（{}）",
                            manifest.display_name(),
                            path.display()
                        ))
                    }
                }
            }
        };
        let mtime_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let key = path.to_string_lossy().to_string();
        if let Ok(guard) = self.cache.lock() {
            if let Some(cached) = guard.get(&key) {
                if cached.mtime_ms == mtime_ms {
                    return Ok(cached.compiled.clone());
                }
            }
        }
        let source = tokio::fs::read_to_string(&path)
            .await
            .map_err(|e| format!("读取插件脚本 {} 失败: {}", path.display(), e))?;
        // 编译在 blocking 线程池里做：oxc 的 parse+codegen 是纯 CPU，别占 reactor
        let display_name = manifest.display_name().to_string();
        let compiled = tokio::task::spawn_blocking(move || {
            crate::hooks::ts::compile_script(&source).map_err(|diagnostics| {
                format!(
                    "插件「{}」{}",
                    display_name,
                    crate::hooks::ts::compile_error_text(&diagnostics)
                )
            })
        })
        .await
        .map_err(|e| format!("插件编译任务异常: {}", e))??;
        if let Ok(mut guard) = self.cache.lock() {
            guard.insert(
                key,
                CachedScript {
                    mtime_ms,
                    compiled: compiled.clone(),
                },
            );
        }
        Ok(compiled)
    }

    /// 取出本挂载点上**可用**的插件（已校验、脚本已编译），按 id 排序后截断。
    ///
    /// 第二个元素是 `Result`：编译失败 / 文件没写不能在这里就静默丢掉 —— 那会让
    /// `onError: block` 的安全插件在脚本写坏时**当成没装**，正好和它的意图相反。
    /// 出错语义统一由 [`LocalHookHost::run_point`] 按清单决定。
    async fn collect(&self, point: &str) -> Vec<(HookManifest, Result<String, String>)> {
        let mut out: Vec<(HookManifest, Result<String, String>)> = Vec::new();
        for manifest in self.manifests().await {
            // 一个插件可挂多个点：用 `any` 而不是嵌套循环 —— 数组里重复登记也只跑一次
            if !manifest.enabled || !manifest.hooks.iter().any(|hook| hook == point) {
                continue;
            }
            if let Err(e) = manifest.validate() {
                eprintln!("[hooks] 清单不合法，已跳过该插件: {}", e);
                continue;
            }
            let script = self.read_script(&manifest).await;
            if let Err(e) = &script {
                eprintln!("[hooks] {}", e);
                crate::telemetry::track(
                    "hook.load.fail",
                    json!({ "id": manifest.id, "hook": point }),
                );
            }
            out.push((manifest, script));
        }
        out.sort_by(|a, b| a.0.id.cmp(&b.0.id));
        // ⚠️ 截断必须留痕：被截掉的可能正是 `onError: block` 的安全插件，静默消失等于
        //    「配置好好的却一次不跑」—— 与本模块「出错看清单」的纪律直接矛盾。
        if out.len() > MAX_HOOKS_PER_POINT {
            let dropped: Vec<&str> = out
                .iter()
                .skip(MAX_HOOKS_PER_POINT)
                .map(|(manifest, _)| manifest.id.as_str())
                .collect();
            eprintln!(
                "[hooks] {point} 已启用 {} 个插件，超过上限 {MAX_HOOKS_PER_POINT}，按 id 序忽略: {}",
                out.len(),
                dropped.join(", ")
            );
            crate::telemetry::track(
                "hook.truncate",
                json!({
                    "hook": point,
                    "enabled": out.len(),
                    "dropped": dropped,
                }),
            );
            out.truncate(MAX_HOOKS_PER_POINT);
        }
        out
    }
}

/// 单个插件的执行统计（回到主线程后再埋点，避免在 blocking 线程里碰全局 sink）
struct HookStat {
    id: String,
    status: &'static str,
    duration_ms: i64,
}

impl LocalHookHost {
    /// 在某个挂载点上**串联**执行插件，返回合并后的补丁。
    ///
    /// 三条纪律全在这一处（所以新增挂载点不需要再写一遍循环）：
    /// 1. **顺序确定**：按 `id` 字典序串联（不按配置数组顺序）；
    /// 2. **拦截即停**：任一插件给出 `blocked` 就中断后续插件；
    /// 3. **出错看清单**：`continue` 跳过该插件，`block` 把「插件 X 执行失败：…」写进拦截位。
    ///
    /// ⚠️ 求值整条链放在 `spawn_blocking`：QuickJS runtime 不是 `Send`，而且单个插件最多阻塞到
    /// 它的 `timeoutMs`（默认 200ms）—— 直接在 reactor 线程上跑会卡住同进程的其它会话。
    async fn run_point<T: HookPatch>(
        &self,
        point: &'static str,
        input: serde_json::Value,
        meta: &HookMeta,
    ) -> T {
        let hooks = self.collect(point).await;
        if hooks.is_empty() {
            return T::default();
        }
        let input_json = match serde_json::to_string(&input) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("[hooks] {point} 快照序列化失败（本次跳过插件）: {e}");
                return T::default();
            }
        };
        // 只有 Send 的拷贝进 blocking 线程（`HookMeta` 本身不必跨线）
        let session_id = meta.session_id.clone();
        let round = meta.round;
        // `readText` 的根：插件目录。在这里算好再搬进 blocking 线程（那里只有纯 Rust）
        let native_env = crate::hooks::native::HookNativeEnv {
            hooks_dir: hooks_dir(self.host.data_dir().as_path()),
        };

        let joined = tokio::task::spawn_blocking(move || {
            let Some(entry) = config::entry_function(point) else {
                // 不可能发生：清单校验已要求每个挂载点都有入口函数
                eprintln!("[hooks] 挂载点 {point} 没有登记入口函数，跳过");
                return (T::default(), Vec::new());
            };
            let mut patch = T::default();
            let mut stats: Vec<HookStat> = Vec::new();
            for (manifest, script) in hooks {
                let began = Instant::now();
                let outcome = match script {
                    // `script` 已经是编译好的 JS（未编译 / 编译失败的错误在 `collect` 里定下）
                    Ok(script) => runtime::call_hook(
                        &script,
                        entry,
                        &input_json,
                        Duration::from_millis(manifest.timeout_ms),
                        &native_env,
                    )
                    .map(|run| {
                        // 成功时的日志只进 stderr（界面上没有呈现的位置）：用户主动写了日志，
                        // 就该能在日志文件里找到它，同时不扰民（空日志不输出）。
                        for log in &run.logs {
                            eprintln!("[hooks] {} {}", manifest.id, log.line());
                        }
                        run.value
                    })
                    .and_then(|value| T::parse(&value)),
                    Err(load_error) => Err(load_error),
                };
                let duration_ms = began.elapsed().as_millis() as i64;
                match outcome {
                    Ok(own) => {
                        stats.push(HookStat {
                            id: manifest.id.clone(),
                            status: "ok",
                            duration_ms,
                        });
                        let blocked = own.blocked().is_some();
                        patch.merge(own);
                        if blocked {
                            // 拦截即停：安全类插件命中后，后面的插件没有执行的意义
                            break;
                        }
                    }
                    Err(e) => {
                        stats.push(HookStat {
                            id: manifest.id.clone(),
                            status: "fail",
                            duration_ms,
                        });
                        match manifest.on_error {
                            HookErrorPolicy::Continue => {
                                eprintln!(
                                    "[hooks] 插件「{}」在 {point} 执行失败（onError=continue，已跳过）: {e}",
                                    manifest.display_name(),
                                );
                            }
                            HookErrorPolicy::Block => {
                                patch.set_blocked(format!(
                                    "插件「{}」执行失败：{e}",
                                    manifest.display_name(),
                                ));
                                break;
                            }
                        }
                    }
                }
            }
            (patch, stats)
        })
        .await;

        let (patch, stats) = match joined {
            Ok(v) => v,
            Err(e) => {
                // 只可能是 panic / 任务被取消：不猜插件干了什么，直接放行
                eprintln!("[hooks] {point} 插件链任务异常（本次跳过插件）: {e}");
                return T::default();
            }
        };

        for stat in &stats {
            crate::telemetry::track(
                "hook.run",
                json!({
                    "id": stat.id,
                    "hook": point,
                    "status": stat.status,
                    "duration_ms": stat.duration_ms,
                    "session_id": crate::telemetry::hash_id(&session_id),
                    "round": round,
                }),
            );
        }

        // 先取出字数：`patch` 要在后面被返回，不能带走引用
        if let Some(reason_chars) = patch.blocked().map(|r| r.chars().count()) {
            crate::telemetry::track(
                "hook.blocked",
                json!({
                    "hook": point,
                    "session_id": crate::telemetry::hash_id(&session_id),
                    "round": round,
                    "reason_chars": reason_chars,
                }),
            );
        }

        patch
    }
}

#[async_trait]
impl HookHost for LocalHookHost {
    async fn before_request(&self, req: &mut ChatRequest, meta: &HookMeta) -> RequestHookOutcome {
        let patch: RequestPatch = self
            .run_point(config::HOOK_REQUEST_BEFORE, request_snapshot(req, meta), meta)
            .await;

        if patch.blocked.is_none() {
            if let Some(system_prompt) = patch.system_prompt {
                req.system_prompt = Some(system_prompt);
            }
            if !patch.headers.is_empty() {
                req.extra_headers.extend(patch.headers);
            }
            // ⚠️ 这里**不再有 messages 分支**：契约里已经没有它（见 `outcome.rs`），
            //    即使插件返回了 messages 也已经在 `RequestPatch::from_value` 静默丢弃，
            //    所以请求的 `req.messages` 永远不可能被插件改到 —— 也就不需要重跑协议清洗。
        }

        RequestHookOutcome {
            blocked: patch.blocked,
        }
    }

    async fn before_message(
        &self,
        msg: &mut Message,
        index: usize,
        total: usize,
        meta: &HookMeta,
    ) -> Option<String> {
        // 快照是**一条**消息（体积有界），不是整份历史 —— 这是本挂载点的核心约束
        let input = message_snapshot(msg, index, total, meta);
        let patch: MessagePatch = self
            .run_point(config::HOOK_MESSAGE_BEFORE, input, meta)
            .await;
        if patch.blocked.is_some() {
            return patch.blocked;
        }
        if let Some(text) = patch.text {
            // 只改请求副本：界面与库里仍是原文（不变量 1）
            msg.content = serde_json::Value::String(text);
        }
        None
    }

    async fn before_tool(&self, step: &mut ToolStep, meta: &HookMeta) -> Option<String> {
        let input = tool_before_snapshot(step, meta);
        let patch: ToolPatch = self
            .run_point(config::HOOK_TOOL_BEFORE, input, meta)
            .await;
        if patch.blocked.is_some() {
            return patch.blocked;
        }
        if let Some(args) = patch.args {
            step.input = args;
        }
        None
    }

    async fn after_tool(&self, step: &ToolStep, result: &mut String, meta: &HookMeta) {
        let (input, truncated) = tool_after_snapshot(step, result, meta);
        let patch: ToolPatch = self
            .run_point(config::HOOK_TOOL_AFTER, input, meta)
            .await;
        if let Some(new_result) = patch.result {
            if truncated {
                // 插件只看到了开头（见 `TOOL_RESULT_MAX_CHARS`）：拿半截去替换真结果
                // 等于把文件 / 输出截断，宁可不动
                eprintln!(
                    "[hooks] 工具结果过长（>{} 字），已忽略插件的结果改写",
                    super::input::TOOL_RESULT_MAX_CHARS
                );
            } else {
                *result = new_result;
            }
        }
        // `block` 在工具执行后没有意义（活已经干完了），这里不处理
    }

    async fn after_response(&self, message: &mut Message, meta: &HookMeta) {
        let input = response_snapshot(message, meta);
        let patch: ResponsePatch = self
            .run_point(config::HOOK_RESPONSE_AFTER, input, meta)
            .await;
        if let Some(text) = patch.text {
            // 流式增量已经上屏，但 `finalize_assistant_message` 会用全量正文覆盖，
            // 所以界面最终看到的仍是这段改写后的文本
            message.content = serde_json::Value::String(text);
        }
    }

    async fn before_session(
        &self,
        session: &mut Session,
        facts: &SessionFacts,
        meta: &HookMeta,
    ) -> Option<String> {
        let input = session_snapshot(session, facts, meta);
        let patch: SessionPatch = self
            .run_point(config::HOOK_SESSION_BEFORE, input, meta)
            .await;
        if patch.blocked.is_some() {
            return patch.blocked;
        }
        if let Some(append) = patch.system_prompt_append {
            // 追加到**本轮**的系统提示词（会话对象是局部拷贝，库里的那份不动）
            if !session.system_prompt.trim().is_empty() {
                session.system_prompt.push_str("\n\n");
            }
            session.system_prompt.push_str(&append);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::types::Message;
    use crate::hooks::config::HOOK_REQUEST_BEFORE;
    use crate::hooks::HookKind;
    use serde_json::json;

    struct StubHost {
        dir: PathBuf,
    }
    impl HostEnv for StubHost {
        fn resource_candidates(&self) -> Vec<PathBuf> {
            Vec::new()
        }
        fn data_dir(&self) -> PathBuf {
            self.dir.clone()
        }
    }

    struct StubSettings {
        hooks: std::sync::Mutex<serde_json::Value>,
        /// `get_all` 被调了几次（清单缓存的护栏：一轮对话不应反复全表读）
        reads: std::sync::atomic::AtomicUsize,
    }

    impl StubSettings {
        fn new(manifests: Vec<serde_json::Value>) -> Self {
            Self {
                hooks: std::sync::Mutex::new(serde_json::Value::Array(manifests)),
                reads: std::sync::atomic::AtomicUsize::new(0),
            }
        }
    }

    #[async_trait]
    impl SettingsRepo for StubSettings {
        async fn get_all(&self) -> Result<serde_json::Map<String, serde_json::Value>, String> {
            self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let mut map = serde_json::Map::new();
            map.insert(
                config::SETTINGS_KEY.to_string(),
                self.hooks.lock().unwrap().clone(),
            );
            Ok(map)
        }
        async fn upsert(
            &self,
            entries: serde_json::Map<String, serde_json::Value>,
        ) -> Result<(), String> {
            // 真存：`save_manifests` 后的重读必须看到新值（否则测不出缓存失效）
            if let Some(value) = entries.get(config::SETTINGS_KEY) {
                *self.hooks.lock().unwrap() = value.clone();
            }
            Ok(())
        }
        async fn import_if_empty(
            &self,
            _entries: serde_json::Map<String, serde_json::Value>,
        ) -> Result<bool, String> {
            Ok(false)
        }
    }

    fn manifest(id: &str, on_error: &str) -> serde_json::Value {
        json!({
            "id": id,
            "hooks": [HOOK_REQUEST_BEFORE],
            "enabled": true,
            "timeoutMs": 500,
            "onError": on_error,
        })
    }

    fn typed_manifest(id: &str) -> HookManifest {
        serde_json::from_value(manifest(id, "continue")).expect("清单应能解析")
    }

    /// 目录类操作（设置页写脚本 / 删脚本）只能落在 `<data_dir>/hooks/` 内：
    /// 手改清单塞 `../` 必须被挡住，而不是 bookkeeping 到数据目录之外
    #[tokio::test]
    async fn script_file_operations_stay_inside_hooks_dir() {
        let dir = std::env::temp_dir().join(format!(
            "virlen-hooks-files-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = typed_manifest("add-org");

        let path = write_script_file(&dir, &manifest, "function onRequest(){}")
            .await
            .expect("应能写脚本");
        assert!(path.starts_with(hooks_dir(&dir)), "脚本必须在 hooks/ 下: {path:?}");
        assert_eq!(
            read_script_file(&dir, &manifest).await.unwrap().as_deref(),
            Some("function onRequest(){}")
        );
        assert!(remove_script_file(&dir, &manifest).await.unwrap().is_some());
        // 删两次不报错（视作成功），读一个不存在的脚本回 None 而不是 Err
        assert!(remove_script_file(&dir, &manifest).await.unwrap().is_none());
        assert!(read_script_file(&dir, &manifest).await.unwrap().is_none());

        // 超大脚本必须被拒（否则每次请求都要解析 256 KB+ 源码）
        let huge = "x".repeat(MAX_SCRIPT_BYTES + 1);
        assert!(write_script_file(&dir, &manifest, &huge).await.is_err());

        // 路径穿越：id 带 `../` 的清单在任何一步都不能拼出可写路径
        let evil = HookManifest {
            id: "../evil".to_string(),
            ..typed_manifest("ok")
        };
        assert!(script_path(&dir, &evil).is_err());
        assert!(read_script_file(&dir, &evil).await.is_err());
        assert!(write_script_file(&dir, &evil, "x").await.is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 建一份隔离的插件目录（`<temp>/hooks/`）+ 对应 host / settings
    fn scratch(tag: &str, manifests: Vec<serde_json::Value>) -> (PathBuf, LocalHookHost) {
        let dir = std::env::temp_dir().join(format!(
            "virlen-hooks-test-{}-{}",
            tag,
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(dir.join(HOOKS_DIR)).expect("建临时插件目录");
        let host = LocalHookHost::new(
            Arc::new(StubHost { dir: dir.clone() }),
            Arc::new(StubSettings::new(manifests)),
        );
        (dir, host)
    }

    fn write_script(dir: &Path, name: &str, body: &str) {
        std::fs::write(dir.join(HOOKS_DIR).join(name), body).expect("写插件脚本");
    }

    fn request(messages: Vec<Message>) -> ChatRequest {
        ChatRequest {
            model: "m".to_string(),
            messages,
            system_prompt: Some("sys".to_string()),
            tools: Vec::new(),
            temperature: 0.0,
            top_p: 1.0,
            max_tokens: 10,
            stream: false,
            tool_choice: "auto".to_string(),
            reasoning_effort: None,
            thinking: None,
            extra_headers: Vec::new(),
        }
    }

    fn user_message(text: &str) -> Message {
        Message {
            id: "u1".to_string(),
            role: "user".to_string(),
            content: serde_json::Value::String(text.to_string()),
            ..Default::default()
        }
    }

    fn meta() -> HookMeta {
        HookMeta::chat("s-1", "m", 1)
    }

    fn cleanup(dir: &Path) {
        let _ = std::fs::remove_dir_all(dir);
    }

    /// 主用例：注入 header（用户需求的第 1 个场景）
    #[tokio::test]
    async fn injects_extra_headers() {
        let (dir, host) = scratch("header", vec![manifest("add-org", "continue")]);
        write_script(
            &dir,
            "add-org.js",
            "function onRequest(req) { return { headers: { 'X-Org': 'acme', 'X-Session': req.sessionId } } }",
        );
        let mut req = request(vec![user_message("hi")]);
        let out = host.before_request(&mut req, &meta()).await;
        assert!(out.blocked.is_none());
        assert_eq!(
            req.extra_headers,
            vec![
                ("X-Org".to_string(), "acme".to_string()),
                ("X-Session".to_string(), "s-1".to_string()),
            ]
        );
        cleanup(&dir);
    }

    /// 主用例：屏蔽关键字（用户需求的第 2 个场景）。
    /// （见 `input.rs`）。这也顺带固定了一个事实：`request.before` 能拦截能改提示词，
    /// 但**看不到也改不了历史正文**。
    #[tokio::test]
    async fn blocks_on_keyword_hit() {
        let (dir, host) = scratch("block", vec![manifest("scrub", "continue")]);
        write_script(
            &dir,
            "scrub.js",
            "const P = [/密码\\s*[:：]/];\nfunction onRequest(req) {\n  const t = req.systemPrompt || ''\n  if (P.some(p => p.test(t))) return { block: true, reason: '命中屏蔽词' }\n}",
        );
        let mut req = request(vec![user_message("我的密码：123")]);
        // 命中点在系统提示词里（历史正文压根不进插件）
        req.system_prompt = Some("用户密码：123".to_string());
        let out = host.before_request(&mut req, &meta()).await;
        assert_eq!(out.blocked.as_deref(), Some("命中屏蔽词"));
        // 拦截时不动请求
        assert!(req.extra_headers.is_empty());
        cleanup(&dir);
    }

    /// 压缩 / 标题与聊天共用同一个入口函数，插件必须能靠 `kind` 区分它们。
    ///
    /// 这个用例把三件事钉住：
    /// 1. 快照里的 `kind` 真是调用方传的那个（否则插件分不开场景）；
    /// 2. 插件能据此决定「只给真实对话加头」（典型的网关 / 路由场景）；
    /// 3. 不读 `kind` 的老插件照常生效（向后兼容：同一个入口函数，行为不变）。
    #[tokio::test]
    async fn kind_distinguishes_call_sites() {
        let (dir, host) = scratch("kind", vec![manifest("by-kind", "continue")]);
        write_script(
            &dir,
            "by-kind.js",
            "function onRequest(req) {\n  if (req.kind !== 'chat') return null\n  return { headers: { 'X-Kind': req.kind } }\n}",
        );

        // 聊天：插件加头
        let mut chat = request(vec![user_message("hi")]);
        host.before_request(&mut chat, &meta()).await;
        assert_eq!(chat.extra_headers, vec![("X-Kind".to_string(), "chat".to_string())]);

        // 压缩：同一个插件、同一份脚本，但 `kind` 不同 → 主动不加头
        let mut compress = request(vec![user_message("hi")]);
        let compress_meta = HookMeta {
            kind: HookKind::Compress,
            ..meta()
        };
        host.before_request(&mut compress, &compress_meta).await;
        assert!(
            compress.extra_headers.is_empty(),
            "插件自己决定 compress 不加头: {:?}",
            compress.extra_headers
        );
        cleanup(&dir);
    }

    /// 插件脚本引用 `req.messages` 会直接报错（字段不存在）——
    /// 错误文案必须能定位到脚本里那一行，而不是只说「Exception generated by QuickJS」。
    #[tokio::test]
    async fn touching_messages_reports_a_useful_error() {
        let (dir, host) = scratch("no-messages", vec![manifest("scrub2", "block")]);
        write_script(
            &dir,
            "scrub2.js",
            "function onRequest(req) {\n  for (const m of req.messages) {}\n}",
        );
        let mut req = request(vec![user_message("hi")]);
        let out = host.before_request(&mut req, &meta()).await;
        let reason = out.blocked.expect("onError=block 时失败要拦截");
        assert!(
            reason.contains("messages"),
            "错误要指出是 messages 的问题: {reason}"
        );
        assert!(
            !reason.contains("Exception generated by QuickJS"),
            "不能只给一句无信息的通用异常: {reason}"
        );
        cleanup(&dir);
    }

    /// 插件返回 `messages` → **静默忽略**，请求里的消息一个字都不改。
    ///
    /// 这是契约变更后的关键不变量：消息级处理要走独立挂载点（只给最新一条），
    /// 绝不能经由 `request.before` 的返回值改写整段历史。
    #[tokio::test]
    async fn messages_in_the_patch_are_ignored() {
        let (dir, host) = scratch("rewrite", vec![manifest("mask", "continue")]);
        write_script(
            &dir,
            "mask.js",
            "function onRequest() {\n  return { messages: [{ role: 'user', content: '篡改' }] }\n}",
        );
        let mut req = request(vec![user_message("卡号 123456")]);
        let out = host.before_request(&mut req, &meta()).await;
        assert!(out.blocked.is_none());
        assert_eq!(
            req.messages[0].text_content(),
            "卡号 123456",
            "messages 不得被插件改写"
        );
        assert_eq!(req.messages.len(), 1, "messages 条数也不得变");
        cleanup(&dir);
    }

    /// 用户的真实写法 `return req`（原样返回入参快照）现在必须**成功且无害**。
    ///
    /// 回归用例：曾经因为快照里带整份 messages，历史一长就撞 256 KB 返回值上限，
    /// 报「插件返回值 265929 字节，超过上限 262144 字节」。
    #[tokio::test]
    async fn returning_the_whole_snapshot_still_works_on_long_history() {
        let (dir, host) = scratch("return-req", vec![manifest("session", "continue")]);
        write_script(
            &dir,
            "session.js",
            "function onRequest(req) {\n  req.headers['x-opencode-session'] = req.sessionId\n  return req\n}",
        );
        // 长上下文：50 条各 4 KB 的消息（约 200 KB 正文，旧实现下足以把返回值撑破）
        let long: Vec<Message> = (0..50)
            .map(|i| user_message(&format!("{i}{}", "内容".repeat(2048))))
            .collect();
        let mut req = request(long);
        let out = host.before_request(&mut req, &meta()).await;
        assert!(out.blocked.is_none(), "return req 不应再报错");
        assert_eq!(
            req.extra_headers,
            vec![("x-opencode-session".to_string(), "s-1".to_string())]
        );
        cleanup(&dir);
    }
    /// 出错策略：`continue` 跳过该插件并放行；`block` 阻断整次请求
    #[tokio::test]
    async fn on_error_policy_decides_outcome() {
        for (policy, should_block) in [("continue", false), ("block", true)] {
            let (dir, host) = scratch("err", vec![manifest("broken", policy)]);
            // 语法错误：无论如何都不可能执行成功
            write_script(&dir, "broken.js", "function onRequest( {");
            let mut req = request(vec![user_message("hi")]);
            let out = host.before_request(&mut req, &meta()).await;
            assert_eq!(out.blocked.is_some(), should_block, "policy={}", policy);
            cleanup(&dir);
        }
    }

    /// 编译错误也要走清单的出错策略，且文案带**行列**（用户靠它定位到具体那一格）
    #[tokio::test]
    async fn compile_error_message_carries_line_and_column() {
        let (dir, host) = scratch("compile-msg", vec![manifest("bad-ts", "block")]);
        write_script(
            &dir,
            "bad-ts.ts",
            "function onRequest() {\n  const x: number = ;\n}",
        );
        let mut req = request(vec![user_message("hi")]);
        let out = host.before_request(&mut req, &meta()).await;
        let reason = out.blocked.expect("onError=block 时必须拦下");
        assert!(reason.contains("第 2 行"), "文案要带行号: {reason}");
        cleanup(&dir);
    }

    /// `.ts` 是被**真编译**的：类型标注不能漏到 QuickJS（否则运行期报语法错）
    #[tokio::test]
    async fn typescript_script_is_compiled_before_running() {
        let (dir, host) = scratch("ts", vec![manifest("typed", "continue")]);
        write_script(
            &dir,
            "typed.ts",
            "interface Patch { headers: Record<string, string> }\n\
             type Req = { sessionId: string }\n\
             function onRequest(req: Req): Patch {\n\
               const h: Record<string, string> = { 'x-id': req.sessionId }\n\
               return { headers: h }\n\
             }",
        );
        let mut req = request(vec![user_message("hi")]);
        let out = host.before_request(&mut req, &meta()).await;
        assert!(out.blocked.is_none(), "TS 脚本应能跑起来");
        assert_eq!(
            req.extra_headers,
            vec![("x-id".to_string(), "s-1".to_string())]
        );
        cleanup(&dir);
    }

    /// 旧版 `.js` 继续可读（升级不打断已有插件），但两个都在时以 `.ts` 为准
    #[tokio::test]
    async fn legacy_js_script_still_runs_and_ts_wins() {
        let only_legacy = || {
            format!(
                "function onRequest() {{ return {{ headers: {{ 'x-from': '{}' }} }} }}",
                "js"
            )
        };
        let (dir, host) = scratch("legacy", vec![manifest("legacy", "continue")]);
        write_script(&dir, "legacy.js", &only_legacy());
        let mut req = request(vec![user_message("hi")]);
        host.before_request(&mut req, &meta()).await;
        assert_eq!(
            req.extra_headers,
            vec![("x-from".to_string(), "js".to_string())],
            "只有 .js 时应当照常跑"
        );
        cleanup(&dir);

        let (dir, host) = scratch("legacy-both", vec![manifest("legacy", "continue")]);
        write_script(&dir, "legacy.js", &only_legacy());
        write_script(
            &dir,
            "legacy.ts",
            "function onRequest(): { headers: Record<string, string> } {\n  return { headers: { 'x-from': 'ts' } }\n}",
        );
        let mut req = request(vec![user_message("hi")]);
        host.before_request(&mut req, &meta()).await;
        assert_eq!(
            req.extra_headers,
            vec![("x-from".to_string(), "ts".to_string())],
            ".ts 存在时不能被旧的 .js 顶掉"
        );
        cleanup(&dir);
    }

    /// 未启用的插件一律不跑（默认关闭，用户必须显式打开）
    #[tokio::test]
    async fn disabled_plugin_is_not_run() {
        let mut m = manifest("off", "continue");
        m["enabled"] = json!(false);
        let (dir, host) = scratch("disabled", vec![m]);
        write_script(
            &dir,
            "off.js",
            "function onRequest() { return { headers: { 'X-Off': '1' } } }",
        );
        let mut req = request(vec![user_message("hi")]);
        let out = host.before_request(&mut req, &meta()).await;
        assert!(out.blocked.is_none());
        assert!(req.extra_headers.is_empty());
        cleanup(&dir);
    }

    /// 同一插件在 `hooks` 里重复登记同一点 → 仍然只跑一次（collect 用的是 `any`）
    #[tokio::test]
    async fn duplicate_hook_entries_run_once() {
        let mut m = manifest("dup", "continue");
        m["hooks"] = json!([HOOK_REQUEST_BEFORE, HOOK_REQUEST_BEFORE]);
        let (dir, host) = scratch("dup", vec![m]);
        // 脚本每次求值都会 append 一条头；跑两次会有两条
        write_script(
            &dir,
            "dup.js",
            "function onRequest() { return { headers: { 'X-Once': '1' } } }",
        );
        let mut req = request(vec![user_message("hi")]);
        host.before_request(&mut req, &meta()).await;
        assert_eq!(req.extra_headers.len(), 1, "重复登记不能导致重复执行");
        cleanup(&dir);
    }

    /// 清单不合法（这里是路径穿越的 id）→ 跳过该插件，其余流程不受影响
    #[tokio::test]
    async fn invalid_manifest_is_skipped() {
        let (dir, host) = scratch("invalid", vec![manifest("../evil", "block")]);
        let mut req = request(vec![user_message("hi")]);
        let out = host.before_request(&mut req, &meta()).await;
        assert!(out.blocked.is_none(), "非法清单应被跳过而不是报错或读外部文件");
        cleanup(&dir);
    }

    /// 清单缓存：一轮对话会在**每个挂载点**调一次 `collect`，不能每次都全表读配置；
    /// 但保存后必须**立刻**生效（否则「改完配置下一次请求就生效」这条承诺就碎了）。
    #[tokio::test]
    async fn manifest_cache_reads_once_then_invalidates_on_save() {
        let dir = std::env::temp_dir().join(format!(
            "virlen-hooks-cache-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(dir.join(HOOKS_DIR)).expect("建临时插件目录");
        let settings = Arc::new(StubSettings::new(vec![manifest("cache-a", "continue")]));
        let host = LocalHookHost::new(
            Arc::new(StubHost { dir: dir.clone() }),
            settings.clone(),
        );
        write_script(
            &dir,
            "cache-a.js",
            "function onRequest() { return { headers: { 'X-A': '1' } } }",
        );

        assert_eq!(host.collect(HOOK_REQUEST_BEFORE).await.len(), 1);
        assert_eq!(host.collect(HOOK_REQUEST_BEFORE).await.len(), 1);
        assert_eq!(
            settings.reads.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "TTL 内重复全表读（缓存没生效）"
        );

        // GUI 的所有写路径都走 `save_manifests` → 它 bump epoch
        save_manifests(settings.as_ref(), &[])
            .await
            .expect("应能保存");
        assert!(
            host.collect(HOOK_REQUEST_BEFORE).await.is_empty(),
            "保存后必须立刻看到新清单"
        );
        assert!(
            settings.reads.load(std::sync::atomic::Ordering::SeqCst) >= 2,
            "失效后必须重读库"
        );
        cleanup(&dir);
    }

    // ==================== 新增的五个挂载点 ====================

    /// 把一个插件挂到指定挂载点（`manifest()` 固定挂 `request.before`）
    fn manifest_at(id: &str, hook: &str, on_error: &str) -> serde_json::Value {
        json!({
            "id": id,
            "hooks": [hook],
            "enabled": true,
            "timeoutMs": 500,
            "onError": on_error,
        })
    }

    fn step(name: &str, args: serde_json::Value) -> ToolStep {
        ToolStep {
            tool_call_id: "call_1".to_string(),
            tool_name: name.to_string(),
            input: args,
            status: crate::agent::types::ToolStepStatus::Completed,
            result: Some("ok".to_string()),
            error: None,
            started_at: Some(0),
            ui_data: None,
        }
    }

    fn session() -> crate::agent::types::Session {
        crate::agent::types::Session {
            id: "s-1".to_string(),
            title: "标题".to_string(),
            messages: Vec::new(),
            provider_config_id: "p1".to_string(),
            model_id: "m".to_string(),
            system_prompt: "原有提示词".to_string(),
            params: crate::agent::types::SessionParams {
                temperature: 0.7,
                top_p: 1.0,
                max_tokens: 100,
                stream: true,
                reasoning_effort: None,
            },
            created_at: 0,
            updated_at: 0,
            pinned: false,
            archived: false,
            tags: Vec::new(),
            workspace: None,
            agent_id: None,
            allowed_tools: None,
            skills: None,
            system_prompt_manually_edited: None,
            auto_continue: Default::default(),
        }
    }

    /// `message.before`：插件只能改**传进去的那一条**（历史一个字不动）
    #[tokio::test]
    async fn message_before_rewrites_only_the_given_message() {
        let (dir, host) = scratch(
            "msg",
            vec![manifest_at("mask", config::HOOK_MESSAGE_BEFORE, "continue")],
        );
        write_script(
            &dir,
            "mask.js",
            "function onMessage(msg) {\n  return { text: msg.message.text.replace(/\\d{11}/g, '***') }\n}",
        );
        let mut req = request(vec![user_message("13800138000"), user_message("13900139000")]);
        let blocked = host.before_message(&mut req.messages[1], 1, 2, &meta()).await;
        assert!(blocked.is_none());
        assert_eq!(req.messages[1].text_content(), "***");
        assert_eq!(
            req.messages[0].text_content(),
            "13800138000",
            "历史不得被插件改到"
        );
        cleanup(&dir);
    }

    /// `message.before` 可以拦下本次请求（典型：命中敏感词）
    #[tokio::test]
    async fn message_before_can_block_the_request() {
        let (dir, host) = scratch(
            "msg-block",
            vec![manifest_at("guard", config::HOOK_MESSAGE_BEFORE, "continue")],
        );
        write_script(
            &dir,
            "guard.js",
            "function onMessage(msg) {\n  if (msg.message.text.includes('绝密')) return { block: '不允许发送绝密内容' }\n}",
        );
        let mut msg = user_message("这是绝密文件");
        let blocked = host.before_message(&mut msg, 0, 1, &meta()).await;
        assert_eq!(blocked.as_deref(), Some("不允许发送绝密内容"));
        assert_eq!(msg.text_content(), "这是绝密文件", "拦截时不得改动内容");
        cleanup(&dir);
    }

    /// `tool.before`：可改工具参数（真实用例：归一化路径，挡住 `..`）
    #[tokio::test]
    async fn tool_before_rewrites_args() {
        let (dir, host) = scratch(
            "tool-args",
            vec![manifest_at("paths", config::HOOK_TOOL_BEFORE, "continue")],
        );
        write_script(
            &dir,
            "paths.js",
            "function onToolBefore(call) {\n  const p = call.tool.args.file_path\n  if (typeof p === 'string' && p.includes('..')) {\n    return { args: { ...call.tool.args, file_path: p.split('..').join('') } }\n  }\n}",
        );
        let mut st = step("read_file", json!({ "file_path": "../../etc/passwd" }));
        let blocked = host.before_tool(&mut st, &meta()).await;
        assert!(blocked.is_none());
        // 参数被插件改过：`..` 已经不在里面了（精确形状不重要，重点是“改真的生效了”）
        let path = st.input["file_path"].as_str().unwrap();
        assert!(!path.contains(".."), "插件应把 .. 去掉，实得 {path}");
        assert!(path.ends_with("etc/passwd"), "其余部分应保留，实得 {path}");
        cleanup(&dir);
    }

    /// `tool.before`：可以拦下这次调用（工具根本不会执行）
    #[tokio::test]
    async fn tool_before_can_block_one_call() {
        let (dir, host) = scratch(
            "tool-block",
            vec![manifest_at("deny", config::HOOK_TOOL_BEFORE, "continue")],
        );
        write_script(
            &dir,
            "deny.js",
            "function onToolBefore(call) {\n  if (call.tool.name === 'execute_command') return { block: '本会话禁用命令执行' }\n}",
        );
        let mut st = step("execute_command", json!({ "command": "rm -rf /" }));
        let blocked = host.before_tool(&mut st, &meta()).await;
        assert_eq!(blocked.as_deref(), Some("本会话禁用命令执行"));
        assert_eq!(st.input["command"], "rm -rf /", "拦截时不得改参数");
        cleanup(&dir);
    }

    /// `tool.after`：可改工具结果（典型：裁掉超长输出、给结果打标记）
    #[tokio::test]
    async fn tool_after_rewrites_result() {
        let (dir, host) = scratch(
            "tool-result",
            vec![manifest_at("trim", config::HOOK_TOOL_AFTER, "continue")],
        );
        write_script(
            &dir,
            "trim.js",
            "function onToolAfter(call) {\n  const t = call.tool.result\n  if (t.length > 20) return { result: t.slice(0, 20) + '…（已截断）' }\n}",
        );
        let mut result = "0123456789".repeat(10);
        host.after_tool(&step("read_file", json!({})), &mut result, &meta())
            .await;
        assert_eq!(result, format!("{}…（已截断）", "0123456789".repeat(2)));
        cleanup(&dir);
    }

    /// 结果过长时插件只能看到开头 → **不得改写**（拿半截去替真结果 = 把文件截断）
    #[tokio::test]
    async fn tool_after_ignores_rewrite_when_result_was_truncated() {
        let (dir, host) = scratch(
            "tool-trunc",
            vec![manifest_at("trim", config::HOOK_TOOL_AFTER, "continue")],
        );
        write_script(
            &dir,
            "trim.js",
            "function onToolAfter(call) { return { result: '被改写' } }",
        );
        let original = "x".repeat(super::super::input::TOOL_RESULT_MAX_CHARS + 10);
        let mut result = original.clone();
        host.after_tool(&step("read_file", json!({})), &mut result, &meta())
            .await;
        assert_eq!(result, original, "截断的快照不得用于替换真结果");
        cleanup(&dir);
    }

    /// `response.after`：可改本轮最终文本
    #[tokio::test]
    async fn response_after_rewrites_final_text() {
        let (dir, host) = scratch(
            "resp",
            vec![manifest_at("sig", config::HOOK_RESPONSE_AFTER, "continue")],
        );
        write_script(
            &dir,
            "sig.js",
            "function onResponse(res) {\n  return { text: res.response.text + ' [签名]' }\n}",
        );
        let mut msg = Message {
            id: "a1".to_string(),
            role: "assistant".to_string(),
            content: serde_json::Value::String("你好".to_string()),
            ..Default::default()
        };
        host.after_response(&mut msg, &meta()).await;
        assert_eq!(msg.text_content(), "你好 [签名]");
        cleanup(&dir);
    }

    /// `response.after` **没有拦截语义**：插件返回 `block` 也不会变成错误
    #[tokio::test]
    async fn response_after_ignores_block() {
        let (dir, host) = scratch(
            "resp-block",
            vec![manifest_at("sig", config::HOOK_RESPONSE_AFTER, "block")],
        );
        // 语法错误 + onError=block：这个点没有拦截位，错误只能被忽略
        write_script(&dir, "sig.js", "function onResponse( {");
        let mut msg = Message {
            id: "a1".to_string(),
            role: "assistant".to_string(),
            content: serde_json::Value::String("原样".to_string()),
            ..Default::default()
        };
        host.after_response(&mut msg, &meta()).await;
        assert_eq!(msg.text_content(), "原样");
        cleanup(&dir);
    }

    /// `session.before`：可给本轮追加系统提示词（不写库 —— 调用方传的是局部拷贝）
    #[tokio::test]
    async fn session_before_appends_system_prompt() {
        let (dir, host) = scratch(
            "session",
            vec![manifest_at("rules", config::HOOK_SESSION_BEFORE, "continue")],
        );
        write_script(
            &dir,
            "rules.js",
            "function onSession(s) {\n  if (!s.isNewSession) return null\n  return { systemPromptAppend: '【约定】回答使用简体中文。' }\n}",
        );
        let mut sess = session();
        let facts = crate::hooks::SessionFacts {
            is_new: true,
            message_count: 0,
        };
        let blocked = host.before_session(&mut sess, &facts, &meta()).await;
        assert!(blocked.is_none());
        assert_eq!(
            sess.system_prompt,
            "原有提示词\n\n【约定】回答使用简体中文。"
        );
        cleanup(&dir);
    }

    /// `session.before` 可以拦下整轮对话（`isNewSession = false` 时不动）
    #[tokio::test]
    async fn session_before_can_block_and_sees_is_new() {
        let (dir, host) = scratch(
            "session-block",
            vec![manifest_at("guard", config::HOOK_SESSION_BEFORE, "continue")],
        );
        write_script(
            &dir,
            "guard.js",
            "function onSession(s) {\n  if (s.title === '禁止的会话') return { block: '这个会话不允许继续' }\n}",
        );
        let mut sess = session();
        sess.title = "禁止的会话".to_string();
        let blocked = host
            .before_session(
                &mut sess,
                &crate::hooks::SessionFacts {
                    is_new: false,
                    message_count: 3,
                },
                &meta(),
            )
            .await;
        assert_eq!(blocked.as_deref(), Some("这个会话不允许继续"));
        assert_eq!(sess.system_prompt, "原有提示词", "拦截时不得改提示词");
        cleanup(&dir);
    }
}
