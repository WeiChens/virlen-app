//! 顺序输出模式 —— 纯文本顺序打印 + 行输入（管道 / CI / 排障，以及 TUI 的降级形态）。
//!
//! 它是两条路径里唯一被保证可用的那条（无 TTY 时自动走、终端连续失败时降级到），且复用 `run` 的
//! 渲染与交互应答 —— 这份「不能坏」的逻辑混在 TUI 线程编排里最难被审视。

use crate::run::{self, CliEventSink};
use crate::session_rt::{
    agents_from_settings, apply_setting, compress_session, context_line, current_agent,
    current_context_tokens, default_compress_mode, delete_session, effort_text, export_session,
    message_text, models_text, rename_session, report_line, set_effort, settings_text, switch_agent,
    switch_model, CompressError, ExportFormat, SessionRuntime, UNTITLED,
};
use crate::tui::commands::{
    AgentArg, BellArg, CompressArg, CopyArg, DeleteArg, EffortArg, ExportArg, ModelArg, SessionArg,
    SettingsArg, Slash, SlashRoute, ThinkArg, ThemeArg, WorkspaceArg,
};
use crate::tui::report;
use crate::tui::theme;
use crate::EXIT_OK;
use std::io::{IsTerminal, Write};
use std::sync::Arc;
use tokio::sync::mpsc;
use virlen_core::agent::bridge::AgentBridgeState;
use virlen_core::agent::engine::AgentEngine;
use virlen_core::agent::event_sink::EventSink;
use virlen_core::agent::host::HostEnv;
use virlen_core::agent::provider::DefaultProviderFactory;

use super::commands;
use super::history::{
    history_preview, resume_hint, session_summary, session_title, HISTORY_PREVIEW, SESSION_LIST_MAX,
};
use super::Input;
use virlen_core::agent::compress as agent_compress;
use virlen_core::agent::cancellation::CancellationToken;
use virlen_core::agent::workspace::{normalize_workspace, switch_session_workspace};

// ==================== 顺序输出模式 ====================

/// 顺序输出模式：纯文本顺序打印 + 行输入，是「管道 / CI / 排障」及降级的落地形态，复用 `run` 的
/// 渲染与交互应答（引擎事件 → 文本的逻辑只有一处）。
pub(crate) async fn run_plain(
    host: &Arc<dyn HostEnv>,
    mut rt: SessionRuntime,
    out: &mut dyn Write,
    err: &mut dyn Write,
    input: &mut Input<'_>,
    reason: Option<String>,
) -> i32 {
    if let Some(r) = reason {
        let _ = writeln!(err, "[chat] 使用顺序输出模式：{}", r);
    }
    let _ = writeln!(
        err,
        "[chat] session={} model={} workspace={}（/help 看命令，/exit 退出）",
        rt.session.id, rt.resources.model_id, rt.resources.workspace
    );
    // 续连（`--session`）时先把历史显示出来 —— 与 TUI 同一份格式化（`history_preview`），
    // 差别只在「这里直接打印，TUI 送去按角色上色」。
    print_history_preview(&rt, &mut *out);

    let interactive = std::io::stdin().is_terminal();
    let (tx, mut rx) = mpsc::unbounded_channel::<run::Rendered>();
    let bridge = Arc::new(AgentBridgeState::default());
    let sink: Arc<dyn EventSink> =
        Arc::new(CliEventSink::new(bridge.clone(), tx, false, interactive));
    let engine = AgentEngine::with_deps(
        bridge.clone(),
        sink.clone(),
        rt.db.repo.clone(),
        Arc::new(DefaultProviderFactory {
            bridge: bridge.clone(),
            sink: sink.clone(),
        }),
        host.clone(),
        rt.db.settings.clone(),
        rt.db.memory.clone(),
    );

    // `/delete` 的待确认时刻（产品 PK）：与 TUI 同一个 5s 手感（两段式在本模式同样成立）
    let mut delete_armed_ms: Option<i64> = None;

    loop {
        let _ = write!(out, "> ");
        let _ = out.flush();
        let mut line = String::new();
        if input.read_line(&mut line) == 0 {
            // EOF（管道读完 / Ctrl+Z）：与 /exit 同一条退出路径；补一个换行让提示符不粘行
            let _ = writeln!(err);
            break;
        }
        let text = line.trim().to_string();
        if text.is_empty() {
            continue;
        }
        // `/retry`（产品 PH）：把「上一条用户消息」原样再发一次 —— 之后与手敲回车走**同一条**
        // 回合链（不另写一份「重发」路径，否则回显 / 报错 / 标题生成会分叉）
        let mut text = text;
        let retried = matches!(commands::parse_slash(&text), Some(Slash::Retry));
        if retried {
            match last_user_prompt(&rt) {
                Some(t) => text = t,
                None => {
                    let _ = writeln!(err, "[chat] 没有可重发的消息");
                    continue;
                }
            }
        }
        // 重发的内容不再当命令解析（用户上一条可能恰好长得像 `/status`）
        let parsed = if retried {
            None
        } else {
            commands::parse_slash(&text)
        };
        match parsed {
            Some(Slash::Exit) => break,
            // Report 类（`/help` `/status` `/usage` / 未知命令）：文本与 TUI 共用 `tui::report`
            Some(cmd) if cmd.route() == SlashRoute::Report => {
                print_report(&mut *out, &mut *err, report::report_text(&rt, None, &cmd).await);
                continue;
            }
            // 压缩上下文（与 TUI 同一条执行链 `session_rt::compress_session`，只是没有面板）
            Some(Slash::Compress(arg)) => {
                let mode = match arg {
                    CompressArg::Mode(m) => Some(m),
                    // 顺序输出模式没有选择面板：用设置里的默认方式；
                    // 设置里也没配就**不猜**，直接告诉用户要写明
                    CompressArg::Ask => default_compress_mode(&rt.settings),
                    CompressArg::Invalid(name) => {
                        let _ = writeln!(err, "[chat] 未知压缩方式: {}（可用：ai / raw / prune）", name);
                        continue;
                    }
                };
                let Some(mode) = mode else {
                    let _ = writeln!(
                        err,
                        "[chat] 顺序输出模式没有选择面板，请指定方式：/compress ai 或 /compress raw 或 /compress prune"
                    );
                    continue;
                };
                // 顺序输出模式没有按键可接 → 一次性令牌（不会有人取消它，语义等价于以前）
                match compress_session(&mut rt, mode, &CancellationToken::new()).await {
                    Ok(report) => {
                        let window = agent_compress::window_tokens_from_settings(&rt.settings);
                        let _ = writeln!(out, "{}", report_line(&report, window));
                        let _ = out.flush();
                    }
                    Err(CompressError::Skipped(m)) => {
                        let _ = writeln!(err, "[chat] {}", m);
                    }
                    Err(e @ CompressError::Failed(_)) => {
                        let _ = writeln!(err, "[chat] 压缩失败: {}", e.message());
                    }
                }
                continue;
            }
            Some(Slash::New) => {
                match rt.activate(None).await {
                    Ok(()) => {
                        let _ = writeln!(err, "[chat] 已新建会话 {}", rt.session.id);
                    }
                    Err(e) => {
                        let _ = writeln!(err, "[chat] 新建会话失败: {}", e);
                    }
                }
                continue;
            }
            // 模型清单 / 切换（与 TUI 同一条实现 `session_rt::switch_model`）
            Some(Slash::Model(arg)) => {
                match arg {
                    ModelArg::List => {
                        let _ = writeln!(out, "{}", models_text(&rt));
                        let _ = out.flush();
                    }
                    ModelArg::Set(id) => {
                        // 命令行只给模型名 → 按当前 Provider 解释（跨供应商请用 TUI 面板）
                        let provider_id = rt.resources.provider.provider_id.clone();
                        let outcome = switch_model(&mut rt, &provider_id, &id).await;
                        match outcome {
                            Ok(msg) => {
                                let _ = writeln!(out, "{}", msg);
                                let _ = out.flush();
                            }
                            Err(e) => {
                                let _ = writeln!(err, "[chat] {}", e);
                            }
                        }
                    }
                }
                continue;
            }
            // 推理强度：清单 / 直接设（校验在 `session_rt::set_effort`，与面板同一条）
            Some(Slash::Effort(arg)) => {
                match arg {
                    EffortArg::List => {
                        let _ = writeln!(out, "{}", effort_text(&rt));
                        let _ = out.flush();
                    }
                    EffortArg::Default => match set_effort(&mut rt, None).await {
                        Ok(msg) => {
                            let _ = writeln!(out, "{}", msg);
                            let _ = out.flush();
                        }
                        Err(e) => {
                            let _ = writeln!(err, "[chat] {}", e);
                        }
                    },
                    EffortArg::Set(v) => match set_effort(&mut rt, Some(v)).await {
                        Ok(msg) => {
                            let _ = writeln!(out, "{}", msg);
                            let _ = out.flush();
                        }
                        Err(e) => {
                            let _ = writeln!(err, "[chat] {}", e);
                        }
                    },
                }
                continue;
            }
            // `/copy` 靠 OSC52 写终端，而顺序输出模式的 stdout 可能被重定向 → 不写剪贴板，
            // 只把能直接复制的文本打出来（会话 id 是这个模式里唯一“拿不到就只能退出”的东西）。
            Some(Slash::Copy(arg)) => {
                let _ = match arg {
                    CopyArg::Id => writeln!(out, "会话 id: {}", rt.session.id),
                    _ => writeln!(
                        err,
                        "[chat] 顺序输出模式不写剪贴板（stdout 可能被重定向）；正文已经打在上面，直接选中复制即可"
                    ),
                };
                let _ = out.flush();
                continue;
            }
            // 设置：没有面板 → 打清单；直写与 TUI 走**同一条** `apply_setting`（校验 / 生效时机一份）
            Some(Slash::Settings(arg)) => {
                let _ = match arg {
                    SettingsArg::List => {
                        writeln!(out, "{}", settings_text(&rt.settings))
                    }
                    SettingsArg::Set { key, value } => {
                        match apply_setting(&mut rt, &key, &value).await {
                            Ok(msg) => writeln!(out, "{}", msg),
                            Err(e) => writeln!(err, "[chat] {}", e),
                        }
                    }
                    SettingsArg::MissingValue(key) => writeln!(
                        err,
                        "[chat] 用法: /settings {} <值>（不带参数则打印清单）",
                        key
                    ),
                };
                let _ = out.flush();
                continue;
            }
            // `/find`：顺序输出模式没有滚动区（输出已经打在终端里，| 重定向后就归 grep 了）
            Some(Slash::Find(q)) => {
                let _ = writeln!(
                    err,
                    "[chat] 顺序输出模式没有搜索行；已打印的正文请用终端自己向后找（或 grep）{}",
                    if q.is_empty() {
                        String::new()
                    } else {
                        format!("，关键字：{}", q)
                    }
                );
                continue;
            }
            // `/think on|off`：顺序输出模式本来就不打思考（只打正文，见 `run/render.rs`）
            Some(Slash::Thinking(arg)) => {
                let _ = writeln!(
                    err,
                    "[chat] 顺序输出模式不打印思考过程（{}）",
                    match arg {
                        ThinkArg::Show => "本模式下该开关无效果",
                        ThinkArg::Hide => "等同于默认行为",
                    }
                );
                continue;
            }
            // `/bell`（产品 PJ）：标题与铃声都是 TUI 的东西，这里只说明
            Some(Slash::Bell(arg)) => {
                let _ = writeln!(
                    err,
                    "[chat] 提示音只在 TUI 里生效（{}）",
                    match arg {
                        BellArg::Show => "本模式不响铃",
                        BellArg::On | BellArg::Off => "本模式没有窗口标题与铃声",
                    }
                );
                continue;
            }
            // 排队面板（产品 PG）：顺序模式不排队（一句一回），只需要说清楚
            Some(Slash::Queue) => {
                let _ = writeln!(
                    err,
                    "[chat] 顺序输出模式不排队（一句一回），没有可取消的排队项"
                );
                continue;
            }
            // `/retry` 已在上面的 match 之前转成「重发那句话」；`/edit` 在无输入框的模式里没有归宿
            Some(Slash::Retry) => continue,
            Some(Slash::Edit) => {
                let _ = writeln!(
                    err,
                    "[chat] 顺序输出模式没有输入框：直接重新输入那句即可（想重发上一条用 /retry）"
                );
                continue;
            }
            // `/theme`（产品 PI）：顺序输出模式不打配色 —— 只报当前值 / 换完后说一句「本模式看不到」
            Some(Slash::Theme(arg)) => {
                let _ = match arg {
                    ThemeArg::List => writeln!(
                        out,
                        "主题: {}\n可用: {}（顺序输出模式不画配色）",
                        theme::current_theme_name(),
                        theme::theme_names().join(" / ")
                    ),
                    ThemeArg::Set(name) => match theme::set_theme(&name) {
                        Ok(c) => writeln!(
                            out,
                            "→ 主题: {}（顺序输出模式不画配色；下次进 TUI 生效）",
                            c
                        ),
                        Err(e) => writeln!(err, "[chat] {}", e),
                    },
                };
                let _ = out.flush();
                continue;
            }
            // 会话管理（产品 PK）：改名 / 导出 / 删除 —— 都是纯文本输出，本模式完整可用
            Some(Slash::Rename(title)) => {
                if title.trim().is_empty() {
                    let _ = writeln!(err, "[chat] 用法: /rename <新标题>");
                } else {
                    match rename_session(&mut rt, &title).await {
                        Ok(msg) => {
                            let _ = writeln!(out, "{}", msg);
                        }
                        Err(e) => {
                            let _ = writeln!(err, "[chat] {}", e);
                        }
                    }
                }
                let _ = out.flush();
                continue;
            }
            Some(Slash::Export(arg)) => {
                let (format, path) = match arg {
                    ExportArg::Default => (ExportFormat::Markdown, None),
                    ExportArg::Format(f) => (f, None),
                    ExportArg::Path { format, path } => (format, Some(path)),
                };
                match export_session(&rt, format, path.as_deref()).await {
                    Ok(msg) => {
                        let _ = writeln!(out, "{}", msg);
                    }
                    Err(e) => {
                        let _ = writeln!(err, "[chat] {}", e);
                    }
                }
                let _ = out.flush();
                continue;
            }
            Some(Slash::Delete(arg)) => {
                // 两段式：第一次上膛，5s 内再来一次（或直接 `/delete confirm`）才真删
                let fresh = delete_armed_ms
                    .is_some_and(|t| virlen_core::telemetry::now_ms() - t <= 5000);
                let confirmed = matches!(arg, DeleteArg::Confirm)
                    || (matches!(arg, DeleteArg::Ask) && fresh);
                if !confirmed {
                    delete_armed_ms = Some(virlen_core::telemetry::now_ms());
                    let _ = writeln!(
                        err,
                        "[chat] ⚠ 这会删除当前会话及其全部消息（不可恢复）。5 秒内再输一次 /delete，或输 /delete confirm 确认"
                    );
                    continue;
                }
                delete_armed_ms = None;
                match delete_session(&rt, &rt.session.id).await {
                    Ok(()) => match rt.activate(None).await {
                        Ok(()) => {
                            let _ = writeln!(out, "→ 会话已删除（已新建空会话 {}）", rt.session.id);
                            print_history_preview(&rt, &mut *out);
                        }
                        Err(e) => {
                            let _ = writeln!(err, "[chat] 会话已删除，但新建会话失败: {}", e);
                        }
                    },
                    Err(e) => {
                        let _ = writeln!(err, "[chat] {}", e);
                    }
                }
                let _ = out.flush();
                continue;
            }
            // Agent 清单 / 切换（与 TUI 同一条 `session_rt::agents::switch_agent`）
            Some(Slash::Agent(arg)) => {
                match arg {
                    AgentArg::Pick => print_agent_list(&rt, &mut *out),
                    AgentArg::Set(id) => match switch_agent(&mut rt, &id).await {
                        Ok(msg) => {
                            let _ = writeln!(out, "[chat] {}", msg);
                            let _ = out.flush();
                        }
                        Err(e) => {
                            let _ = writeln!(err, "[chat] {}", e);
                        }
                    },
                }
                continue;
            }
            // 工作目录（`/cd`）：与 TUI 同一条 core 实现（校验 / 提示词同步 / 落库）
            Some(Slash::Cd(arg)) => {
                let base = std::path::PathBuf::from(&rt.resources.workspace);
                match arg {
                    WorkspaceArg::Show => {
                        let _ = writeln!(out, "工作目录: {}", rt.resources.workspace);
                        if let Some(p) = rt.pending_workspace.as_deref() {
                            let _ = writeln!(out, "下一条新建会话: {}", p);
                        }
                        let _ = out.flush();
                    }
                    WorkspaceArg::NextSession(path) => {
                        if path.trim().is_empty() {
                            let _ = writeln!(err, "[chat] 用法: /cd -n <目录>");
                        } else {
                            match normalize_workspace(&path, &base) {
                                Ok(dir) => {
                                    rt.pending_workspace = Some(dir.clone());
                                    let _ = writeln!(err, "[chat] 下一条新建会话将使用目录: {}", dir);
                                }
                                Err(e) => {
                                    let _ = writeln!(err, "[chat] {}", e);
                                }
                            }
                        }
                    }
                    WorkspaceArg::Set(path) => {
                        let agent = current_agent(&rt);
                        match switch_session_workspace(
                            rt.db.repo.as_ref(),
                            &mut rt.session,
                            &path,
                            &base,
                        )
                        .await
                        {
                            Ok(sw) if !sw.changed() => {
                                let _ = writeln!(err, "[chat] 已在该目录: {}", sw.to);
                            }
                            Ok(sw) => {
                                rt.resources.workspace = sw.to.clone();
                                rt.resources.security.workspace = sw.to.clone();
                                rt.workspace_inferred = false;
                                rt.resources.rebuild_system_prompt(agent.as_ref());
                                let _ = writeln!(
                                    out,
                                    "[chat] 工作目录已切换: {}（安全策略与系统提示词已重建）",
                                    sw.to
                                );
                                let _ = out.flush();
                            }
                            Err(e) => {
                                let _ = writeln!(err, "[chat] {}", e);
                            }
                        }
                    }
                }
                continue;
            }
            // 会话清单 / 切换（与 TUI 同一条 `SessionRuntime::activate`：工作目录、安全策略、
            // 工具定义都跟着重算，不需要这里再补任何一步）
            Some(Slash::Sessions(arg)) => {
                match arg {
                    SessionArg::Switch(id) => {
                        if id == rt.session.id {
                            let _ = writeln!(err, "[chat] 已经在这个会话里");
                        } else {
                            match rt.activate(Some(&id)).await {
                                Ok(()) => {
                                    let _ = writeln!(
                                        err,
                                        "[chat] 已切换到会话 {}（共 {} 条消息）",
                                        rt.session.id,
                                        rt.messages_total
                                    );
                                    // 新会话的历史重新打一遍：屏幕上不能留着上一个会话的正文
                                    print_history_preview(&rt, &mut *out);
                                }
                                Err(e) => {
                                    let _ = writeln!(err, "[chat] 切换会话失败: {}", e);
                                }
                            }
                        }
                    }
                    // 没有选择面板：直接打印最近几条（带完整 id 供上面那种写法）
                    SessionArg::Pick => print_session_list(&rt, &mut *out).await,
                }
                continue;
            }
            // Report 类（`/help` `/status` `/usage` / 未知命令）已由上面的守卫分支接走；
            // 走到这里说明 `route()` 与实际分派不一致
            Some(cmd) => {
                let _ = writeln!(
                    err,
                    "[chat] 内部错误：/{} 未被分派（Report 类应走 tui::report）",
                    cmd.name()
                );
                continue;
            }
            None => {}
        }

        // 一次回合：消息列表每回合现读库（引擎先把用户消息落库，库里那份才是权威历史）
        let messages = match rt.turn_messages(&text).await {
            Ok(m) => m,
            Err(e) => {
                let _ = writeln!(err, "错误: {}", e);
                continue;
            }
        };
        let options = rt.send_options(messages);
        let started = virlen_core::telemetry::now_ms();
        let mut fut = Box::pin(engine.send_message(options));
        let result = loop {
            tokio::select! {
                res = &mut fut => break res,
                maybe = rx.recv() => {
                    match maybe {
                        Some(r) => run::flush_rendered(out, err, r),
                        None => break Ok(()),
                    }
                }
            }
        };
        while let Ok(r) = rx.try_recv() {
            run::flush_rendered(out, err, r);
        }
        let _ = out.flush();
        let _ = err.flush();
        match result {
            Ok(()) => {
                // 顺手报一下上下文占用（用户不用敲 /status 就知道该不该压）
                let ctx = current_context_tokens(&rt).await;
                let window = agent_compress::window_tokens_from_settings(&rt.settings);
                let _ = writeln!(
                    err,
                    "[done] 用时 {} ms · 上下文 {}",
                    virlen_core::telemetry::now_ms() - started,
                    context_line(ctx, window)
                );
                // 新会话首回合后尝试 AI 标题（失败保持首行标题）；标题在 /status 里可见
                let _ = rt.generate_title_if_needed().await;
            }
            Err(e) => {
                let _ = writeln!(err, "[error] {}", e);
            }
        }
    }
    let _ = writeln!(err, "[chat] 已退出（会话已保存在库里，可随时续跑）");
    // 会话 id 必须**完整**打出来（状态行里那个只显示前 8 位，不足以续连）
    let _ = writeln!(err, "{}", resume_hint(&rt.session.id));
    EXIT_OK
}

/// 打印一份文本报告（`tui::report` 的产出）：`error` 为真走 stderr
///
/// 顺序模式里 stdout 就是「对话记录」，所以错误类报告（未知命令 / 读库失败）不能混进去。
fn print_report(out: &mut dyn Write, err: &mut dyn Write, report: Option<report::Report>) {
    let Some(r) = report else {
        return;
    };
    let _ = if r.error {
        writeln!(err, "[chat] {}", r.text)
    } else if r.text.ends_with('\n') {
        // 已经自带换行的（`/usage` 报表）不再多打一行空行
        write!(out, "{}", r.text)
    } else {
        writeln!(out, "{}", r.text)
    };
    let _ = out.flush();
    let _ = err.flush();
}

/// 上一条用户**提问**（`/retry` 用）：与 `session_rt::message_text` 同一口径取正文；
/// 看着像命令的跳过（`/status` 之类的回显不是提问）
fn last_user_prompt(rt: &SessionRuntime) -> Option<String> {
    rt.messages
        .iter()
        .rev()
        .filter(|m| m.role == "user")
        .map(|m| message_text(&m.content))
        .find(|t| {
            !t.trim().is_empty() && commands::parse_slash(t).is_none()
        })
}

/// 续连时把历史预览打到 stdout。
///
/// 为什么走 stdout 而不是 stderr：顺序输出模式的 stdout 就是「对话记录」
/// （`> ` 提示符、`/status`、`/help` 都在它上面），历史预览是同一类东西。
fn print_history_preview(rt: &SessionRuntime, out: &mut dyn Write) {
    for l in history_preview(&rt.messages, rt.messages_total, HISTORY_PREVIEW) {
        let _ = writeln!(out, "{}", l.text);
    }
    let _ = out.flush();
}

/// `/sessions` 在顺序输出模式下的清单（没有选择面板：直接列出最近几条）。
///
/// id 打全（与 `chat --session` / `sessions <id>` 同一个值），用户能直接复制回命令行 ——
/// 这正是 TUI 面板的存在意义，文本模式用「可复制的 id」代替。
async fn print_session_list(rt: &SessionRuntime, out: &mut dyn Write) {
    let all = match rt.db.repo.list_sessions().await {
        Ok(l) => l,
        Err(e) => {
            let _ = writeln!(out, "[chat] 读取会话失败: {}", e);
            return;
        }
    };
    if all.is_empty() {
        let _ = writeln!(out, "库里还没有会话。");
        return;
    }
    let now = virlen_core::telemetry::now_ms();
    let shown = all.len().min(SESSION_LIST_MAX);
    let _ = writeln!(
        out,
        "最近的会话（共 {} 个，显示 {} 个；`*` = 当前）:",
        all.len(),
        shown
    );
    for s in all.iter().take(shown) {
        let current = s.id == rt.session.id;
        let _ = writeln!(
            out,
            "  {} {}  {}",
            if current { "*" } else { " " },
            s.id,
            session_summary(session_title(s), &s.model_id, s.updated_at, now, current)
        );
    }
    let _ = writeln!(
        out,
        "切换: /sessions <会话id>（或 `virlen-cli chat --session <id>`）"
    );
    let _ = out.flush();
}

/// `/status` 里 Agent 那一行：`名字 (id) · 工具 N 个 · 技能 M 个`；没有 Agent 时说明「不限制」
fn agent_line(rt: &SessionRuntime) -> String {
    let Some(a) = current_agent(rt) else {
        return "（未指定：不注入角色段，工具不限制）".to_string();
    };
    let tools = match &a.allow_tools {
        None => "工具不限制".to_string(),
        Some(list) => format!("工具 {} 个", list.len()),
    };
    let skills = if a.skills.is_empty() {
        "无技能".to_string()
    } else {
        format!("技能 {} 个", a.skills.len())
    };
    format!("{} ({}) · {} · {}", a.display_name(), a.id, tools, skills)
}

/// `/agent` 的清单（顺序输出模式；TUI 用面板）
///
/// 口径与面板一致：当前那个打 `*`；工具数按「白名单为空 = 不限制」口语化表达
/// （写「0 个工具」会让人以为切过去之后什么都不能做，而实际是不限制）。
fn print_agent_list(rt: &SessionRuntime, out: &mut dyn Write) {
    let current = rt.session.agent_id.as_deref();
    let agents = agents_from_settings(&rt.settings);
    if agents.is_empty() {
        let _ = writeln!(
            out,
            "没有 Agent（app_settings.agents 为空）：用 `virlen-cli agent add` 创建"
        );
        let _ = out.flush();
        return;
    }
    let _ = writeln!(
        out,
        "当前 Agent: {}",
        current.unwrap_or("（未指定：不注入角色段，工具不限制）")
    );
    for a in &agents {
        let mark = if Some(a.id.as_str()) == current { "*" } else { " " };
        let tools = match &a.allow_tools {
            None => "工具不限制".to_string(),
            Some(list) => format!("{} 个工具", list.len()),
        };
        let skills = if a.skills.is_empty() {
            "无技能".to_string()
        } else {
            format!("{} 个技能", a.skills.len())
        };
        let _ = writeln!(
            out,
            "  {} {}  [{}]  {} · {}",
            mark,
            a.display_name(),
            a.id,
            tools,
            skills
        );
    }
    let _ = writeln!(out, "切换: /agent <agentid>");
    let _ = out.flush();
}

/// `/status` 的文本（两种模式共用；**必须**写明与桌面端的已知差异，红线 #6）
///
/// `context_tokens` = 当前上下文占用（两种界面各自已取到，避免这里再异步读库）。
pub(crate) fn status_text(rt: &SessionRuntime, context_tokens: Option<i64>) -> String {
    let s = &rt.session;
    let r = &rt.resources;
    let window = agent_compress::window_tokens_from_settings(&rt.settings);
    format!(
        "会话    : {}（{}）\n\
         模型    : {} · Provider {}（{}）\n\
         Agent   : {}\n\
         工作目录: {}\n\
         消息数  : {}（会话内总条数）\n\
         上下文  : {}（100% = {}）\n\
         沙盒    : {} · 权限项 {} 条 · 工具 {}\n\
         已知与桌面端的差异:\n\
         \x20 - 不显示费用（价目表在前端 TS）\n\
         \x20 - 上下文占用优先取供应商回报的真实用量；**压缩后的占用是本地粗估**\n\
         \x20   （桌面端用 DeepSeek tokenizer 精确计数）\n\
         \x20 - 技能启用状态 / 路径黑白名单仍在桌面端 localStorage，CLI 读不到\n\
         \x20 - Gemini 等需前端 JS 桥的 Provider 不支持（装配期已拒绝；压缩同理）",
        s.id,
        if s.title.trim().is_empty() {
            UNTITLED
        } else {
            s.title.trim()
        },
        r.model_id,
        r.provider.provider_id,
        r.provider.provider_type,
        agent_line(rt),
        r.workspace,
        rt.messages_total,
        context_line(context_tokens, window),
        agent_compress::format_tokens(window),
        r.security.sandbox_mode,
        r.security.permissions.len(),
        if r.enable_tools {
            format!("{} 个", r.tool_defs.len())
        } else {
            "关闭".to_string()
        }
    )
}
