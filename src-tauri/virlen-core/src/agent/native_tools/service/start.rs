//! `start_background_service` 工具（原生）—— 起一个**常驻**命令（dev server / watch / 长跑任务）。
//!
//! 流程与 `execute_command` **同一条审批链**（分类 → 权限三态 → 沙盒脱壳门禁 → 忽略规则 →
//! 交互弹窗），差别只在两点：
//! 1. 基础决策用**新权限** `terminal.background.execute`（用户可单独控制「后台服务」要不要问）；
//! 2. 审批通过后进程进入后台（`runner::supervise`），工具只在 `defaultWaitTime` 内等启动输出。

use std::sync::Arc;

use crate::agent::bridge::BridgeInteractionResult;
use crate::agent::native_tools::execute::common::{
    apply_rule_clearance, classify_command, command_decision, match_sandbox_ignore_rule,
    permission_label, resolve_decision, risk_info, sandbox_mode, with_bypass_hint, with_rule_hint,
    PermissionDecision, SandboxBypass, SandboxMode, PERM_SANDBOX_COMMAND, PERM_TERMINAL_BACKGROUND,
};
use crate::agent::native_tools::summary::{
    ToolCallFacts, ToolDigest, error_kind, ui_i64, ui_str, with_terminal_output,
};
use crate::agent::native_tools::{fail, NativeToolCtx, NativeToolOutcome, ToolFailure};
use serde_json::{json, Value};

use super::common::{
    arg_clamped_i64, arg_trimmed, base_ui, cap_output, render_output, with_output, DEFAULT_WAIT_MS,
    MAX_WAIT_MS, SERVICE_START_HINT,
};
use super::registry::{self, ServiceEntry, ServiceState};
use super::runner::{self, WaitOutcome};

/// 服务名上限（超过就是 AI 在把描述当名字写：直接拒，不默默截断）
const MAX_NAME_CHARS: usize = 80;

/// 工具标记（无字段）：`digest` 挂在它身上
pub(crate) struct StartBackgroundService;

impl ToolDigest for StartBackgroundService {
    fn digest(f: &ToolCallFacts<'_>) -> Option<String> {
        let ui = f.ui_data?;
        let ui = Some(ui);
        let id = ui_str(ui, "id")?;
        let status = ui_str(ui, "status")?;
        let name = ui_str(ui, "name").unwrap_or("?");
        let pid = ui_i64(ui, "pid").unwrap_or(0);
        let mut inner = format!("id {}, pid {}, {}", id, pid, status);
        if status == "exited" {
            if let Some(code) = ui_i64(ui, "returnCode") {
                inner.push_str(&format!(", exit {}", code));
            }
        }
        if f.failed {
            if let Some(kind) = error_kind(f) {
                inner.push_str(&format!(", {}", kind));
            }
        }
        let head = format!("{} ({})", name, inner);
        Some(with_terminal_output(head, ui))
    }
}

/// 起一个后台服务。
pub(crate) async fn start_background_service_tool(
    ctx: &NativeToolCtx<'_>,
    args: &Value,
) -> Result<NativeToolOutcome, String> {
    // 参数校验 / 权限 / 容量这些「一行未跑」的拒绝都走 `Error` 通道（`errorKind` 让界面本地化），
    // 不再是裸 `Err` —— 后者经 `tool_executor` 包成 `error: …` 后 `ui_data` 整份丢掉。
    let name = match arg_trimmed(args, "name") {
        Some(name) => name,
        None => {
            return Ok(fail(ToolFailure::new(
                "invalid_argument",
                "Missing required parameter: \"name\"",
            )))
        }
    };
    if name.chars().count() > MAX_NAME_CHARS {
        return Ok(fail(
            ToolFailure::new(
                "invalid_argument",
                format!("\"name\" is too long (max {MAX_NAME_CHARS} characters)"),
            )
            .with_ui(json!({ "name": name })),
        ));
    }
    let cmd = match arg_trimmed(args, "cmd") {
        Some(cmd) => cmd,
        None => {
            return Ok(fail(
                ToolFailure::new("invalid_argument", "Missing required parameter: \"cmd\"")
                    .with_ui(json!({ "name": name })),
            ))
        }
    };
    let wait_ms = arg_clamped_i64(args, "defaultWaitTime", DEFAULT_WAIT_MS, 0, MAX_WAIT_MS);

    // sandbox:"off" → 申请无沙盒执行（与 execute_command 同语义、同一份权限门禁）。
    let ai_requested_bypass = matches!(
        arg_trimmed(args, "sandbox")
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str(),
        "off" | "none"
    );
    if ai_requested_bypass && sandbox_mode(ctx) == SandboxMode::Readonly {
        return Ok(fail(
            ToolFailure::new(
                "sandbox_readonly",
                "The sandbox is in read-only mode, so bypassing it to run a command is not allowed; switch the sandbox mode in settings first (or use a regular terminal)",
            )
            .with_ui(json!({ "name": name, "cmd": cmd })),
        ));
    }

    // 「忽略沙盒命令」规则（设置 → 安全）：命中即免脱壳审批 + 强制无沙盒执行。
    // ⚠️ 只在沙盒启用时判定（off 时无沙盒可脱；readonly 时脱壳被禁止，规则静默忽略）。
    let rule_hit = if sandbox_mode(ctx) == SandboxMode::On {
        match_sandbox_ignore_rule(ctx, &cmd).await
    } else {
        None
    };
    if rule_hit.is_some() {
        crate::telemetry::track(
            "tool.sandbox.bypass",
            json!({ "tool_name": "start_background_service", "status": "auto_rule" }),
        );
    }
    let bypass_sandbox = ai_requested_bypass || rule_hit.is_some();
    let bypass = if rule_hit.is_some() {
        SandboxBypass::Rule
    } else if ai_requested_bypass {
        SandboxBypass::Requested
    } else {
        SandboxBypass::None
    };

    // 风险分类仅用于弹窗配色 / 提示 / 埋点；**基础决策走新权限**（后台服务单独可控）。
    // ⚠️ 新权限没有 legacy 对应项 → approval_mode 传空串，避免老客户端的 approvalMode 顶掉它。
    let risk = classify_command(&cmd);
    let base = command_decision(
        &ctx.security.permissions,
        "",
        PERM_TERMINAL_BACKGROUND,
        risk,
    );
    let escape_decision = if bypass_sandbox && sandbox_mode(ctx) != SandboxMode::Off {
        let configured = command_decision(&ctx.security.permissions, "", PERM_SANDBOX_COMMAND, risk);
        Some(if rule_hit.is_some() {
            apply_rule_clearance(configured)
        } else {
            configured
        })
    } else {
        None
    };
    let decision = resolve_decision(base, escape_decision, false);

    if decision == PermissionDecision::Deny {
        let denied = if escape_decision == Some(PermissionDecision::Deny) {
            PERM_SANDBOX_COMMAND
        } else {
            PERM_TERMINAL_BACKGROUND
        };
        return Ok(fail(
            ToolFailure::new(
                "permission_denied",
                format!("Operation denied by the permission settings: {}", denied),
            )
            .with_ui(json!({ "name": name, "cmd": cmd, "permission": denied })),
        ));
    }

    // 容量 / 重名检查**放在审批之前**：不想让用户先点「允许」再被告知放不下。
    if let Err(e) = registry::ensure_capacity(ctx.session_id) {
        return Ok(fail(
            ToolFailure::new("capacity_exceeded", e)
                .with_ui(json!({ "name": name, "cmd": cmd })),
        ));
    }
    if let Some(existing) = registry::find_running_by_name(ctx.session_id, &name) {
        return Ok(fail(
            ToolFailure::new(
                "name_conflict",
                format!(
                    "A background service named \"{name}\" is already running in this conversation (id: {}, pid {}). \
                     Use get_background_service to read its output, or kill_background_service to stop it first.",
                    existing.id, existing.pid
                ),
            )
            .with_ui(json!({
                "name": name,
                "cmd": cmd,
                "existingId": existing.id,
                "existingPid": existing.pid,
            })),
        ));
    }

    if decision == PermissionDecision::Ask {
        let (_label, hint) = risk_info(risk);
        let hint = match &rule_hit {
            Some(rule_name) => with_rule_hint(&hint, rule_name),
            None if bypass_sandbox => with_bypass_hint(&hint),
            None => hint,
        };
        // 服务专属说明垫在最后：用户点「允许」前必须知道它是常驻的（与命令的区别就在这儿）。
        let hint = if hint.is_empty() {
            SERVICE_START_HINT.to_string()
        } else {
            format!("{hint}\n{SERVICE_START_HINT}")
        };
        let shown_perm = if bypass_sandbox
            && base == PermissionDecision::Allow
            && escape_decision == Some(PermissionDecision::Ask)
        {
            PERM_SANDBOX_COMMAND
        } else {
            PERM_TERMINAL_BACKGROUND
        };
        let tips = arg_trimmed(args, "tips").unwrap_or_default();
        let mut data = json!({
            "permName": shown_perm,
            "title": permission_label(shown_perm),
            "subTitle": tips,
            "desc": cmd,
            "hint": hint,
            "risk": risk,
        });
        if let Value::Object(map) = &mut data {
            map.insert(
                "toolCallId".into(),
                Value::String(ctx.tool_call_id.to_string()),
            );
            // 让前端弹窗能区分「这是个常驻服务」（老前端忽略未知字段，向后兼容）
            map.insert("backgroundService".into(), Value::Bool(true));
            if bypass_sandbox {
                map.insert("sandboxBypass".into(), Value::Bool(true));
            }
        }

        // ⚠️ 这里原来写的是 `format!("error: {e}")`，再经 `tool_executor` 又包一层
        // → 模型看到「error: error: …」。失败原因原样交给 `ToolFailure`，前缀由渠道统一。
        let payload = match ctx
            .bridge
            .request_user_interaction(
                ctx.sink,
                ctx.session_id,
                "confirm_command_native",
                data,
                ctx.cancel,
            )
            .await
        {
            Ok(payload) => payload,
            Err(e) => {
                return Ok(fail(
                    ToolFailure::new("interaction_failed", e)
                        .with_ui(json!({ "name": name, "cmd": cmd })),
                ))
            }
        };
        match BridgeInteractionResult::parse(&payload) {
            BridgeInteractionResult::Value { content, .. } => {
                if !is_approved(&content) {
                    // 用户没放行 → 一行都没跑，按失败回报（与 execute_command 同口径）
                    return Ok(fail(
                        ToolFailure::new("denied", content)
                            .with_ui(json!({ "name": name, "cmd": cmd })),
                    ));
                }
                if bypass_sandbox {
                    crate::telemetry::track(
                        "tool.sandbox.bypass",
                        json!({ "tool_name": "start_background_service", "risk": risk, "status": "approved" }),
                    );
                }
            }
            BridgeInteractionResult::Error { content, ui_data } => {
                return Ok(NativeToolOutcome::Error { content, ui_data })
            }
            BridgeInteractionResult::Shelved => return Ok(NativeToolOutcome::Shelved),
            BridgeInteractionResult::Cancelled => {
                return Ok(fail(ToolFailure::new("cancelled", "[User cancelled]")))
            }
        }
    }

    // ===== spawn =====
    // ⚠️ spawn 阶段（沙盒 prepare + ConPTY/进程创建）是同步重活，必须走可取消封装：
    // 直接 await 的话这一段全程不接 `ctx.cancel` —— 启动一旦卡住（或只是慢），用户点输入框的
    // 「停止」没人接（§11.51 同一类缺陷，见 `runner::spawn_service_cancellable`）。
    let spawned = match runner::spawn_service_cancellable(ctx, &cmd, bypass).await {
        runner::SpawnOutcome::Spawned(s) => s,
        runner::SpawnOutcome::Failed(e) => return Ok(runner::failed_outcome(&name, &cmd, &e)),
        // 取消：服务未起（若刚起了一半，`Spawned` 被丢弃时 Job/伪控制台会连带收掉），
        // 走失败通道（与服务已在等待窗口内被终止同口径：模型不能以为它在跑）。
        runner::SpawnOutcome::Cancelled => return Ok(runner::cancelled_outcome(&name, &cmd)),
    };
    let now = crate::telemetry::now_ms();
    let state = Arc::new(ServiceState::new());
    let id = registry::next_id();
    let env_note = spawned.env_note.clone();
    let sandbox = spawned.sandbox.to_string();
    let pid = spawned.pid;
    let terminator = spawned.terminator.clone();
    // 运行中事件（前端徽标）：与命令路径同一个事件名与字段（`agent:tool-env`）。
    crate::agent::native_tools::execute::common::emit_sandbox_env(ctx, &sandbox);

    let entry = Arc::new(ServiceEntry::new(
        id.clone(),
        ctx.session_id.to_string(),
        name.clone(),
        cmd.clone(),
        pid,
        now,
        sandbox,
        state.clone(),
        terminator.clone(),
    ));
    // 先入表，再交常驻任务接管：等待任务在进程退出时要发「结束通知」，而通知要读条目的
    // name / id / cmd（见 `runner::supervise` / `notice.rs`）。
    registry::insert(entry.clone());
    // 常驻接管：读任务 + 等待任务。**必须在工具返回前挂上**（否则工具返回后没人收输出）。
    runner::supervise(spawned, entry.clone());

    // 等待窗口（前端「终止」按钮在这个窗口内可用）。
    // ⚠️ 给注册表包一层：前端点「终止」走的是**运行中命令注册表**的终止器，它会直接杀进程 ——
    // 若不先把「被终止」置位，等待任务可能先把状态落成「自行退出」，模型就分不清是哪种了。
    let state_for_click = state.clone();
    let registry_terminator: crate::agent::native_tools::execute::common::Terminator = {
        let inner = terminator.clone();
        Arc::new(move || {
            state_for_click.kill_requested.store(true, std::sync::atomic::Ordering::SeqCst);
            inner();
        })
    };
    let kill_requested = runner::register_call(ctx, pid, &registry_terminator);
    let outcome = runner::wait_window(ctx, &state, wait_ms, &kill_requested).await;
    runner::unregister_call(ctx);

    // 用户取消 / 点了「终止」：前端终止按钮走的是「运行中命令注册表」的终止器，
    // 它只会杀进程、不会置位本服务的 `kill_requested` —— 这里补一刀（幂等）并等状态落定，
    // 否则快照会拿到 killed=false，模型分不清「被终止」与「自己退出」。
    // ⚠️ **静默**终止：本工具的返回已经写清「在等待窗口内被终止」，若进程死得慢（超过下面这 500ms），
    // 事后还会再发一条「服务已结束」—— 同一件事说两遍（`terminate_quietly`）。
    if matches!(outcome, WaitOutcome::Cancelled) {
        entry.terminate_quietly();
        let _ = state.wait_finished(500).await;
    }
    // 等待窗口到此结束：「窗口内退出」由本工具的返回（已退出 + 退出码 + 窗口内输出）交代，
    // 不再另发一条「服务已结束」通知 —— 同一件事说两遍（`ServiceState::startup_window`）。
    state.close_startup_window();

    let (status, code, killed) = entry.snapshot();
    let (stdout, stderr, dropped) = read_new(&entry);
    let (text, truncated) = cap_output(&render_output(&stdout, &stderr));

    // 结果文案（模型侧固定英文）
    let mut content = String::new();
    if !env_note.is_empty() {
        content.push_str(&env_note);
        content.push('\n');
    }
    match status {
        super::common::status::RUNNING => {
            content.push_str(&format!(
                "Background service \"{name}\" is running (id: {id}, pid {pid}).\n"
            ));
        }
        super::common::status::EXITED => {
            content.push_str(&format!(
                "Background service \"{name}\" already exited during the first {:.3}s (id: {id}, pid {pid}).\n",
                wait_ms as f64 / 1000.0
            ));
        }
        _ => {
            content.push_str(&format!(
                "Background service \"{name}\" state: {status} (id: {id}).\n"
            ));
        }
    }
    content.push_str(&format!("Command: {cmd}\n"));
    if status == super::common::status::EXITED {
        content.push_str(&format!(
            "Exit code: {}\n",
            code.map(|c| c.to_string()).unwrap_or_else(|| "null".into())
        ));
    }
    if dropped {
        content.push_str("(earlier output was discarded; only the most recent output is kept)\n");
    }
    if !text.is_empty() {
        content.push_str(&format!(
            "Output during the first {:.3}s:\n{text}\n",
            wait_ms as f64 / 1000.0
        ));
    }
    match status {
        super::common::status::RUNNING => content.push_str(
            "It keeps running in the background after this tool call, and it exists only in this conversation. \
             Use get_background_service to read new output and kill_background_service to stop it.",
        ),
        super::common::status::EXITED => content.push_str(
            "It is not running now. Read the output above to find out why, then fix the command and start it again.",
        ),
        _ => {}
    }
    content = content.trim_end().to_string();

    let mut ui = with_output(
        base_ui(&entry, crate::telemetry::now_ms()),
        &stdout,
        &stderr,
        truncated,
    );
    if let Value::Object(map) = &mut ui {
        map.insert("mode".into(), Value::String("start".into()));
        map.insert("waitedMs".into(), Value::Number(wait_ms.into()));
        map.insert("unreadChars".into(), Value::Number(entry.unread().into()));
        // 文本里那句「更早的输出已被丢弃」界面也要能拿到（原来只在 text 里）
        map.insert("dropped".into(), Value::Bool(dropped));
    }

    // 用户取消 / 点了「终止」：服务已被杀（cancel 路径要自己补一刀），不能报成功 ——
    // 否则模型会以为它还在跑，往后一直去 get 一个已经死掉的服务。
    if matches!(outcome, WaitOutcome::Cancelled) {
        entry.terminate_quietly();
        return Ok(fail(
            ToolFailure::new(
                "terminated",
                format!(
                    "Background service \"{name}\" (id: {id}) was terminated before the wait finished.\nCommand: {cmd}"
                ),
            )
            .with_ui(ui),
        ));
    }
    // 等待窗口内就退出且退出码非 0 / 被终止 → 启动失败，按失败回报
    //（与 execute_command 的「退出码 >= 2 → Error」同口径）。
    if status == super::common::status::EXITED && (killed || code.unwrap_or(0) != 0) {
        let code_kind = if killed { "terminated" } else { "exited_nonzero" };
        return Ok(fail(ToolFailure::new(code_kind, content).with_ui(ui)));
    }

    Ok(NativeToolOutcome::Value {
        content,
        ui_data: Some(ui),
    })
}

/// 读取某个服务自上次读取以来的新输出（stdout / stderr 分开返回 + 是否丢了开头）。
fn read_new(entry: &Arc<ServiceEntry>) -> (String, String, bool) {
    let (stdout, dropped_out) = entry.state.stdout.lock().unwrap().read_new();
    let (stderr, dropped_err) = entry.state.stderr.lock().unwrap().read_new();
    (stdout, stderr, dropped_out || dropped_err)
}

/// 审批回传文本是否表示「允许」。
///
/// 原生命令审批路径固定回 `'approved'`（`services/tool-service/command_confirm.ts`）；
/// 另外两个是历史弹窗路径的放行词，一并接受（与 `execute_command` 的白名单一致）。
fn is_approved(content: &str) -> bool {
    let trimmed = content.trim();
    let normalized = trimmed.to_lowercase();
    normalized == "approved" || normalized == "允许" || trimmed == "ok"
}
