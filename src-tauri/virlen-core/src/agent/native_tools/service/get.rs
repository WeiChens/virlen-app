//! `get_background_service` 工具（原生）—— 看某个后台服务的状态 / 新输出 / 退出码。
//!
//! 会话隔离：只在本会话内按 id 查；跨会话的 id 一律回「本会话没有该服务」（不泄露别处是否存在）。
//! 无审批（只读自己的资源）。

use crate::agent::native_tools::summary::{
    ToolCallFacts, ToolDigest, error_kind, ui_i64, ui_str, with_terminal_output,
};
use crate::agent::native_tools::{fail, NativeToolCtx, NativeToolOutcome, ToolFailure};
use serde_json::{json, Value};

use super::common::{
    arg_clamped_i64, arg_trimmed, base_ui, cap_output, format_uptime, parse_read_mode,
    read_mode_name, render_output, slice_from_char, status, with_output,
};
use super::registry;
use super::runner::STATUS_TICK;

/// `waitMs` 上限（等构建完成 / 等服务退出都在这个窗口内）
const MAX_GET_WAIT_MS: i64 = 60_000;

/// 工具标记（无字段）：`digest` 挂在它身上
pub(crate) struct GetBackgroundService;

impl ToolDigest for GetBackgroundService {
    fn digest(f: &ToolCallFacts<'_>) -> Option<String> {
        let ui = f.ui_data?;
        let ui = Some(ui);
        let id = ui_str(ui, "id")?;
        let status = ui_str(ui, "status")?;
        let mut inner: Vec<String> = Vec::new();
        if f.failed {
            if let Some(kind) = error_kind(f) {
                inner.push(kind.to_string());
            }
        }
        if let Some(code) = ui_i64(ui, "returnCode") {
            inner.push(format!("exit {}", code));
        }
        if let Some(up) = ui_str(ui, "uptime") {
            inner.push(up.to_string());
        }
        let head = if inner.is_empty() {
            format!("{} {}", id, status)
        } else {
            format!("{} {} ({})", id, status, inner.join(", "))
        };
        Some(with_terminal_output(head, ui))
    }
}

/// 读取某个后台服务的输出与状态。
pub(crate) async fn get_background_service_tool(
    ctx: &NativeToolCtx<'_>,
    args: &Value,
) -> Result<NativeToolOutcome, String> {
    let id = match arg_trimmed(args, "id") {
        Some(id) => id,
        None => {
            return Ok(fail(ToolFailure::new(
                "invalid_argument",
                "Missing required parameter: \"id\"",
            )))
        }
    };
    // 跨会话 / 不存在的 id 一律「本会话没有它」（不泄露别处是否存在）——
    // 走 `Error` 通道 + `errorKind: not_found`，界面才能按界面语言说这句
    let entry = match registry::get(ctx.session_id, &id) {
        Some(entry) => entry,
        None => {
            return Ok(fail(
                ToolFailure::new(
                    "not_found",
                    format!(
                        "No background service with id \"{id}\" in this conversation. \
                         Use list_background_services to see the ids that exist here."
                    ),
                )
                .with_ui(json!({ "id": id })),
            ))
        }
    };

    // 可选的「先等一等」：等到进程退出（`waitMs` 到点为止），或等到输出里出现 `waitFor`。
    // 这是给 dev server 用的：「等它打印 ready / Local:」比盲等固定时间靠谱。
    let wait_ms = arg_clamped_i64(args, "waitMs", 0, 0, MAX_GET_WAIT_MS);
    let wait_for = arg_trimmed(args, "waitFor");
    let mut matched = false;
    // 用户点「停止」= 会话级取消：必须立刻收口，不能等 `waitMs` 到点（最长 60s 的假死）。
    // 只停「这次等待」，后台服务本身不受影响（它不属于本次提问）。
    let mut cancelled = false;
    if wait_ms > 0 || wait_for.is_some() {
        // 只扫新增内容（见 `OutputScan`）：等待窗口最长 60s、每 50ms 醒一次
        let mut scan = wait_for.as_deref().map(OutputScan::new);
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(wait_ms.max(0) as u64);
        loop {
            // 取消排在最前：停止之后这次等待就没有意义了，连「是否已匹配」都不再判
            if ctx.cancel.is_cancelled() {
                cancelled = true;
                break;
            }
            if !entry.is_running() {
                break;
            }
            if let Some(scan) = scan.as_mut() {
                if scan.matches(&entry) {
                    matched = true;
                    break;
                }
            } else if wait_ms == 0 {
                break;
            }
            if tokio::time::Instant::now() >= deadline {
                break;
            }
            // 新输出 / 状态变化都会唤醒；`STATUS_TICK` 兜住「通知发在注册前」的竞态。
            // ⚠️ 取消分支与 `runner::wait_window` 同一条纪律：引擎是直接 `await` 工具 future 的，
            // 工具内部的等待不接取消，run 就会挂在这一步到窗口到点为止。
            tokio::select! {
                _ = entry.state.notify.notified() => {}
                _ = tokio::time::sleep(STATUS_TICK) => {}
                _ = ctx.cancel.cancelled() => { cancelled = true; }
            }
        }
    }
    if cancelled {
        // 走失败通道（`errorKind: cancelled` → 界面按界面语言说「已取消」），
        // 且**不读增量输出**：已读游标留给下一次真正要读的那一次。
        let (state, _, _) = entry.snapshot();
        return Ok(fail(
            ToolFailure::new(
                "cancelled",
                format!(
                    "[User cancelled] Stopped waiting for background service \"{}\" (id: {}); current status: {state}. \
                     The service itself is untouched — call get_background_service again to read its output.",
                    entry.name, entry.id
                ),
            )
            .with_ui(json!({ "id": entry.id, "status": state })),
        ));
    }

    let mode = parse_read_mode(args);
    let (stdout, stderr, dropped) = entry.read_output(&mode);
    let (text, truncated) = cap_output(&render_output(&stdout, &stderr));
    let (state, code, killed) = entry.snapshot();
    let now = crate::telemetry::now_ms();

    // 模型侧文案（固定英文）
    let mut content = format!(
        "Background service \"{}\" (id: {}) — status: {state}\nCommand: {}\n",
        entry.name, entry.id, entry.cmd
    );
    content.push_str(&format!(
        "Process id: {} · started {} ago\n",
        entry.pid,
        format_uptime(now - entry.started_at)
    ));
    if state == status::EXITED {
        content.push_str(&format!(
            "Exit code: {} ({})\n",
            code.map(|c| c.to_string()).unwrap_or_else(|| "null".into()),
            if killed { "terminated" } else { "exited on its own" }
        ));
    }
    if dropped {
        content.push_str("(earlier output was discarded; only the most recent output is kept)\n");
    }
    if let Some(needle) = &wait_for {
        content.push_str(&format!(
            "Waited for output containing \"{needle}\": {}\n",
            if matched {
                "matched"
            } else {
                "not matched before the wait ended"
            }
        ));
    }
    if text.is_empty() {
        content.push_str(&format!(
            "No new output (mode: {}).",
            read_mode_name(&mode)
        ));
    } else {
        content.push_str(&format!("Output (mode: {}):\n{text}", read_mode_name(&mode)));
    }

    let mut ui = with_output(base_ui(&entry, now), &stdout, &stderr, truncated);
    if let Value::Object(map) = &mut ui {
        map.insert("mode".into(), Value::String(read_mode_name(&mode).into()));
        map.insert("unreadChars".into(), Value::Number(entry.unread().into()));
        map.insert("waitMatched".into(), Value::Bool(matched));
        // 文本里的「在等哪个串」「更早的输出已被丢弃」界面同样要看得到
        map.insert(
            "waitFor".into(),
            match &wait_for {
                Some(needle) => Value::String(needle.clone()),
                None => Value::Null,
            },
        );
        map.insert("dropped".into(), Value::Bool(dropped));
    }

    Ok(NativeToolOutcome::Value {
        content: content.trim_end().to_string(),
        ui_data: Some(ui),
    })
}

/// `waitFor` 的增量匹配器：只扫**上一次之后新增**的内容。
///
/// 为什么要增量：等待窗口最长 60s、每 `STATUS_TICK`（50ms）醒一次，而单个窗口上限 20 万字符 ——
/// 每跳都对两个窗口做一次 `to_lowercase()` + `contains`，上千次全量分配足以把一次 `waitFor`
/// 变成可见的 CPU 尖峰（而 dev server 等 `ready` 正是这个参数最常用的姿势）。
struct OutputScan {
    needle_lower: String,
    /// 已扫到的绝对偏移（两个流各一份）
    stdout_seen: u64,
    stderr_seen: u64,
}

impl OutputScan {
    fn new(needle: &str) -> Self {
        Self {
            needle_lower: needle.to_lowercase(),
            stdout_seen: 0,
            stderr_seen: 0,
        }
    }

    /// 两个流里是否出现了 `needle`（大小写不敏感）。
    fn matches(&mut self, entry: &registry::ServiceEntry) -> bool {
        {
            let out = entry.state.stdout.lock().unwrap();
            if scan_window(
                out.window(),
                out.window_start(),
                out.total(),
                &mut self.stdout_seen,
                &self.needle_lower,
            ) {
                return true;
            }
        }
        let err = entry.state.stderr.lock().unwrap();
        scan_window(
            err.window(),
            err.window_start(),
            err.total(),
            &mut self.stderr_seen,
            &self.needle_lower,
        )
    }
}

/// 在窗口「自 `seen` 起的新增部分」里找 `needle`（已小写），并把 `seen` 推到窗口末尾。
///
/// 会向后回退 `needle` 的长度：needle 可能横跨两次读取的边界（上次它只到齐了一半）。
fn scan_window(
    window: &str,
    window_start: u64,
    total: u64,
    seen: &mut u64,
    needle_lower: &str,
) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    let overlap = needle_lower.chars().count() as u64 + 1;
    // 首次扫描从窗口起点开始（ready 拦截可能已经在窗口里了）；环形丢掉开头时也不能越界
    let from = seen.saturating_sub(overlap).max(window_start);
    *seen = total;
    slice_from_char(window, (from - window_start) as usize)
        .to_lowercase()
        .contains(needle_lower)
}
