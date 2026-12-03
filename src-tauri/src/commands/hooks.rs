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

use std::path::PathBuf;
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

/// 列表页的一次性拉取：清单 + 目录 + 可选项与上下界（前端不硬编码节流口径）
#[tauri::command]
pub async fn cmd_hooks_list(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    let settings = settings_of(&app);
    let dir = hooks::hooks_dir(&data_dir(&app));
    let mut entries: Vec<HookListEntry> = Vec::new();
    for manifest in hooks::load_manifests(settings.as_ref()).await {
        // 路径算不出来（id 非法）时如实留空：界面据此提示「清单坏了」
        let (path, exists) = match hooks::script_path(&dir, &manifest) {
            Ok(path) => {
                let exists = tokio::fs::metadata(&path).await.is_ok();
                (path.to_string_lossy().to_string(), exists)
            }
            Err(_) => (String::new(), false),
        };
        entries.push(HookListEntry {
            invalid_reason: manifest.validate().err(),
            manifest,
            script_exists: exists,
            script_path: path,
        });
    }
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
    let script_removed = match hooks::script_path(&hooks::hooks_dir(&data_dir(&app)), &target) {
        Ok(path) if path.exists() => {
            tokio::task::spawn_blocking(move || trash::delete(&path)).await
                .map_err(|e| format!("Task join error: {}", e))?
                .map(|_| true)
                .unwrap_or(false)
        }
        // 路径不合法（清单本来就坏了）或文件不存在：没什么可删的
        _ => false,
    };
    Ok(json!({ "ok": true, "scriptRemoved": script_removed }))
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

/// 读脚本正文（编辑器打开时调）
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
    let path = hooks::script_path(&hooks::hooks_dir(&data_dir(&app)), manifest)?;
    let content = hooks::read_script_file(&data_dir(&app), manifest).await?;
    Ok(json!({
        "path": path.to_string_lossy(),
        "exists": content.is_some(),
        "content": content.unwrap_or_default(),
    }))
}

/// 写脚本正文（编辑器保存时调）。`id` 必须是已存在的插件：不允许落成孤儿脚本。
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
    let path = hooks::write_script_file(&data_dir(&app), manifest, &content).await?;
    Ok(json!({ "ok": true, "path": path.to_string_lossy() }))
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
}
