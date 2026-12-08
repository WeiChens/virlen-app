//! `chat --tui-selftest <script.json>` —— 无 TTY 的自动化验收（contract-v6）。
//!
//! 为什么不用真 PTY：Windows 上要 `CreatePseudoConsole`，Unix 上要 `forkpty`，两套都要平台矩阵；
//! 而这个模式只验证**状态机 + 渲染**（布局、键位、退出序列），这些恰恰不需要真终端。
//!
//! 脚本格式见 `docs/cli-tui-tech-plan.md` §4.6：
//! ```jsonc
//! { "size": [100, 30],
//!   "steps": [
//!     { "key": "ctrl+o" },
//!     { "paste": "你好" },
//!     { "event": { "type": "notice", "text": "提示" } },
//!     { "expect": ["Ctrl+O 展开", "row:0 提示"] }
//!   ] }
//! ```
//! `expect` 是**包含**断言（逐行相等那份资产是 golden 帧）；`row:N ` 前缀表示只在该行里找。
//! 每一帧都会落到临时文件里，失败时按路径去翻。

use crate::tui::state::{Key, UiEvent, UiState};
use crate::tui::view::draw::frame_text;
use crate::{EXIT_ERROR, EXIT_OK};
use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};

/// 默认窗口尺寸（100x30 能放下侧边栏 + 输入块 + 几行消息）
const DEFAULT_SIZE: (u16, u16) = (100, 30);

/// 跑一份脚本；返回进程退出码
pub(crate) fn run(path: &Path, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let raw = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            let _ = writeln!(err, "[selftest] 读不到脚本 {}: {}", path.display(), e);
            return EXIT_ERROR;
        }
    };
    let script: Value = match serde_json::from_str(raw.trim_start_matches('\u{feff}')) {
        Ok(v) => v,
        Err(e) => {
            let _ = writeln!(err, "[selftest] 脚本不是合法 JSON: {}", e);
            return EXIT_ERROR;
        }
    };
    let (w, h) = size_of(&script);
    let Some(steps) = script.get("steps").and_then(Value::as_array) else {
        let _ = writeln!(err, "[selftest] 脚本缺少 steps 数组");
        return EXIT_ERROR;
    };

    let mut st = UiState::new();
    let mut failures: Vec<String> = Vec::new();
    let mut dump = String::new();
    for (i, step) in steps.iter().enumerate() {
        apply_step(&mut st, i, step, &mut failures);
        let rows = frame_text(&mut st, w, h);
        if rows.is_empty() {
            failures.push(format!("step {i}: 渲染失败（TestBackend 起不来）"));
        }
        dump.push_str(&format!("===== frame {i} ({w}x{h}) =====\n"));
        for row in &rows {
            dump.push_str(row.trim_end());
            dump.push('\n');
        }
        if let Some(expect) = step.get("expect").and_then(Value::as_array) {
            for want in expect.iter().filter_map(Value::as_str) {
                if !rows.iter().any(|r| r.contains(want)) && !row_scoped_ok(&rows, want) {
                    failures.push(format!("step {i}: 帧里找不到 {want:?}"));
                }
            }
        }
    }

    let dump_path = dump_path();
    if let Err(e) = std::fs::write(&dump_path, &dump) {
        let _ = writeln!(err, "[selftest] 帧 dump 写入失败: {}", e);
    }
    if failures.is_empty() {
        let _ = writeln!(
            out,
            "[selftest] 通过：{} 步 / {} 帧（dump: {}）",
            steps.len(),
            steps.len(),
            dump_path.display()
        );
        EXIT_OK
    } else {
        for f in &failures {
            let _ = writeln!(err, "[selftest] ✗ {}", f);
        }
        let _ = writeln!(
            err,
            "[selftest] 失败：{} 处（帧 dump: {}）",
            failures.len(),
            dump_path.display()
        );
        EXIT_ERROR
    }
}

/// 帧 dump 的位置（每次跑覆盖；临时目录，不污染仓库）
fn dump_path() -> PathBuf {
    std::env::temp_dir().join(format!("virlen-cli-selftest-{}.txt", std::process::id()))
}

fn size_of(script: &Value) -> (u16, u16) {
    let Some(arr) = script.get("size").and_then(Value::as_array) else {
        return DEFAULT_SIZE;
    };
    let w = arr.first().and_then(Value::as_u64).unwrap_or(100);
    let h = arr.get(1).and_then(Value::as_u64).unwrap_or(30);
    (
        u16::try_from(w).unwrap_or(DEFAULT_SIZE.0),
        u16::try_from(h).unwrap_or(DEFAULT_SIZE.1),
    )
}

/// 一步：`key` / `paste` / `event` 三者任选（同一份脚本里也能组合）
fn apply_step(st: &mut UiState, i: usize, step: &Value, failures: &mut Vec<String>) {
    if let Some(name) = step.get("key").and_then(Value::as_str) {
        match parse_key(name) {
            Some(k) => {
                st.apply_key(k);
            }
            None => failures.push(format!("step {i}: 未知键位 {name:?}")),
        }
    }
    if let Some(text) = step.get("paste").and_then(Value::as_str) {
        for ch in text.chars() {
            st.apply_key(if ch == '\n' {
                Key::Newline
            } else {
                Key::Char(ch)
            });
        }
    }
    if let Some(ev) = step.get("event") {
        match parse_event(ev) {
            Some(e) => st.apply(e),
            None => failures.push(format!("step {i}: 未知事件 {ev}")),
        }
    }
}

/// `row:3 xxx` = 只在第 3 行里找（钉「这块出现在第几行」）
fn row_scoped_ok(rows: &[String], want: &str) -> bool {
    let Some(rest) = want.strip_prefix("row:") else {
        return false;
    };
    let Some((n, needle)) = rest.split_once(' ') else {
        return false;
    };
    let Ok(idx) = n.parse::<usize>() else {
        return false;
    };
    rows.get(idx).is_some_and(|r| r.contains(needle))
}

/// 键位名 → `Key`（与 `<数据根>/cli-keybinds.json`、`F1` 浮层同一张名字表；
/// 实现在 `keybinds::parse_key_name`，这里只是给脚本用的 `Option` 壳）
pub(crate) fn parse_key(name: &str) -> Option<Key> {
    crate::tui::keybinds::parse_key_name(name).ok()
}

/// 事件对象 → `UiEvent`（只支持「不需要引擎」的几条：提示 / 错误 / 收尾 / 会话元信息 / 工具三帧）
pub(crate) fn parse_event(v: &Value) -> Option<UiEvent> {
    let kind = v.get("type").and_then(Value::as_str)?;
    Some(match kind {
        "notice" => UiEvent::Notice(v.get("text").and_then(Value::as_str)?.to_string()),
        "error" => UiEvent::Error(v.get("text").and_then(Value::as_str)?.to_string()),
        // 工具三帧：断言「工具块长相」必须能造出真行（否则只能靠单测，验不了整帧）
        "tool_start" => UiEvent::ToolStart {
            id: v
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("t")
                .to_string(),
            name: v.get("name").and_then(Value::as_str)?.to_string(),
            detail: v
                .get("detail")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        },
        "tool_output" => UiEvent::ToolOutput {
            chunk: v.get("chunk").and_then(Value::as_str)?.to_string(),
        },
        "tool_done" => UiEvent::ToolDone {
            ok: v.get("ok").and_then(Value::as_bool).unwrap_or(true),
            chars: v.get("chars").and_then(Value::as_u64).unwrap_or(0) as usize,
            preview: v
                .get("preview")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            body: v
                .get("body")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            ui: None,
            // 脚本不写 `ms` 就不显示耗时（与「引擎没给」同一条口径）
            ms: v.get("ms").and_then(Value::as_u64),
        },
        // 过程态两项（项目 A / B）：selftest 也要能断言 footer 上的那一行
        "tool_progress" => UiEvent::ToolProgress {
            name: v.get("name").and_then(Value::as_str)?.to_string(),
            chars: v.get("chars").and_then(Value::as_u64).unwrap_or(0),
        },
        "retrying" => UiEvent::Retrying {
            attempt: v.get("attempt").and_then(Value::as_u64).unwrap_or(1) as u32,
            max: v.get("max").and_then(Value::as_u64).unwrap_or(5) as u32,
            delay_ms: v.get("delayMs").and_then(Value::as_u64).unwrap_or(0),
            error: v
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        },
        "run_finished" => UiEvent::RunFinished {
            ok: v.get("ok").and_then(Value::as_bool).unwrap_or(true),
            error: v.get("text").and_then(Value::as_str).map(str::to_string),
            elapsed_ms: v.get("elapsed_ms").and_then(Value::as_i64).unwrap_or(0),
        },
        "session_changed" => UiEvent::SessionChanged {
            session_id: v
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("s")
                .to_string(),
            title: v
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("会话")
                .to_string(),
            model: v
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or("m")
                .to_string(),
            workspace: v
                .get("workspace")
                .and_then(Value::as_str)
                .unwrap_or("/w")
                .to_string(),
            messages: v.get("messages").and_then(Value::as_u64).unwrap_or(0) as usize,
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_names_cover_the_documented_set() {
        assert_eq!(parse_key("Enter"), Some(Key::Enter));
        assert_eq!(parse_key("ctrl+O"), Some(Key::ToggleToolBlock));
        assert_eq!(parse_key("char:你"), Some(Key::Char('你')));
        assert_eq!(parse_key("ctrl+shift+x"), None);
    }

    #[test]
    fn row_scoped_expectations_only_look_at_that_line() {
        let rows = vec!["第一行".to_string(), "第二行 ok".to_string()];
        assert!(row_scoped_ok(&rows, "row:1 第二行"));
        assert!(!row_scoped_ok(&rows, "row:1 第一行"));
        assert!(!row_scoped_ok(&rows, "row:9 第二行"));
        assert!(
            !row_scoped_ok(&rows, "第二行"),
            "没有 row: 前缀不算行内断言"
        );
    }

    #[test]
    fn events_parse_without_an_engine() {
        let e = parse_event(&serde_json::json!({ "type": "notice", "text": "hi" }));
        assert!(matches!(e, Some(UiEvent::Notice(t)) if t == "hi"));
        let e = parse_event(&serde_json::json!({
            "type": "run_finished", "ok": false, "elapsed_ms": 1200
        }));
        assert!(matches!(
            e,
            Some(UiEvent::RunFinished {
                ok: false,
                elapsed_ms: 1200,
                ..
            })
        ));
        // 工具三帧：缺省字段要能兜住（脚本里只写关心的那几个）
        let e = parse_event(&serde_json::json!({
            "type": "tool_start", "name": "read_file"
        }));
        assert!(matches!(e, Some(UiEvent::ToolStart { detail, .. }) if detail.is_empty()));
        let e = parse_event(&serde_json::json!({
            "type": "tool_done", "preview": "ok"
        }));
        assert!(matches!(
            e,
            Some(UiEvent::ToolDone {
                ok: true,
                chars: 0,
                ..
            })
        ));
        assert!(parse_event(&serde_json::json!({ "type": "nope" })).is_none());
    }

    /// 端到端：一份最小脚本能跑通并写出帧 dump
    #[test]
    fn script_runs_end_to_end() {
        let path = std::env::temp_dir().join(format!(
            "virlen-cli-selftest-script-{}.json",
            std::process::id()
        ));
        std::fs::write(
            &path,
            r#"{"size":[100,30],"steps":[
                {"event":{"type":"notice","text":"你好，世界"}},
                {"expect":["你好，世界"]},
                {"key":"ctrl+f"},
                {"expect":["⌕"]}
            ]}"#,
        )
        .expect("写测试脚本");
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(&path, &mut out, &mut err);
        let text = String::from_utf8_lossy(&out).to_string();
        assert_eq!(code, EXIT_OK, "err={}", String::from_utf8_lossy(&err));
        assert!(text.contains("通过"), "{text}");
        let dump = std::fs::read_to_string(dump_path()).unwrap_or_default();
        assert!(dump.contains("你好，世界"), "帧 dump 里要有内容");
        let _ = std::fs::remove_file(&path);
    }
}
