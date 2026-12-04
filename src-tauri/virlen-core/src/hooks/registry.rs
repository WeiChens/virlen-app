//! 插件加载与执行链 —— `HookHost` 的生产实现（GUI / CLI 共用）。
//!
//! ```text
//! 配置（app_settings.hooks）──► 清单校验 ──► 脚本（<data_dir>/hooks/<id>.js，按 mtime 缓存）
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
use super::host::{HookHost, HookMeta, RequestHookOutcome};
use super::input::request_snapshot;
use super::outcome::RequestPatch;
use super::runtime;
use crate::agent::types::ChatRequest;
use crate::host::HostEnv;
use crate::session_db::SettingsRepo;
use async_trait::async_trait;
use serde_json::json;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// 数据目录下的插件目录名（`<data_dir>/hooks/`）
pub const HOOKS_DIR: &str = "hooks";
/// 单个脚本正文的大小上限。插件是「贴在每一次请求前面」的小变换，超过这个量级通常是把
/// 整段词典 / 数据表塞进了脚本（应改成按需生成，而不是每次求值都解析 256 KB 源码）。
pub const MAX_SCRIPT_BYTES: usize = 256 * 1024;
/// 同一挂载点最多串联多少个插件（装了一堆插件时，别把每次请求拖成秒级）
const MAX_HOOKS_PER_POINT: usize = 16;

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
    settings.upsert(entries).await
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
    script: String,
}

/// 生产实现：配置来自 `app_settings`，脚本来自宿主数据目录
pub struct LocalHookHost {
    host: Arc<dyn HostEnv>,
    settings: Arc<dyn SettingsRepo>,
    /// 脚本正文缓存（按文件 mtime 失效）：插件在每次 LLM 请求前都要跑，不能每次都读盘
    cache: Mutex<HashMap<String, CachedScript>>,
}

impl LocalHookHost {
    pub fn new(host: Arc<dyn HostEnv>, settings: Arc<dyn SettingsRepo>) -> Self {
        Self {
            host,
            settings,
            cache: Mutex::new(HashMap::new()),
        }
    }

    async fn read_script(&self, manifest: &HookManifest) -> Result<String, String> {
        let path = script_path(self.host.data_dir().as_path(), manifest)?;
        let meta = tokio::fs::metadata(&path)
            .await
            .map_err(|e| format!("读不到插件脚本 {}: {}", path.display(), e))?;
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
                    return Ok(cached.script.clone());
                }
            }
        }
        let script = tokio::fs::read_to_string(&path)
            .await
            .map_err(|e| format!("读取插件脚本 {} 失败: {}", path.display(), e))?;
        if let Ok(mut guard) = self.cache.lock() {
            guard.insert(
                key,
                CachedScript {
                    mtime_ms,
                    script: script.clone(),
                },
            );
        }
        Ok(script)
    }

    /// 取出本挂载点上**可用**的插件（已校验、脚本已读到），按 id 排序后截断
    async fn collect(&self, point: &str) -> Vec<(HookManifest, String)> {
        let mut out: Vec<(HookManifest, String)> = Vec::new();
        for manifest in load_manifests(self.settings.as_ref()).await {
            // 一个插件可挂多个点：用 `any` 而不是嵌套循环 —— 数组里重复登记也只跑一次
            if !manifest.enabled || !manifest.hooks.iter().any(|hook| hook == point) {
                continue;
            }
            if let Err(e) = manifest.validate() {
                eprintln!("[hooks] 清单不合法，已跳过该插件: {}", e);
                continue;
            }
            match self.read_script(&manifest).await {
                Ok(script) => out.push((manifest, script)),
                Err(e) => {
                    eprintln!("[hooks] {}", e);
                    crate::telemetry::track(
                        "hook.load.fail",
                        json!({ "id": manifest.id, "hook": point }),
                    );
                }
            }
        }
        out.sort_by(|a, b| a.0.id.cmp(&b.0.id));
        out.truncate(MAX_HOOKS_PER_POINT);
        out
    }
}

/// 单个插件的执行统计（回到主线程后再埋点，避免在 blocking 线程里碰全局 sink）
struct HookStat {
    id: String,
    status: &'static str,
    duration_ms: i64,
}

#[async_trait]
impl HookHost for LocalHookHost {
    async fn before_request(&self, req: &mut ChatRequest, meta: &HookMeta) -> RequestHookOutcome {
        let hooks = self.collect(config::HOOK_REQUEST_BEFORE).await;
        if hooks.is_empty() {
            return RequestHookOutcome::default();
        }
        let input = request_snapshot(req, meta);
        let input_json = match serde_json::to_string(&input) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("[hooks] 请求快照序列化失败（本次跳过插件）: {}", e);
                return RequestHookOutcome::default();
            }
        };

        let joined = tokio::task::spawn_blocking(move || {
            // 入口函数由挂载点决定（`KNOWN_HOOKS` 与 `entry_function` 成对，见 config.rs 单测）
            let entry = config::entry_function(config::HOOK_REQUEST_BEFORE)
                .expect("request.before 必须登记入口函数");
            let mut patch = RequestPatch::default();
            let mut stats: Vec<HookStat> = Vec::new();
            for (manifest, script) in hooks {
                let began = Instant::now();
                let outcome = runtime::call_hook(
                    &script,
                    entry,
                    &input_json,
                    Duration::from_millis(manifest.timeout_ms),
                )
                .and_then(|value| RequestPatch::from_value(&value));
                let duration_ms = began.elapsed().as_millis() as i64;
                match outcome {
                    Ok(own) => {
                        stats.push(HookStat {
                            id: manifest.id.clone(),
                            status: "ok",
                            duration_ms,
                        });
                        let blocked = own.blocked.clone();
                        patch.merge(own);
                        if blocked.is_some() {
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
                                    "[hooks] 插件「{}」执行失败（onError=continue，已跳过）: {}",
                                    manifest.display_name(),
                                    e
                                );
                            }
                            HookErrorPolicy::Block => {
                                patch.blocked = Some(format!(
                                    "插件「{}」执行失败：{}",
                                    manifest.display_name(),
                                    e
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
                // 只可能是 panic / 任务被取消：不猜插件干了什么，直接放行本次请求
                eprintln!("[hooks] 插件链任务异常（本次跳过插件）: {}", e);
                return RequestHookOutcome::default();
            }
        };

        for stat in &stats {
            crate::telemetry::track(
                "hook.run",
                json!({
                    "id": stat.id,
                    "hook": config::HOOK_REQUEST_BEFORE,
                    "status": stat.status,
                    "duration_ms": stat.duration_ms,
                    "session_id": crate::telemetry::hash_id(&meta.session_id),
                    "round": meta.round,
                }),
            );
        }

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

        if let Some(reason) = &patch.blocked {
            crate::telemetry::track(
                "hook.blocked",
                json!({
                    "hook": config::HOOK_REQUEST_BEFORE,
                    "session_id": crate::telemetry::hash_id(&meta.session_id),
                    "round": meta.round,
                    "reason_chars": reason.chars().count(),
                }),
            );
        }

        RequestHookOutcome {
            blocked: patch.blocked,
        }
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
        hooks: serde_json::Value,
    }

    #[async_trait]
    impl SettingsRepo for StubSettings {
        async fn get_all(&self) -> Result<serde_json::Map<String, serde_json::Value>, String> {
            let mut map = serde_json::Map::new();
            map.insert(config::SETTINGS_KEY.to_string(), self.hooks.clone());
            Ok(map)
        }
        async fn upsert(
            &self,
            _entries: serde_json::Map<String, serde_json::Value>,
        ) -> Result<(), String> {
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
            Arc::new(StubSettings {
                hooks: serde_json::Value::Array(manifests),
            }),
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
}
