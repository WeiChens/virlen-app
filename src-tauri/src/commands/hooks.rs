//! Hook 插件的 Tauri 命令层（薄壳）：清单校验 / 脚本路径 / 求值全在 `virlen_core::hooks`。
//!
//! 两条纪律：
//! 1. **写命令先校验清单**（`HookManifest::validate`）再落库：不合法的清单存进去只会被引擎静默跳过，
//!    用户会看到「插件在列表里、就是没生效」—— 保存那一刻就报错才是可修的。
//! 2. **不需要 reload / 事件**：`LocalHookHost` 每次请求都从 `app_settings` 读清单、脚本按 mtime 失效，
//!    所以改完配置下一次请求就生效（与 MCP 的 reload 模型不同，别照抄）。
//!
//! 为什么清单留在 `app_settings` 而不是像 MCP 那样由管理器内存持有：插件没有「连接」这种运行态，
//! 它的全部状态就是「哪些启用 + 脚本正文」，落库即真源；内存里再放一份只会与库漂移。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;
use serde_json::json;
use tauri::Manager;

use virlen_core::host::HostEnv;
use virlen_core::hooks::{
    self, HookManifest, DEFAULT_TIMEOUT_MS, MAX_TIMEOUT_MS, MIN_TIMEOUT_MS,
};
use virlen_core::session_db::{NoopSettingsRepo, SettingsRepo};

/// 应用数据目录（与引擎侧同一个 `HostEnv::data_dir()`；不另写路径逻辑）
fn data_dir(app: &tauri::AppHandle) -> PathBuf {
    crate::host::TauriHost::new(app.clone()).data_dir()
}

fn settings_of(app: &tauri::AppHandle) -> Arc<dyn SettingsRepo> {
    app.try_state::<Arc<dyn SettingsRepo>>()
        .map(|state| state.inner().clone())
        .unwrap_or_else(|| Arc::new(NoopSettingsRepo))
}

/// 列表行：清单本体 + 两件界面需要、但**不属于配置**的事实
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HookListEntry {
    #[serde(flatten)]
    manifest: HookManifest,
    /// 校验失败原因（`None` = 合规）。不合法也照列：躲起来只会让用户不知道哪条配置坏了
    invalid_reason: Option<String>,
    /// 脚本文件是否已存在（缺脚本时界面提示「还没写脚本」，而不是报一个运行期错误）
    script_exists: bool,
    script_path: String,
}

/// 一条清单 → 一行列表数据（校验结果 + 脚本是否已落盘）。
///
/// ⚠️ 入参是**数据目录**：`hooks/` 那一段由 `hooks::script_path` 自己拼。传 `hooks_dir()` 进来会
/// 拼成 `hooks/hooks/<id>.js` —— 脚本明明存过了，界面仍一直提示「脚本文件还不存在」。
async fn entry_of(data_root: &Path, manifest: HookManifest) -> HookListEntry {
    // 路径算不出来（id 非法）时如实留空：界面据此提示「清单坏了」
    let (path, exists) = match hooks::script_path(data_root, &manifest) {
        Ok(path) => {
            let exists = tokio::fs::metadata(&path).await.is_ok();
            (path.to_string_lossy().to_string(), exists)
        }
        Err(_) => (String::new(), false),
    };
    HookListEntry {
        invalid_reason: manifest.validate().err(),
        manifest,
        script_exists: exists,
        script_path: path,
    }
}

/// 列表页的一次性拉取：清单 + 目录 + 可选项与上下界（前端不硬编码节流口径）
#[tauri::command]
pub async fn cmd_hooks_list(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    let settings = settings_of(&app);
    let data_root = data_dir(&app);
    let mut entries: Vec<HookListEntry> = Vec::new();
    for manifest in hooks::load_manifests(settings.as_ref()).await {
        entries.push(entry_of(&data_root, manifest).await);
    }
    let dir = hooks::hooks_dir(&data_root);
    Ok(json!({
        "hooks": entries,
        "dir": dir.to_string_lossy(),
        "knownHooks": hooks::known_hooks(),
        "limits": {
            "minTimeoutMs": MIN_TIMEOUT_MS,
            "maxTimeoutMs": MAX_TIMEOUT_MS,
            "defaultTimeoutMs": DEFAULT_TIMEOUT_MS,
        },
    }))
}

/// 新增 / 编辑（以 `id` 为身份，整条覆盖）
#[tauri::command]
pub async fn cmd_hooks_upsert(
    app: tauri::AppHandle,
    manifest: HookManifest,
) -> Result<serde_json::Value, String> {
    manifest.validate()?;
    let id = manifest.id.clone();
    let settings = settings_of(&app);
    let mut all = hooks::load_manifests(settings.as_ref()).await;
    match all.iter().position(|item| item.id == id) {
        Some(index) => all[index] = manifest,
        None => all.push(manifest),
    }
    hooks::save_manifests(settings.as_ref(), &all).await?;
    Ok(json!({ "ok": true, "id": id }))
}

/// 删除插件：先摘清单，再把脚本送进回收站。
///
/// 顺序不能反：清单落库失败时脚本还在，用户还能再试一次；反过来就成了「配置指向一个已消失的文件」。
#[tauri::command]
pub async fn cmd_hooks_remove(app: tauri::AppHandle, id: String) -> Result<serde_json::Value, String> {
    let settings = settings_of(&app);
    let all = hooks::load_manifests(settings.as_ref()).await;
    let Some(target) = all.iter().find(|item| item.id == id).cloned() else {
        return Err(format!("找不到插件：{id}"));
    };
    let remaining: Vec<HookManifest> = all.into_iter().filter(|item| item.id != id).collect();
    hooks::save_manifests(settings.as_ref(), &remaining).await?;

    // 脚本是用户写的代码 → 走回收站语义（删错了能捞回来）；清理失败只提示，不回滚配置
    let candidates = script_candidates(&data_dir(&app), &target);
    let existing: Vec<PathBuf> = candidates.into_iter().filter(|path| path.exists()).collect();
    let script_removed = if existing.is_empty() {
        false
    } else {
        tokio::task::spawn_blocking(move || {
            let mut removed = false;
            for path in existing {
                removed |= trash::delete(&path).is_ok();
            }
            removed
        })
        .await
        .map_err(|e| format!("Task join error: {}", e))?
    };
    Ok(json!({ "ok": true, "scriptRemoved": script_removed }))
}

/// 删除插件时要清理的脚本路径（`.ts` 与升级前的 `.js`）。
///
/// ⚠️ 两个都要清：留着孤儿脚本时，下次建同名插件会直接捡到它 ——
///    那是最难解释的「新插件一建就跑起来」。
///
/// ⚠️ 清单不合法时返回**空表**：`legacy_script_file()` 只是字符串拼接，id 带 `../`
///    时拼出来的路径落在 hooks/ 之外（手改配置 / 旧版导入都可能带这种 id），
///    照删就是删到数据目录以外。
fn script_candidates(data_root: &Path, manifest: &HookManifest) -> Vec<PathBuf> {
    if manifest.validate().is_err() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(2);
    if let Ok(path) = hooks::script_path(data_root, manifest) {
        out.push(path);
    }
    out.push(hooks::hooks_dir(data_root).join(manifest.legacy_script_file()));
    out
}

/// 启停
#[tauri::command]
pub async fn cmd_hooks_set_enabled(
    app: tauri::AppHandle,
    id: String,
    enabled: bool,
) -> Result<serde_json::Value, String> {
    let settings = settings_of(&app);
    let mut all = hooks::load_manifests(settings.as_ref()).await;
    let Some(manifest) = all.iter_mut().find(|item| item.id == id) else {
        return Err(format!("找不到插件：{id}"));
    };
    manifest.enabled = enabled;
    hooks::save_manifests(settings.as_ref(), &all).await?;
    Ok(json!({ "ok": true }))
}

/// 读脚本正文（编辑器打开时调）。
///
/// 返回里带 `legacy`：正文本来自旧版的 `<id>.js`。界面据此提示「保存后会写到 `.ts`」，
/// 而不是让用户以为自己的文件莫名其妙换了名字。
#[tauri::command]
pub async fn cmd_hooks_read_script(
    app: tauri::AppHandle,
    id: String,
) -> Result<serde_json::Value, String> {
    let settings = settings_of(&app);
    let all = hooks::load_manifests(settings.as_ref()).await;
    let Some(manifest) = all.iter().find(|item| item.id == id) else {
        return Err(format!("找不到插件：{id}"));
    };
    let data_root = data_dir(&app);
    let path = hooks::script_path(&data_root, manifest)?;
    let content = hooks::read_script_file(&data_root, manifest).await?;
    let legacy = content.is_none();
    // 新版没写但旧版在：把旧正文读出来（用户一保存就迁成 .ts）
    let content = match content {
        Some(text) => Some(text),
        None => {
            let old = hooks::hooks_dir(&data_root).join(manifest.legacy_script_file());
            tokio::fs::read_to_string(&old).await.ok()
        }
    };
    Ok(json!({
        "path": path.to_string_lossy(),
        "exists": content.is_some(),
        "content": content.unwrap_or_default(),
        "legacy": legacy,
    }))
}

/// 校验脚本（不落盘）：把 TS 编译成 JS，编译不过就带行列报回来。
///
/// 为什么单独一个命令：编辑器要在**保存之前**就把「第 3 行第 12 列」指给用户，
/// 而保存会写盘 —— 不能为了看诊断就先改磁盘上的文件。
#[tauri::command]
pub async fn cmd_hooks_check_script(content: String) -> Result<serde_json::Value, String> {
    if content.len() > hooks::MAX_SCRIPT_BYTES {
        return Err(format!(
            "脚本 {} 字节，超过上限 {} 字节",
            content.len(),
            hooks::MAX_SCRIPT_BYTES
        ));
    }
    // oxc 是纯 CPU：搬到 blocking 线程，别占 IPC 的 reactor
    let (ok, diagnostics, js_bytes) = tokio::task::spawn_blocking(move || {
        match hooks::compile_script(&content) {
            Ok(js) => (true, Vec::new(), js.len()),
            Err(diagnostics) => (
                false,
                diagnostics.iter().map(|d| d.to_json()).collect::<Vec<_>>(),
                0,
            ),
        }
    })
    .await
    .map_err(|e| format!("校验任务异常: {}", e))?;
    Ok(json!({ "ok": ok, "diagnostics": diagnostics, "jsBytes": js_bytes }))
}

/// 写脚本正文（编辑器保存时调）。`id` 必须是已存在的插件：不允许落成孤儿脚本。
///
/// ⚠️ **先编译再落盘**：编译不过就当没保存（`ok: false` + 诊断），磁盘上仍是上一次能跑的版本。
/// 为什么不能「先存下来再报错」：`onError: block` 的插件一旦存下一份编译不过的脚本，
/// 下一次请求就会被拦住 —— 一个手误把自己锁在对话外面，这比「保存失败」難受得多。
/// 用户写的文本在编辑器里（受控 state），一个字都不会丢。
#[tauri::command]
pub async fn cmd_hooks_write_script(
    app: tauri::AppHandle,
    id: String,
    content: String,
) -> Result<serde_json::Value, String> {
    let settings = settings_of(&app);
    let all = hooks::load_manifests(settings.as_ref()).await;
    let Some(manifest) = all.iter().find(|item| item.id == id) else {
        return Err(format!("找不到插件：{id}"));
    };
    let path = hooks::script_path(&data_dir(&app), manifest)?;
    let source = content.clone();
    let compiled = tokio::task::spawn_blocking(move || hooks::compile_script(&source))
        .await
        .map_err(|e| format!("编译任务异常: {}", e))?;
    if let Err(diagnostics) = compiled {
        return Ok(json!({
            "ok": false,
            "saved": false,
            "path": path.to_string_lossy(),
            "error": hooks::compile_error_text(&diagnostics),
            "diagnostics": diagnostics.iter().map(|d| d.to_json()).collect::<Vec<_>>(),
        }));
    }
    let written = hooks::write_script_file(&data_dir(&app), manifest, &content).await?;
    Ok(json!({
        "ok": true,
        "saved": true,
        "path": written.to_string_lossy(),
        "diagnostics": [],
    }))
}

// 试跑命令已移除（2026-12）：UI 不再提供干跑面板，调试走真实请求 + 错误提示。

#[cfg(test)]
mod tests {
    use super::*;

    /// 列表行的 JSON 形状：前端直接读 `timeoutMs` / `onError` / `scriptExists`，
    /// 键名漂移 = 界面静默拿不到值（清单本身又是 camelCase 直传，这里一并钉住 flatten 行为）
    #[test]
    fn list_entry_serializes_camel_case() {
        let entry = HookListEntry {
            // 故意用旧单值 `hook`：反序列化必须能迁移（否则升级后所有插件都解析失败）
            manifest: serde_json::from_value(json!({
                "id": "add-org",
                "hook": "request.before"
            }))
            .expect("最小清单应能解析"),
            invalid_reason: None,
            script_exists: false,
            script_path: "C:/data/hooks/add-org.js".to_string(),
        };
        let value = serde_json::to_value(&entry).expect("应能序列化");
        assert_eq!(value["id"], "add-org");
        assert_eq!(value["hooks"], json!(["request.before"]));
        assert_eq!(value["timeoutMs"], 200);
        assert_eq!(value["onError"], "continue");
        assert_eq!(value["enabled"], false);
        assert_eq!(value["scriptExists"], false);
        assert!(value.get("invalidReason").is_some());
        assert!(value.get("hook").is_none(), "旧字段不能下发回前端");
    }

    /// 🔒 **安全回归**：删除插件时不能凭一个非法 id 拼出 hooks/ 之外的路径。
    ///
    /// 曾经的写法是先 `script_path()`（内部校验、失败就跳过）再无条件
    /// `hooks_dir().join(legacy_script_file())` —— 手改配置里那条 `id: "../evil"`
    /// 的清单会把 `trash::delete` 指向数据目录上一层。
    #[test]
    fn delete_candidates_never_escape_the_hooks_dir() {
        let root = Path::new("C:/data");
        let hooks_root = hooks::hooks_dir(root);

        let ok: HookManifest = serde_json::from_value(json!({
            "id": "add-org",
            "hooks": ["request.before"]
        }))
        .expect("清单应能解析");
        let paths = script_candidates(root, &ok);
        assert_eq!(paths.len(), 2, "`.ts` 与旧版 `.js` 都要清: {paths:?}");
        for path in &paths {
            assert!(path.starts_with(&hooks_root), "必须落在 hooks/ 内: {path:?}");
        }

        // 非法 id（路径穿越）：一条候选都不给 —— 配置照摘，文件不动
        let evil: HookManifest = serde_json::from_value(json!({
            "id": "../evil",
            "hooks": ["request.before"]
        }))
        .expect("清单本身可以反序列化，只是校验不过");
        assert!(
            script_candidates(root, &evil).is_empty(),
            "非法清单不得产生任何删除目标"
        );
    }

    fn temp_data_dir(tag: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("virlen-hooks-cmd-{tag}-{stamp}"));
        std::fs::create_dir_all(&dir).expect("建临时数据目录");
        dir
    }

    /// 回归（线上现象：保存过脚本，列表仍提示「脚本文件还不存在，保存一次编辑器即可创建。」）：
    /// `scriptExists` 只看**真实落盘位置**。写入口给的是数据目录，列表却曾多拼一层 `hooks/`
    /// （`hooks/hooks/<id>.js`），于是永远查不到。
    #[tokio::test]
    async fn script_exists_follows_real_script_location() {
        let data_root = temp_data_dir("script-exists");
        let manifest: HookManifest = serde_json::from_value(json!({
            "id": "add-org-header",
            "hooks": ["request.before"],
        }))
        .expect("清单应能解析");
        // 与 `cmd_hooks_write_script` 同一个写入口：两边必须是同一个路径
        let written = hooks::write_script_file(&data_root, &manifest, "function onRequest(){}")
            .await
            .expect("应能写脚本");

        let entry = entry_of(&data_root, manifest).await;
        assert!(entry.script_exists, "写过的脚本必须被认出来");
        assert_eq!(entry.script_path, written.to_string_lossy());

        // 真没写的插件仍要如实报 false（提示不能因为修 bug 就永远消失）
        let missing: HookManifest = serde_json::from_value(json!({
            "id": "never-written",
            "hooks": ["request.before"],
        }))
        .expect("清单应能解析");
        let entry = entry_of(&data_root, missing).await;
        assert!(!entry.script_exists);
        assert!(!entry.script_path.is_empty(), "路径仍要下发（界面用它说明会写到哪）");

        let _ = std::fs::remove_dir_all(&data_root);
    }
}
