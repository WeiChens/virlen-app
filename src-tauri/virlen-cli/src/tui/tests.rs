use crate::tui::state::{LineKind, UiEvent};
use crate::{EXIT_ERROR, EXIT_OK};
use serde_json::json;
use std::sync::Arc;
use tokio::sync::mpsc;
use virlen_core::agent::bridge::AgentBridgeState;
use virlen_core::agent::event_sink::EventSink;
use virlen_core::agent::host::HostEnv;
use virlen_core::agent::types::{AgentEvent, Message, ToolUseContent};

use super::history::{history_lines, history_preview, resume_hint, HISTORY_PREVIEW};
use super::sink::{first_line, input_preview, text_of, UiEventSink};
use super::*;
use crate::config::{self, ConfigCmd};
use virlen_core::host::CliHost;

fn args(v: &[&'static str]) -> Vec<&'static str> {
    v.to_vec()
}

// ==================== T0 护栏：源码扫描（把「约定」变成可执行断言） ====================

/// `src/tui` 下所有 `.rs` 文件的绝对路径
fn tui_source_files() -> Vec<std::path::PathBuf> {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|e| e == "rs") {
                out.push(p);
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("tui");
    let mut out = Vec::new();
    walk(&root, &mut out);
    assert!(!out.is_empty(), "源码扫描没找到任何文件（路径变了就得同步改这个测试）");
    out
}

/// 去掉测试部分：从 `#[cfg(test)]` / `#![cfg(test)]` 那一行开始到文件尾都不算「产品代码」
fn production_head(src: &str) -> &str {
    let cut = ["#![cfg(test)]", "#[cfg(test)]"]
        .iter()
        .filter_map(|m| src.find(m))
        .min()
        .unwrap_or(src.len());
    &src[..cut]
}

/// 纪律 #2：事件语义只解释一次 —— `view/*` 不得自己解析 JSON
#[test]
fn view_does_not_parse_json() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("tui")
        .join("view");
    let mut offenders = Vec::new();
    for path in tui_source_files() {
        if !path.starts_with(&dir) || path.file_name().is_some_and(|n| n == "tests.rs") {
            continue;
        }
        let src = std::fs::read_to_string(&path).expect("读不到渲染层源码");
        let head = production_head(&src);
        for pat in ["serde_json", "uiData", "ui_data"] {
            if head.contains(pat) {
                offenders.push(format!("{}: {pat}", path.display()));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "渲染层不许解析 JSON（解析在 state；见技术方案 §3 纪律 #2）: {offenders:?}"
    );
}

/// 纪律 #4：`tui/` 非测试代码禁止 `unwrap()` / `expect(` / `panic!`（界面不能因为一个空值就崩）
#[test]
fn no_panic_paths_in_tui() {
    let mut offenders = Vec::new();
    for path in tui_source_files() {
        if path.file_name().is_some_and(|n| n == "tests.rs") {
            continue;
        }
        let src = std::fs::read_to_string(&path).expect("读不到 TUI 源码");
        let head = production_head(&src);
        for (i, line) in head.lines().enumerate() {
            for pat in ["unwrap()", "expect(", "panic!"] {
                if line.contains(pat) {
                    offenders.push(format!("{}:{}: {}", path.display(), i + 1, line.trim()));
                }
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "`tui/` 非测试代码出现 panic 路径（见技术方案 §3 纪律 #4）: {offenders:?}"
    );
}

/// T4b：`sink.rs` 里每一个事件分支都必须在 `sink/map.rs` 的表里登记
///
/// 只抓一个方向：**加了分支却不登记**。那个方向的后果最险 —— 事件会被 `note_unknown` 提前 return，
/// 界面上只留一条临时目录里的日志（表里登记了而 `sink` 没分支则只是落到 `_ => {}`，无害）。
#[test]
fn every_sink_branch_is_classified() {
    use crate::tui::sink::map::{classify, Class};
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("tui")
        .join("sink.rs");
    let src = std::fs::read_to_string(&path).expect("读不到 sink.rs");
    // 只看 `emit_agent_event` 的函数体（`emit_raw` 里是桥协议名，不属于事件类型表）
    let body = src
        .split("fn emit_agent_event")
        .nth(1)
        .expect("sink.rs 里找不到 emit_agent_event（改名了就同步改这个测试）");
    let body = body.split("fn emit_raw").next().expect("函数体分离失败");
    let mut names = Vec::new();
    for line in body.lines() {
        let t = line.trim();
        let Some(rest) = t.strip_prefix('"') else {
            continue;
        };
        let Some(end) = rest.find('"') else { continue };
        // `"evt" => ...`：只认分支形态，别把 payload 里的键名（`"patch"`）当事件名
        if rest[end + 1..].trim_start().starts_with("=>") {
            names.push(rest[..end].to_string());
        }
    }
    assert!(
        names.len() >= 5,
        "没扫到事件分支（写法变了就同步改这个测试）: {names:?}"
    );
    for n in names {
        assert_ne!(
            classify(&n),
            Class::Unknown,
            "sink.rs 有 `{n}` 分支但 tui/sink/map.rs 没登记（新增事件请补表）"
        );
    }
}

/// 项目 0（方向 2）：引擎会发的每一个事件都必须在这张表里有归宿。
///
/// 方向 1（上一用例）只看「`sink.rs` 有分支 → 登记」，它无法发现「引擎发了、两边都没提」——
/// `retrying` / `tool_progress` 就是这样静默丢掉的（落进 `Class::Unknown` → 只写一条
/// `%TEMP%\virlen-cli-tui.log`）。现在权威清单在引擎侧（`AGENT_EVENT_TYPES`），这里逐项对账。
#[test]
fn every_engine_event_is_classified() {
    use crate::tui::sink::map::{classify, Class};
    use virlen_core::agent::event_types::AGENT_EVENT_TYPES;
    assert!(
        AGENT_EVENT_TYPES.len() >= 10,
        "引擎清单可疑地短（{}），是不是被改了？",
        AGENT_EVENT_TYPES.len()
    );
    let unknown: Vec<_> = AGENT_EVENT_TYPES
        .iter()
        .filter(|n| classify(n) == Class::Unknown)
        .collect();
    assert!(
        unknown.is_empty(),
        "引擎会发这些事件，但 tui/sink/map.rs 没有归宿（Handled / Ignored / Fallback）: {unknown:?}"
    );
}

/// contract-v3：`Report` 类命令的文本**只有一份**（`tui/report.rs`）
///
/// 两种模式各自拼一份是「同一件事两个答案」的根源（`/usage` 的时间窗就曾各写一份）。
/// 这条扫描钉住：`plain.rs` / `app/` 的三个文件不得再直接调把这些文本拼出来的函数。
#[test]
fn report_text_has_a_single_source() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("tui");
    let mut offenders = Vec::new();
    for name in ["plain.rs", "app/mod.rs", "app/ops.rs", "app/commands.rs"] {
        let Ok(src) = std::fs::read_to_string(root.join(name)) else {
            offenders.push(format!("{name}: 读不到源码"));
            continue;
        };
        let head = production_head(&src);
        for pat in ["commands::help_text(", "status_text(&", "usage::report_for("] {
            if head.contains(pat) {
                offenders.push(format!("{name}: {pat}"));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "Report 类命令的文本只允许在 `tui/report.rs` 生成一次: {offenders:?}"
    );
}

/// T2 层禁：`app/ops.rs` 只做业务（不画界面、不碰状态机）；`app/mod.rs` 只做线程编排（不直接执行业务）
///
/// 把分层写成可执行断言：`ops.rs` 一旦 `use ratatui` 或持有 `UiState`，「换个渲染方式」就不再是
/// 局部改动；`mod.rs` 一旦出现业务符号（落库 / 压缩 / 请求组装），主循环又会开始长业务分支 ——
/// 那正是这次拆分要解决的。
///
/// 注意：`self.set_effort(..)` / `self.switch_model_to(..)` 这类**薄分派**在 `mod.rs` 里是允许的
/// （`handle` 的职责就是把 `Action` 转给 ops），所以只禁「直接调底层实现」。
#[test]
fn app_layers_do_not_leak() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("tui");
    let read = |name: &str| {
        std::fs::read_to_string(root.join(name)).unwrap_or_else(|e| panic!("{name}: 读不到源码（{e}）"))
    };

    let ops_src = read("app/ops.rs");
    let ops = production_head(&ops_src);
    for pat in ["ratatui::", "UiState"] {
        assert!(
            !ops.contains(pat),
            "`app/ops.rs` 不得出现 `{pat}`（业务层不画界面、不碰状态机）"
        );
    }

    let main_src = read("app/mod.rs");
    let main = production_head(&main_src);
    for pat in [
        "save_setting(",
        "apply_setting(",
        "compress_session(",
        "switch_model(&",
        "report::",
        "usage::",
    ] {
        assert!(
            !main.contains(pat),
            "`app/mod.rs` 不得出现 `{pat}`（业务实现在 ops.rs / 分派在 commands.rs）"
        );
    }
}

fn host(dir: &std::path::Path) -> Arc<dyn HostEnv> {
    Arc::new(CliHost::new(vec![], dir.to_path_buf()))
}

fn tmpdir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("virlen_cli_chat_{}_{}", tag, uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// 往库里写一份可用的 Provider 配置（否则 `chat` 在装配期就报错退出）
async fn seed_provider(h: &Arc<dyn HostEnv>) {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let provider = json!([{
        "id": "p1", "name": "本地", "type": "openai", "apiKey": "k",
        "baseUrl": "http://127.0.0.1:1/v1", "models": ["m1"], "enabled": true
    }]);
    assert_eq!(
        config::run(
            h.as_ref(),
            ConfigCmd::Set {
                key: "providers".into(),
                value: provider
            },
            &mut out,
            &mut err
        )
        .await,
        EXIT_OK
    );
    let mut out = Vec::new();
    let mut err = Vec::new();
    assert_eq!(
        config::run(
            h.as_ref(),
            ConfigCmd::Set {
                key: "defaultSelectModel".into(),
                value: json!({ "providerConfigId": "p1", "modelId": "m1" })
            },
            &mut out,
            &mut err
        )
        .await,
        EXIT_OK
    );
}

// ==================== 参数解析 ====================

#[test]
fn parse_defaults_to_new_session() {
    assert_eq!(parse(args(&[])), Ok(ChatCmd::Chat(ChatOptions::default())));
    assert_eq!(
        parse(args(&[
            "--session",
            "s1",
            "--workspace",
            "E:/w",
            "--no-tui"
        ])),
        Ok(ChatCmd::Chat(ChatOptions {
            session_id: Some("s1".into()),
            workspace: Some("E:/w".into()),
            no_tui: true,
            ..Default::default()
        }))
    );
    assert_eq!(parse(args(&["-h"])), Ok(ChatCmd::Help));
}

/// 与 `run` 对齐的三个选项：`--provider` / `--model` / `--no-tools`
#[test]
fn parse_accepts_provider_model_and_no_tools() {
    assert_eq!(
        parse(args(&["--provider", "p1", "--model", "m2", "--no-tools"])),
        Ok(ChatCmd::Chat(ChatOptions {
            provider_id: Some("p1".into()),
            model_id: Some("m2".into()),
            no_tools: true,
            ..Default::default()
        }))
    );
    // 缺取值 / 空取值都要报错（不静默当默认）
    assert!(parse(args(&["--model"])).is_err());
    assert!(parse(args(&["--provider", ""])).is_err());
    assert!(parse(args(&["--no-tools=1"])).is_err(), "只认开关形式");
}

#[test]
fn parse_rejects_bad_usage() {
    assert!(parse(args(&["--nope"])).is_err(), "未知选项");
    assert!(parse(args(&["--session"])).is_err(), "缺取值");
    assert!(parse(args(&["--session", ""])).is_err(), "空取值");
    // `chat` 不接受位置参数：一次性提问走 `run`，否则用户会以为 `chat 你好` 是一次性调用
    let e = parse(args(&["你好"])).unwrap_err();
    assert!(e.contains("run"), "应引导到 run: {e}");
}

/// 写一份带**两个**模型的 Provider 配置（`/model` 切换需要候选清单里有第二个）
async fn seed_provider_two_models(h: &Arc<dyn HostEnv>) {
    let provider = json!([{
        "id": "p1", "name": "本地", "type": "openai", "apiKey": "k",
        "baseUrl": "http://127.0.0.1:1/v1", "models": ["m1", "m2"], "enabled": true
    }]);
    let mut out = Vec::new();
    let mut err = Vec::new();
    assert_eq!(
        config::run(
            h.as_ref(),
            ConfigCmd::Set {
                key: "providers".into(),
                value: provider
            },
            &mut out,
            &mut err
        )
        .await,
        EXIT_OK
    );
}

/// `/model`：不带参数列清单；带参数切换并**落库**（否则下次 `--session` 续跑还是旧模型）
#[tokio::test]
async fn plain_mode_model_command_lists_and_switches() {
    let dir = tmpdir("model");
    let h = host(&dir);
    seed_provider_two_models(&h).await;

    // ① 列清单
    let mut out: Vec<u8> = Vec::new();
    let mut err: Vec<u8> = Vec::new();
    let mut cursor = std::io::Cursor::new(b"/model\n/exit\n".to_vec());
    let mut input = Input::Buf(&mut cursor);
    assert_eq!(
        run_with(
            &h,
            ChatCmd::Chat(ChatOptions {
                no_tui: true,
                ..Default::default()
            }),
            &mut out,
            &mut err,
            &mut input
        )
        .await,
        EXIT_OK
    );
    let text = String::from_utf8_lossy(&out).to_string();
    assert!(text.contains("当前模型: m1"), "{text}");
    assert!(text.contains("可用模型"), "{text}");
    assert!(text.contains("m2"), "候选清单要含第二个模型: {text}");

    // ② 切到 m2：回显 + 落库
    let mut out: Vec<u8> = Vec::new();
    let mut err: Vec<u8> = Vec::new();
    let mut cursor = std::io::Cursor::new(b"/model m2\n/exit\n".to_vec());
    let mut input = Input::Buf(&mut cursor);
    assert_eq!(
        run_with(
            &h,
            ChatCmd::Chat(ChatOptions {
                no_tui: true,
                ..Default::default()
            }),
            &mut out,
            &mut err,
            &mut input
        )
        .await,
        EXIT_OK
    );
    assert!(
        String::from_utf8_lossy(&out).contains("模型已切换: m1 → m2"),
        "out={}",
        String::from_utf8_lossy(&out)
    );
    let db = virlen_core::session_db::open_session_db(h.as_ref(), &|fut| {
        tokio::spawn(fut);
    })
    .unwrap();
    let sessions = db.repo.list_sessions().await.unwrap();
    assert_eq!(sessions[0].model_id, "m2", "新模型必须落库");

    // ③ 不在 Provider 的 models 里 → 报错且**不改**会话（绝不静默换一个）
    let mut out: Vec<u8> = Vec::new();
    let mut err: Vec<u8> = Vec::new();
    let mut cursor = std::io::Cursor::new(b"/model nope\n/exit\n".to_vec());
    let mut input = Input::Buf(&mut cursor);
    assert_eq!(
        run_with(
            &h,
            ChatCmd::Chat(ChatOptions {
                no_tui: true,
                ..Default::default()
            }),
            &mut out,
            &mut err,
            &mut input
        )
        .await,
        EXIT_OK
    );
    let e = String::from_utf8_lossy(&err).to_string();
    assert!(e.contains("未配置模型"), "要指出模型没配: {e}");
    assert!(e.contains("m1") && e.contains("m2"), "要给出可选清单: {e}");
    assert!(
        !db.repo
            .list_sessions()
            .await
            .unwrap()
            .iter()
            .any(|s| s.model_id == "nope"),
        "失败的切换不得落库"
    );

    std::fs::remove_dir_all(&dir).ok();
}

// ==================== 顺序输出模式（可测的那条路径） ====================

#[tokio::test]
async fn help_prints_usage_and_does_not_touch_database() {
    let dir = tmpdir("help");
    let h = host(&dir);
    let mut out: Vec<u8> = Vec::new();
    let mut err: Vec<u8> = Vec::new();
    let mut input = Input::Buf(&mut std::io::Cursor::new(Vec::new()));
    let code = run_with(&h, ChatCmd::Help, &mut out, &mut err, &mut input).await;
    assert_eq!(code, EXIT_OK);
    assert!(String::from_utf8_lossy(&out).contains("用法:"));
    assert!(!dir.join("virlen.db").exists(), "help 不得建库");
    std::fs::remove_dir_all(&dir).ok();
}

/// 没配 Provider → 装配期失败、退出码 1、不进入界面（与 `run` 同一条判定）
#[tokio::test]
async fn missing_provider_fails_at_startup() {
    let dir = tmpdir("noprov");
    let h = host(&dir);
    let mut out: Vec<u8> = Vec::new();
    let mut err: Vec<u8> = Vec::new();
    let mut input = Input::Buf(&mut std::io::Cursor::new(Vec::new()));
    let code = run_with(
        &h,
        ChatCmd::Chat(ChatOptions {
            no_tui: true,
            ..Default::default()
        }),
        &mut out,
        &mut err,
        &mut input,
    )
    .await;
    assert_eq!(code, EXIT_ERROR);
    assert!(String::from_utf8_lossy(&err).contains("Provider"));
    std::fs::remove_dir_all(&dir).ok();
}

/// `/new` 之后是**另一条**会话，且工作目录被重算（切会话的唯一入口）
#[tokio::test]
async fn plain_mode_new_session_switches() {
    let dir = tmpdir("new");
    let h = host(&dir);
    seed_provider(&h).await;

    let mut out: Vec<u8> = Vec::new();
    let mut err: Vec<u8> = Vec::new();
    let mut cursor = std::io::Cursor::new(b"/new\n/exit\n".to_vec());
    let mut input = Input::Buf(&mut cursor);
    let code = run_with(
        &h,
        ChatCmd::Chat(ChatOptions {
            no_tui: true,
            ..Default::default()
        }),
        &mut out,
        &mut err,
        &mut input,
    )
    .await;
    assert_eq!(code, EXIT_OK);
    assert!(String::from_utf8_lossy(&err).contains("已新建会话"));
    std::fs::remove_dir_all(&dir).ok();
}

/// `/sessions`：清单里带**完整 id**；`/sessions <id>` 切过去（与 `/new` 同一条 `activate` 链）
#[tokio::test]
async fn plain_mode_sessions_lists_and_switches() {
    let dir = tmpdir("sessions");
    let h = host(&dir);
    seed_provider(&h).await;

    // 库里先放一条旧会话（模拟「以前用桌面端/run 聊过」）—— 用 JSON 构造，免得手写十几个字段
    let db = virlen_core::session_db::open_session_db(h.as_ref(), &|fut| {
        tokio::spawn(fut);
    })
    .unwrap();
    let old: virlen_core::agent::types::Session = serde_json::from_value(json!({
        "id": "s-old-0001",
        "title": "旧的对话",
        "providerConfigId": "p1",
        "modelId": "m1",
        "systemPrompt": "",
        "params": { "temperature": 0.7, "topP": 1.0, "maxTokens": 1024, "stream": true },
        "createdAt": 1,
        "updatedAt": 2,
        "pinned": false
    }))
    .unwrap();
    db.repo.upsert_session(&old).await.unwrap();

    // ① 不带参数：打印清单（id 要能直接复制去 `/sessions <id>`）
    let mut out: Vec<u8> = Vec::new();
    let mut err: Vec<u8> = Vec::new();
    let mut cursor = std::io::Cursor::new(b"/sessions\n/exit\n".to_vec());
    let mut input = Input::Buf(&mut cursor);
    assert_eq!(
        run_with(
            &h,
            ChatCmd::Chat(ChatOptions {
                no_tui: true,
                ..Default::default()
            }),
            &mut out,
            &mut err,
            &mut input
        )
        .await,
        EXIT_OK
    );
    let text = String::from_utf8_lossy(&out).to_string();
    assert!(text.contains("s-old-0001"), "清单要带完整 id: {text}");
    assert!(text.contains("旧的对话"), "清单要带标题: {text}");
    assert!(text.contains("/sessions <会话id>"), "要给切换写法: {text}");

    // ② 带 id：切过去
    let mut out: Vec<u8> = Vec::new();
    let mut err: Vec<u8> = Vec::new();
    let mut cursor = std::io::Cursor::new(b"/sessions s-old-0001\n/exit\n".to_vec());
    let mut input = Input::Buf(&mut cursor);
    assert_eq!(
        run_with(
            &h,
            ChatCmd::Chat(ChatOptions {
                no_tui: true,
                ..Default::default()
            }),
            &mut out,
            &mut err,
            &mut input
        )
        .await,
        EXIT_OK
    );
    assert!(
        String::from_utf8_lossy(&err).contains("已切换到会话 s-old-0001"),
        "err={}",
        String::from_utf8_lossy(&err)
    );

    // ③ 不存在的 id：报错且**不退出**（下一条 /exit 仍然有效）
    let mut out: Vec<u8> = Vec::new();
    let mut err: Vec<u8> = Vec::new();
    let mut cursor = std::io::Cursor::new(b"/sessions nope\n/exit\n".to_vec());
    let mut input = Input::Buf(&mut cursor);
    assert_eq!(
        run_with(
            &h,
            ChatCmd::Chat(ChatOptions {
                no_tui: true,
                ..Default::default()
            }),
            &mut out,
            &mut err,
            &mut input
        )
        .await,
        EXIT_OK
    );
    assert!(
        String::from_utf8_lossy(&err).contains("切换会话失败"),
        "err={}",
        String::from_utf8_lossy(&err)
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// 未知斜杠命令：给可读反馈，绝不当作提问发给模型
#[tokio::test]
async fn plain_mode_reports_unknown_slash() {
    let dir = tmpdir("unknown");
    let h = host(&dir);
    seed_provider(&h).await;
    let mut out: Vec<u8> = Vec::new();
    let mut err: Vec<u8> = Vec::new();
    let mut cursor = std::io::Cursor::new(b"/nope\n/exit\n".to_vec());
    let mut input = Input::Buf(&mut cursor);
    let code = run_with(
        &h,
        ChatCmd::Chat(ChatOptions {
            no_tui: true,
            ..Default::default()
        }),
        &mut out,
        &mut err,
        &mut input,
    )
    .await;
    assert_eq!(code, EXIT_OK);
    assert!(String::from_utf8_lossy(&err).contains("未知命令"));
    // 顺序输出模式下每条输入前会打 `> ` 提示符；实质要求是**没有正文/没有把命令发给模型**
    let o = String::from_utf8_lossy(&out);
    assert!(
        o.chars().all(|c| c == '>' || c == ' ' || c == '\n'),
        "不该有正文: {o:?}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// EOF（管道读完）也要正常退出，不能挂住
#[tokio::test]
async fn plain_mode_exits_on_eof() {
    let dir = tmpdir("eof");
    let h = host(&dir);
    seed_provider(&h).await;
    let mut out: Vec<u8> = Vec::new();
    let mut err: Vec<u8> = Vec::new();
    let mut cursor = std::io::Cursor::new(Vec::new());
    let mut input = Input::Buf(&mut cursor);
    assert_eq!(
        run_with(
            &h,
            ChatCmd::Chat(ChatOptions {
                no_tui: true,
                ..Default::default()
            }),
            &mut out,
            &mut err,
            &mut input
        )
        .await,
        EXIT_OK
    );
    std::fs::remove_dir_all(&dir).ok();
}

// ==================== 续连（历史预览 / 退出提示） ====================

fn msg(role: &str, content: &str) -> Message {
    Message {
        id: uuid::Uuid::new_v4().to_string(),
        role: role.to_string(),
        content: json!(content),
        timestamp: 0,
        ..Default::default()
    }
}

/// 预览取**最近 5 条**（用户定案）：更早的消息不得出现，表头要写明「取了几 / 共几条」
#[test]
fn history_preview_keeps_only_the_last_five() {
    let msgs: Vec<Message> = (0..8)
        .map(|i| {
            msg(
                if i % 2 == 0 { "user" } else { "assistant" },
                &format!("第 {i} 条"),
            )
        })
        .collect();
    let lines = history_preview(&msgs, 8, HISTORY_PREVIEW);
    assert_eq!(lines.len(), 6, "1 行表头 + 5 条消息");
    assert_eq!(lines[0].kind, LineKind::Notice);
    assert!(
        lines[0].text.contains("最近 5 条 / 共 8 条"),
        "{}",
        lines[0].text
    );
    assert!(
        !lines[1].text.contains("第 2 条"),
        "更早的消息不该出现: {}",
        lines[1].text
    );
    // 第 3 条是奇数下标 → assistant（时序：user, assistant, user, …）
    assert!(lines[1].text.contains("[AI] 第 3 条"), "{}", lines[1].text);
    assert_eq!(lines[1].kind, LineKind::Assistant);
    assert_eq!(lines[2].kind, LineKind::User);
    assert!(lines[2].text.contains("[你] 第 4 条"), "{}", lines[2].text);
    assert!(
        lines[5].text.contains("第 7 条"),
        "最后一条必须是最新的: {}",
        lines[5].text
    );
}

/// 新会话（没有历史）不该打出空表头
#[test]
fn history_preview_is_empty_without_messages() {
    assert!(history_preview(&[], 0, HISTORY_PREVIEW).is_empty());
    assert!(history_preview(&[msg("user", "hi")], 1, 0).is_empty());
}

/// 会话总条数来自 `messages_total`（窗口可能只有其中一段）——表头不能拿窗口长度充数
#[test]
fn history_preview_reports_the_session_total() {
    let msgs = vec![msg("user", "hi")];
    let lines = history_preview(&msgs, 300, HISTORY_PREVIEW);
    assert!(
        lines[0].text.contains("最近 1 条 / 共 300 条"),
        "{}",
        lines[0].text
    );
}

/// TUI 用的那份：完整消息（不是一行摘要），按角色映射成实时消息的 kind
#[test]
fn history_lines_keep_the_whole_message() {
    let msgs = vec![
        msg("user", "第一行\n第二行"),
        msg("assistant", "回答正文"),
    ];
    let lines = history_lines(&msgs);
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(lines[0].kind, LineKind::User);
    assert_eq!(lines[0].text, "第一行\n第二行", "多行正文原样保留");
    assert_eq!(lines[1].kind, LineKind::Assistant);
    assert_eq!(lines[1].text, "回答正文");
}

/// 工具调用与工具结果：历史里也要看得出来（且历史里的工具行用「已完成」图标）
#[test]
fn history_lines_render_tool_calls_and_results() {
    let host = Message {
        id: "m1".into(),
        role: "assistant".into(),
        content: json!(""),
        tool_calls: Some(vec![ToolUseContent {
            type_: "tool_use".into(),
            id: "t1".into(),
            name: "execute_command".into(),
            input: json!({ "command": "cargo test" }),
        }]),
        timestamp: 0,
        ..Default::default()
    };
    let result = Message {
        id: "m2".into(),
        role: "tool".into(),
        content: json!("88 passed\n耗时 3s"),
        tool_call_id: Some("t1".into()),
        timestamp: 1,
        ..Default::default()
    };
    let lines = history_lines(&[host, result]);
    assert_eq!(lines.len(), 2, "空正文不占行: {lines:?}");
    assert_eq!(lines[0].kind, LineKind::ToolOk);
    assert_eq!(lines[0].text, "execute_command");
    assert_eq!(lines[0].detail, "cargo test", "与实时工具行同一个入参预览");
    assert_eq!(lines[1].kind, LineKind::ToolOutput);
    assert_eq!(lines[1].text, "88 passed 耗时 3s", "结果只留一行");
    assert_eq!(lines[1].detail, "ok · 15 字符", "与实时结果行同一个摘要口径");
    // 口径（产品方案 §1.3）：历史里的工具块也要能展开 —— 否则切走再切回来按钮就没了
    assert!(lines[1].has_body(), "历史工具结果要带全文");
    assert!(lines[1].body.contains("耗时 3s"), "{}", lines[1].body);
}

/// `edit_file` 的历史结果：差异块从 `uiData` 解（与实时事件同一个解析器），
/// 统计写在调用行上、块挂在结果行上 —— 切走再回来仍能展开看 diff
#[test]
fn history_lines_keep_the_diff_blocks() {
    let host = Message {
        id: "m1".into(),
        role: "assistant".into(),
        content: json!(""),
        tool_calls: Some(vec![ToolUseContent {
            type_: "tool_use".into(),
            id: "t1".into(),
            name: "edit_file".into(),
            input: json!({ "path": "src/foo.rs" }),
        }]),
        timestamp: 0,
        ..Default::default()
    };
    let result = Message {
        id: "m2".into(),
        role: "tool".into(),
        content: json!("File edited: src/foo.rs"),
        tool_call_id: Some("t1".into()),
        ui_data: Some(json!({
            "fullPath": "src/foo.rs",
            "edits": [{ "oldStartLine": 5, "oldString": "a", "newString": "b\nc" }]
        })),
        timestamp: 1,
        ..Default::default()
    };
    let lines = history_lines(&[host, result]);
    assert_eq!(lines[0].kind, LineKind::ToolOk);
    assert!(
        lines[0].detail.contains("1 处 · +2/-1"),
        "统计在调用行: {}",
        lines[0].detail
    );
    assert_eq!(lines[1].blocks.len(), 1, "结果行挂着差异块");
}

/// 思考：历史里也要有那一行（否则「刚跑完」与「重开会话」长得不一样）
#[test]
fn history_lines_include_the_thinking_block() {
    let m = Message {
        id: "m1".into(),
        role: "assistant".into(),
        content: json!("答案"),
        reasoning_content: Some("想过很久".into()),
        timestamp: 0,
        ..Default::default()
    };
    let lines = history_lines(&[m]);
    assert_eq!(lines[0].kind, LineKind::Thinking, "思考在正文之前");
    assert_eq!(lines[0].body, "想过很久");
    assert_eq!(lines[1].kind, LineKind::Assistant);
}

/// 压缩摘要是个特殊消息：要标明「这是摘要」而不是当成用户说的话
#[test]
fn history_lines_mark_the_summary() {
    let lines = history_lines(&[msg("summary", "前面聊了 tui 布局")]);
    assert_eq!(lines[0].kind, LineKind::Notice);
    assert!(lines[0].text.contains("上下文摘要"), "{}", lines[0].text);
    assert!(lines[0].text.contains("前面聊了 tui 布局"));
}

/// 正文为空但带工具调用的助手消息（引擎真会落这种）不能渲染成光秃秃的 `[AI]`
#[test]
fn history_preview_falls_back_to_tool_calls() {
    let m = Message {
        id: "m1".into(),
        role: "assistant".into(),
        content: json!(""),
        tool_calls: Some(vec![ToolUseContent {
            type_: "tool_use".into(),
            id: "t1".into(),
            name: "user_choice".into(),
            input: json!({}),
        }]),
        timestamp: 0,
        ..Default::default()
    };
    let lines = history_preview(&[m], 1, HISTORY_PREVIEW);
    assert!(
        lines[1].text.contains("调用工具 user_choice"),
        "{}",
        lines[1].text
    );
}

/// 退出提示：会话 id 必须**完整**（状态行里只显示前 8 位，不足以续连）
#[test]
fn resume_hint_carries_the_full_id_and_a_copyable_command() {
    let h = resume_hint("0123456789abcdef");
    assert!(h.contains("会话 id: 0123456789abcdef"), "{h}");
    assert!(
        h.contains("virlen-cli chat --session 0123456789abcdef"),
        "{h}"
    );
}

// ==================== 事件映射（纯函数部分） ====================

#[test]
fn input_preview_prefers_meaningful_fields() {
    assert_eq!(
        input_preview(Some(&json!({ "command": "npm test", "timeout": 30 }))),
        "npm test"
    );
    assert_eq!(
        input_preview(Some(&json!({ "paths": ["C:/a/b.rs"] }))),
        "C:/a/b.rs"
    );
    assert_eq!(input_preview(Some(&json!({ "foo": "bar" }))), "bar");
    assert_eq!(input_preview(Some(&json!({ "n": 1 }))), "");
    assert_eq!(input_preview(None), "");
}

#[test]
fn text_of_handles_string_and_blocks() {
    assert_eq!(text_of(&json!("abc")), "abc");
    assert_eq!(
        text_of(&json!([{ "type": "text", "text": "a" }, { "type": "image_url" }])),
        "a"
    );
    assert_eq!(text_of(&json!(1)), "");
}

#[test]
fn first_line_flattens() {
    assert_eq!(first_line("a\n\nb  c", 100), "a b c");
    assert_eq!(first_line("abcdef", 3), "abc…");
}

/// sink → UI 的事件映射：流式帧**不**用 content（否则与 delta 重复）
#[test]
fn sink_maps_stream_frames_without_duplicating_content() {
    let (tx, mut rx) = mpsc::unbounded_channel::<UiEvent>();
    let sink = UiEventSink::new(tx, Arc::new(AgentBridgeState::default()));

    // 流式帧：正文走 `patch.contentDelta`（带 messageId）；同一帧里的全量 `content` 不送
    sink.emit_agent_event(
        "s1",
        &AgentEvent::new(
            "assistant_message_updated",
            json!({ "messageId": "m1", "patch": { "content": "你好", "contentDelta": "你好",
                "streaming": true } }),
        ),
    );
    // `stream_event` 带的是同一份 delta —— 必须忽略，否则正文双份
    sink.emit_agent_event(
        "s1",
        &AgentEvent::new("stream_event", json!({ "delta": "你好" })),
    );
    let mut got = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        got.push(ev);
    }
    assert_eq!(got.len(), 1, "同一份增量只应产出一个事件: {got:?}");
    assert!(matches!(
        got[0],
        UiEvent::TextDelta { ref message_id, ref delta }
            if message_id == "m1" && delta == "你好"
    ));

    // 收尾帧（streaming=false）：用全量内容纠正（带 messageId —— UI 靠它找回原块）
    sink.emit_agent_event(
        "s1",
        &AgentEvent::new(
            "assistant_message_updated",
            json!({ "messageId": "m1", "patch": { "content": "你好，世界", "streaming": false,
                "usage": { "promptTokens": 10, "completionTokens": 5, "totalTokens": 15 } } }),
        ),
    );
    let ev = rx.try_recv().unwrap();
    assert!(matches!(
        ev,
        UiEvent::AssistantContent { ref message_id, ref content }
            if message_id == "m1" && content == "你好，世界"
    ));
    // 用量：同一条消息重复上报不会重复计数
    sink.emit_agent_event(
        "s1",
        &AgentEvent::new(
            "assistant_message_updated",
            json!({ "messageId": "m1", "patch": { "content": "你好，世界", "streaming": false,
                "usage": { "totalTokens": 15 } } }),
        ),
    );
    sink.emit_agent_event(
        "s1",
        &AgentEvent::new(
            "assistant_message_updated",
            json!({ "messageId": "m2", "patch": { "content": "x", "streaming": false,
                "usage": { "totalTokens": 7 } } }),
        ),
    );
    let mut totals = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        if let UiEvent::Usage { total } = ev {
            totals.push(total);
        }
    }
    assert_eq!(totals, vec![15, 15, 22], "按 messageId 求和: {totals:?}");
}

#[test]
fn sink_maps_tool_frames() {
    let (tx, mut rx) = mpsc::unbounded_channel::<UiEvent>();
    let sink = UiEventSink::new(tx, Arc::new(AgentBridgeState::default()));
    sink.emit_agent_event(
        "s1",
        &AgentEvent::new(
            "tool_call",
            json!({ "type": "tool_use", "id": "tc1", "name": "execute_command",
                    "input": { "command": "npm test" } }),
        ),
    );
    let ev = rx.try_recv().unwrap();
    assert!(matches!(ev, UiEvent::ToolStart { ref name, ref detail, .. }
            if name == "execute_command" && detail == "npm test"));
    // 结束帧（带 result）不产出开始事件
    sink.emit_agent_event(
        "s1",
        &AgentEvent::new(
            "tool_call",
            json!({ "id": "tc1", "name": "x", "result": "ok" }),
        ),
    );
    assert!(rx.try_recv().is_err());

    sink.emit_agent_event(
        "s1",
        &AgentEvent::new(
            "tool_result_created",
            json!({ "message": { "content": "line1\nline2", "isError": true } }),
        ),
    );
    let ev = rx.try_recv().unwrap();
    assert!(
        matches!(ev, UiEvent::ToolDone { ok: false, chars: 11, ref preview, .. }
                     if preview == "line1 line2")
    );
}

/// 思考双事件（`reasoningDelta` / `reasoningContent`）都要送进 UI，且与正文**互不干扰**
///
/// 引擎在「快照被整体改写」时会在**流式帧**里改发全量 `reasoningContent`，所以两个字段都不能看
/// `streaming` 决定要不要读 —— 否则整段思考会静默丢掉。
#[test]
fn sink_maps_reasoning_without_touching_content() {
    let (tx, mut rx) = mpsc::unbounded_channel::<UiEvent>();
    let sink = UiEventSink::new(tx, Arc::new(AgentBridgeState::default()));
    sink.emit_agent_event(
        "s1",
        &AgentEvent::new(
            "assistant_message_updated",
            json!({ "messageId": "m1", "patch": {
                "streaming": true, "contentDelta": "正文", "reasoningDelta": "想一想" } }),
        ),
    );
    let first = rx.try_recv().unwrap();
    let second = rx.try_recv().unwrap();
    assert!(matches!(first, UiEvent::TextDelta { ref delta, .. } if delta == "正文"));
    assert!(matches!(second, UiEvent::ReasoningDelta { ref delta, .. } if delta == "想一想"));

    // 流式帧里的全量思考（快照被改写）也要读到
    sink.emit_agent_event(
        "s1",
        &AgentEvent::new(
            "assistant_message_updated",
            json!({ "messageId": "m1", "patch": {
                "streaming": true, "reasoningContent": "另起一段想法" } }),
        ),
    );
    let third = rx.try_recv().unwrap();
    assert!(
        matches!(third, UiEvent::ReasoningContent { ref content, .. } if content == "另起一段想法")
    );
}

/// 交互请求必须**只**送进 UI（不得同步读 stdin），且带 requestId
#[test]
fn sink_routes_interaction_to_ui() {
    let (tx, mut rx) = mpsc::unbounded_channel::<UiEvent>();
    let sink = UiEventSink::new(tx, Arc::new(AgentBridgeState::default()));
    sink.emit_raw(
        "agent:user-interaction-request",
        json!({ "requestId": "r1", "type": "confirm_command_native", "data": { "title": "t" } }),
    );
    let ev = rx.try_recv().unwrap();
    assert!(
        matches!(ev, UiEvent::Interaction { ref request_id, ref kind, .. }
            if request_id == "r1" && kind == "confirm_command_native")
    );
}

/// 实时输出带的是 toolCallId（没有 requestId）→ 当作「输出尾部」渲染，不当桥请求
#[test]
fn sink_treats_tool_output_as_live_output() {
    let (tx, mut rx) = mpsc::unbounded_channel::<UiEvent>();
    let sink = UiEventSink::new(tx, Arc::new(AgentBridgeState::default()));
    sink.emit_raw(
        "agent:tool-output",
        json!({ "sessionId": "s1", "toolCallId": "tc1", "stream": "stdout", "chunk": "hi\n" }),
    );
    let ev = rx.try_recv().unwrap();
    assert!(matches!(ev, UiEvent::ToolOutput { ref chunk } if chunk == "hi\n"));
}

/// 顺序模式的 `/usage` 与 `/copy`：一个只读账本（空账本也要给出可读结论），
/// 一个**不写剪贴板**（stdout 可能被重定向，OSC52 会把转义序列污染进输出）而是把可复制的文本打出来。
#[tokio::test]
async fn plain_mode_usage_and_copy_stay_readonly() {
    let dir = tmpdir("usage_copy");
    let h = host(&dir);
    seed_provider(&h).await;

    let mut out: Vec<u8> = Vec::new();
    let mut err: Vec<u8> = Vec::new();
    let mut cursor = std::io::Cursor::new(
        b"/usage\n/usage all\n/usage nope\n/copy id\n/copy\n/exit\n".to_vec(),
    );
    let mut input = Input::Buf(&mut cursor);
    assert_eq!(
        run_with(
            &h,
            ChatCmd::Chat(ChatOptions {
                no_tui: true,
                ..Default::default()
            }),
            &mut out,
            &mut err,
            &mut input
        )
        .await,
        EXIT_OK
    );
    let out = String::from_utf8_lossy(&out).to_string();
    let err = String::from_utf8_lossy(&err).to_string();
    assert!(out.contains("用量账本"), "{out}");
    // 空账本也要给结论（不能什么都不打）
    assert!(out.contains("没有匹配的流水"), "{out}");
    // `/copy id`：这个模式里唯一「退出就找不回来」的东西
    assert!(out.contains("会话 id: "), "{out}");
    // `/copy`：不得写 OSC52（重定向时会把转义序列写进文件）
    assert!(!out.contains("\u{1b}]52;"), "顺序模式不得写 OSC52: {out}");
    assert!(err.contains("不写剪贴板"), "{err}");
    // 认不出的范围必须有可读错误，而不是静默按默认跑
    assert!(err.contains("未知统计范围"), "{err}");
}

/// `/settings`：清单带键名与当前值；直写要落库（并立刻反映在清单里）；非法键 / 非法值给出可读错误
#[tokio::test]
async fn plain_mode_settings_lists_and_writes() {
    let dir = tmpdir("settings");
    let h = host(&dir);
    seed_provider(&h).await;

    let mut out: Vec<u8> = Vec::new();
    let mut err: Vec<u8> = Vec::new();
    let script = "/settings\n/settings sandboxMode off\n/settings\n/settings nope 1\n/settings sandboxMode 乱写\n/exit\n";
    let mut cursor = std::io::Cursor::new(script.as_bytes().to_vec());
    let mut input = Input::Buf(&mut cursor);
    assert_eq!(
        run_with(
            &h,
            ChatCmd::Chat(ChatOptions {
                no_tui: true,
                ..Default::default()
            }),
            &mut out,
            &mut err,
            &mut input
        )
        .await,
        EXIT_OK
    );
    let out = String::from_utf8_lossy(&out).to_string();
    let err = String::from_utf8_lossy(&err).to_string();

    // 清单：键名 + 当前值（没写过的标默认）+ 怎么写
    for key in [
        "contextWindowTokens",
        "sandboxMode",
        "maxToolRounds",
        "memoryNormalTopK",
        "allowEnvPrompt",
    ] {
        assert!(out.contains(key), "清单缺少 {key}: {out}");
    }
    assert!(out.contains("200k（默认）"), "{out}");
    // 写入回显（含生效时机）+ 第二次清单里已是新值
    assert!(out.contains("已写入 沙盒模式 = off 裸跑"), "{out}");
    assert!(out.contains("沙盒模式 = off 裸跑"), "{out}");
    // 非法键 / 非法值：都给可读错误且**不写入**
    assert!(err.contains("未知设置项") && err.contains("sandboxMode"), "{err}");
    assert!(err.contains("on / readonly / off"), "要列出取值域: {err}");

    // 真正落库（下次启动 / 桌面端读到的是新值）
    let db = virlen_core::session_db::open_session_db(h.as_ref(), &|fut| {
        tokio::spawn(fut);
    })
    .unwrap();
    let all = db.settings.get_all().await.unwrap();
    assert_eq!(all["sandboxMode"], json!("off"), "必须写进 app_settings");

    std::fs::remove_dir_all(&dir).ok();
}
