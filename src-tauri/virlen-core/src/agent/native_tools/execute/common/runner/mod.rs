//! 统一运行器 —— 平台分发入口（Windows 走 ConPTY，其余走匿名管道）：`pipes`（管道运行器，
//! 非 Windows 主路径 / ConPTY 不可用时兜底）、`pty`（ConPTY 运行器）、`sandbox`（沙盒会话准备
//! 与沙盒内运行）。本文件持有分发入口 [`run_command_native`]、结果组装、预算常量与
//! [`sandbox_mode`] / [`SandboxMode`]。

use crate::agent::native_tools::{NativeToolCtx, NativeToolOutcome};
use serde_json::{json, Value};
// `Duration` 只被下面那几个 ConPTY 专属常量用到 → 一起门禁（否则非 Windows 下是未使用导入）
#[cfg(target_os = "windows")]
use std::time::Duration;

use super::super::pty_session;
use super::terminal::process_terminal_output;

mod pipes;
#[cfg(target_os = "windows")]
mod pty;
mod sandbox;
#[cfg(test)]
mod tests;

// 后台服务（`native_tools/service`）复用同一份沙盒会话准备（算可写根 → 应用 ACL → 建受限令牌）。
// 这里只导出 owned 入参那一份：`prepare_sandbox_session`（async 门面）只在 execute 内部按路径用。
pub(crate) use sandbox::{prepare_sandbox_session_blocking, SandboxPrepareInputs};

/// 判定「超时前全程几乎无输出」的输出上限（trim 后字符数）：低于此值即认为命令卡在等输入
/// （密码 / `y/n` / REPL），在结果里显式引导模型。
const TIMEOUT_IDLE_HINT_MAX_OUTPUT: usize = 16;

/// 超时且全程无输出时追加到结果末尾的引导文案（面向模型，非 i18n）。
const TIMEOUT_IDLE_HINT: &str = "(the command produced almost no output before timing out, which usually means it was waiting for input: a password / y/n confirmation / REPL. Ask the user to type into the terminal directly, or raise the timeout.)";

// ── 以下 5 项只服务 ConPTY 路径（调用者只有 `mod pty` 及其测试）→ 逐项 Windows 门禁，
//    比「压告警」更贴近事实。将来落 Unix PTY 时与 `mod pty;` 一起改成 `cfg(any(...))`。
#[cfg(target_os = "windows")]
/// PTY 路径「禁用分页器」用的通用取值（对 git / gh 都表示不分页）。
///
/// ConPTY 让子进程 stdout 变成 TTY，会分页的工具（git / gh / bat…）启动分页器卡在最后一行
/// （AI 无法按 `q`）；管道路径 stdout 不是 TTY，自动不分页。取值各有工具源码佐证：git / gh
/// `*_PAGER=cat`（对 `cat` 硬编码特判 = 不分页）、bat `BAT_PAGING=never`。故本值不会真执行
/// `cat`，Windows 无 `cat` 也安全。刻意不设通用 `PAGER`：`aws` 等会真 exec `PAGER`，Windows
/// 上常报「找不到 cat」。
const PAGER_DISABLED: &str = "cat";

#[cfg(target_os = "windows")]
/// ② 超时预算的心跳周期（接管冻结 / 预算扣减都按它推进，Step 2 ②）。
const TICK: Duration = Duration::from_millis(250);

#[cfg(target_os = "windows")]
/// ② 接管硬上限（对齐 WinkTerm 的 TTL，决策点 D3）：接管**不等于**无限期挂起。
const PTY_HOLD_MAX: Duration = Duration::from_secs(30 * 60);

#[cfg(target_os = "windows")]
/// ② 取接管上限。
fn pty_hold_max() -> Duration {
    PTY_HOLD_MAX
}

/// 伪控制台当前是否可用（Step 2 ①：决定「终端内确认」是否走终端呈现）。
///
/// 试建一个伪控制台再立即丢弃 —— 判定与真正执行时一致（同一 API / 同一令牌与环境）。
/// 不可用时 Rust **不下发** `presentation:"terminal"`，前端自动回落现有审批弹窗
/// （语义不变，降级可见）。非 Windows 平台无 PTY → 恒 false。
pub(crate) fn pty_available() -> bool {
    #[cfg(target_os = "windows")]
    {
        use crate::sandbox::pty::{PseudoConsole, DEFAULT_COLS, DEFAULT_ROWS};
        // 试建成功即可；PseudoConsole 的 Drop 会关掉它，不留句柄。
        PseudoConsole::create(DEFAULT_COLS, DEFAULT_ROWS).is_ok()
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// 统一运行器 —— 平台分发入口。
///
/// - **Windows**：走 ConPTY 路径（`run_command_native_pty`）。命令在伪控制台里跑，于是
///   ANSI/中文输出正确、交互式提示可用、用户可经 `pty_write` 中途插键盘（Step 1 的全部收益）。
///   伪控制台不可用时降级回匿名管道路径。
/// - **其他平台**：仍走匿名管道路径（Unix PTY 留待后续，见 docs/pty-research.md §8）。
///
/// `bypass_sandbox`：调用方已完成用户审批的「不使用沙盒」请求（execute_command 的
/// `sandbox:"off"`）。为 true 时跳过沙盒、直接走裸跑路径；典型用途是沙盒下必然
/// 失败的场景：子进程需要用管道 stdio 拉起孙进程（vitest/vite/jest/node-gyp 等），
/// 受限令牌会使那次 spawn 报 EPERM（根因见 AGENTS §11.2）。
///
/// 脱壳（不使用沙盒）的**原因** —— 决定 UI 徽标与模型侧 `env_note` 的措辞。
///
/// 为什么不复用 `bool`：命中「忽略沙盒命令」规则 与 AI 显式申请 `sandbox:"off"` 是
/// **两种不同的授权来源**，UI 需据实区分（前者是用户预授权，后者是本轮审批）。
///
/// `pub`：GUI 命令入口 [`crate::agent::native_tools::run_command_for_ts_engine`]
/// 经 `pty_run_command`（GUI 壳）接收本类型，跨 crate 传递（§7 #14）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SandboxBypass {
    /// 不脱壳（走高隔离沙盒）
    None,
    /// AI 显式申请 `sandbox:"off"`（本轮已获用户审批）
    Requested,
    /// 命中「忽略沙盒命令」规则（用户预先授权，见设置 → 安全）
    Rule,
}

impl SandboxBypass {
    /// 是否需要跳过沙盒（两种脱壳来源任一）。
    pub(crate) fn is_bypass(self) -> bool {
        !matches!(self, SandboxBypass::None)
    }
}

pub(crate) async fn run_command_native(
    ctx: &NativeToolCtx<'_>,
    cmd_str: &str,
    timeout_secs: i64,
    bypass: SandboxBypass,
) -> Result<NativeToolOutcome, String> {
    let bypass_sandbox = bypass.is_bypass();
    // 只读模式的最后一道闸：禁止绕过沙盒（覆盖所有调用路径，含前端 `pty_run_command`）。
    // 工具层在审批之前已做同样判定（避免「弹窗批准后又被拒」），这里兜底。
    if bypass_sandbox && sandbox_mode(ctx) == SandboxMode::Readonly {
        return Err(
            "The sandbox is in read-only mode, so bypassing it is not allowed; switch the sandbox mode in settings first (or use a regular terminal)"
                .to_string(),
        );
    }
    #[cfg(target_os = "windows")]
    {
        return pty::run_command_native_pty(ctx, cmd_str, timeout_secs, bypass).await;
    }
    #[cfg(not(target_os = "windows"))]
    {
        pipes::run_command_native_pipes(ctx, cmd_str, timeout_secs, bypass).await
    }
}

/// 工具层入口：执行命令，并把「运行器级错误」折成 `Error` 通道。
///
/// 运行器的 `Err` 只有两类 —— 只读模式下申请脱壳的兜底闸、沙盒会话启动失败。直接往上传会让
/// `tool_executor` 把它包成 `error: …` 并**丢掉整份 `uiData`**（界面只剩一句英文）。
///
/// `failure_ui`：失败侧的定位字段（`command` / `file_path` …），与成功侧的 `uiData` 同名同义。
pub(crate) async fn run_command_or_fail(
    ctx: &NativeToolCtx<'_>,
    cmd_str: &str,
    timeout_secs: i64,
    bypass: SandboxBypass,
    failure_ui: Value,
) -> NativeToolOutcome {
    match run_command_native(ctx, cmd_str, timeout_secs, bypass).await {
        Ok(outcome) => outcome,
        Err(e) => crate::agent::native_tools::fail(
            crate::agent::native_tools::ToolFailure::new("run_failed", e).with_ui(failure_ui),
        ),
    }
}

/// 组装命令执行结果（三条路径共用）。`env_note` 为首行环境提示。
///
/// `pty`：是否来自伪控制台路径。uiData 里加这个标记后，UI 可据此走 xterm 单流渲染
/// （PTY 下 stdout/stderr 已合并，`[标准错误]` 分段与 `stream` 字段失去意义，§6.2）。
///
/// `waitReason`：`exit` | `timeout` | `cancelled`。由结束原因直接推导，管道路径也下发
/// （D5：语义统一，UI 与模型侧都不必按路径分叉）。
///
/// `interventions`：用户干预摘要（只记计数，不记内容，D4）。PTY 路径传 `Some`；管道路径 /
/// 无会话时传 `None`（则 uiData 不含该字段）。`hold_timed_out`：是否因接管到达硬上限被终止
/// （`waitReason=timeout` 的子情况）。
///
/// `#[allow(too_many_arguments)]`：参数就是命令结果的各独立字段（stdout / stderr / 退出码 /
/// 两种终止原因 / 超时 / 环境说明 / PTY 标志 / 干预计数 / 接管超时），无内聚可压。
#[allow(clippy::too_many_arguments)]
pub(super) fn build_command_result(
    stdout: String,
    stderr: String,
    exit_code: Option<i32>,
    killed_by_user: bool,
    killed_by_timeout: bool,
    timeout_secs: i64,
    env_note: &str,
    pty: bool,
    interventions: Option<&pty_session::InterventionCounts>,
    hold_timed_out: bool,
) -> NativeToolOutcome {
    // 结束原因：用户终止 / 预算耗尽（含接管到顶）/ 进程自行退出
    let wait_reason = if killed_by_user {
        "cancelled"
    } else if killed_by_timeout {
        "timeout"
    } else {
        "exit"
    };
    let mut result = String::new();
    if !env_note.is_empty() {
        result.push_str(env_note);
        result.push('\n');
    }
    if killed_by_user {
        result.push_str("Command cancelled by the user\n");
    } else if killed_by_timeout {
        result.push_str(&format!("Command timed out after {:.3}s and was terminated\n", timeout_secs as f64));
    } else {
        result.push_str(&format!("Exit code: {}\n", exit_code.map(|c| c.to_string()).unwrap_or_else(|| "null".into())));
    }
    if !stdout.is_empty() {
        result.push_str(&process_terminal_output(&stdout));
    }
    if !stdout.is_empty() && !stderr.is_empty() {
        result.push('\n');
    }
    if !stderr.is_empty() {
        result.push_str("[stderr]\n");
        result.push_str(&process_terminal_output(&stderr));
    }
    // ④：超时且全程几乎无输出 → 追加面向模型的引导（等待输入是最常见的原因）
    if wait_reason == "timeout"
        && stdout.trim().chars().count() <= TIMEOUT_IDLE_HINT_MAX_OUTPUT
    {
        result.push('\n');
        result.push_str(TIMEOUT_IDLE_HINT);
    }

    // 按**字符**计量与切割（不是字节）：`&result[..32000]` 在多字节字符跨过第 32000 字节时
    // 会切在半个字符上直接 panic（中文输出很容易命中），且文案说的是「characters」。
    const MAX_CHARS: usize = 32000;
    let total_chars = result.chars().count();
    let truncated = total_chars > MAX_CHARS;
    let out = if truncated {
        let cut = result
            .char_indices()
            .nth(MAX_CHARS)
            .map(|(idx, _)| idx)
            .unwrap_or(result.len());
        format!(
            "{}...(truncated, {total_chars} characters total)",
            &result[..cut]
        )
    } else {
        result
    };

    // 结构化 uiData 先建好 —— **成功与失败共用同一份**（D2 的失败侧）：
    // 以前退出码 >= 2 时直接 `Error(out)` 把它丢掉，UI 只能把英文失败报告直接贴给用户（L6）。
    let mut ui = json!({
        "stdout": stdout,
        "stderr": stderr,
        "exitCode": exit_code,
        "pty": pty,
        // Step 2 ④：结束原因（exit | timeout | cancelled）
        "waitReason": wait_reason,
        // 文本里那句「(truncated, N characters total)」界面同样要知道（否则以为全文都在）
        "truncated": truncated,
    });
    if let Value::Object(map) = &mut ui {
        // ② 用户干预摘要（只记计数，不记内容，D4）
        if let Some(iv) = interventions {
            map.insert(
                "userInterventions".into(),
                json!({
                    "keys": iv.keys,
                    "enters": iv.enters,
                    "ctrlC": iv.ctrl_c,
                    "heldSeconds": iv.held_seconds,
                }),
            );
        }
        if hold_timed_out {
            map.insert("holdTimedOut".into(), Value::Bool(true));
        }
    }

    if let Some(code) = exit_code {
        if code >= 2 {
            // 失败侧同样带结构化字段（D2），并给一个稳定 `errorKind` 让界面本地化
            if let Value::Object(map) = &mut ui {
                map.insert("errorKind".into(), Value::String("nonzero_exit".into()));
            }
            return NativeToolOutcome::error_with_ui(out, ui);
        }
    }

    NativeToolOutcome::Value {
        content: out,
        ui_data: Some(ui),
    }
}

/// 把本次命令**实际**的沙盒模式以结构化字段写入结果的 `uiData.sandbox`。
///
/// 与 `env_note`（给模型看的人类可读首行）互补：`sandbox` 给 UI 看，语言无关、稳定。
/// 稳定取值（前端据此映射徽标文案）：
/// - `write_isolation` —— 沙盒写隔离（仅工作目录 / 白名单根可写）
/// - `readonly` —— 沙盒只读
/// - `no_sandbox_bypass` —— 无沙盒（用户批准脱壳：`sandbox:"off"` 或命中规则）
/// - `no_sandbox_disabled` —— 无沙盒（设置里已关闭）
/// - `no_sandbox_degraded` —— 无沙盒（沙盒不可用，已降级）
/// - `no_sandbox` —— 无沙盒（其它）
///
/// 交互 / 暂存类结果无 `uiData`，原样返回；`uiData` 理论上恒为 `Some`（见构建处），
/// 防御性地按需新建 `{}`。
pub(super) fn attach_sandbox(mut outcome: NativeToolOutcome, sandbox: &str) -> NativeToolOutcome {
    let ui = match &mut outcome {
        NativeToolOutcome::Value { ui_data, .. } | NativeToolOutcome::Error { ui_data, .. } => {
            ui_data
        }
        _ => return outcome,
    };
    let value = ui.get_or_insert_with(|| Value::Object(serde_json::Map::new()));
    if let Value::Object(map) = value {
        map.insert("sandbox".into(), Value::String(sandbox.to_string()));
    }
    outcome
}

/// 命令开始执行时，向 UI 下发本条命令的沙盒模式（原始事件 `agent:tool-env`）。
///
/// 「运行中」阶段尚无 `uiData`（结果要等结束才组装），但用户需要**立刻**知道终端以何种
/// 沙盒模式运行，故单开一个原始事件（与 `agent:tool-output` 同层，不进 `AgentEventType`）。
/// `pub(crate)`：后台服务（`native_tools/service`）启动时复用同一事件。
pub(crate) fn emit_sandbox_env(ctx: &NativeToolCtx<'_>, sandbox: &str) {
    ctx.sink.emit_raw(
        "agent:tool-env",
        json!({
            "sessionId": ctx.session_id,
            "toolCallId": ctx.tool_call_id,
            "sandbox": sandbox,
        }),
    );
}

// ==================== 实时输出（`agent:tool-output`）====================

/// 实时输出的窗口上限（字符）与裁剪后保留的尾部长度。
///
/// 与结果侧的上限（`decode::STREAM_CAP` = 1 MB 尾窗）同量级：界面只看得见最后 2000 行，
/// 更早的内容留着没有意义；而**不设上限**时 `cat 大文件` 会把整条流原样推进 webview（§11.117）。
pub(crate) const LIVE_OUTPUT_CAP_CHARS: usize = 1_000_000;
pub(crate) const LIVE_OUTPUT_KEEP_CHARS: usize = 500_000;

/// 裁剪时找行首的最大扫描距离（长行 / base64 时不白扫整个窗口）
const LIVE_OUTPUT_LINE_SCAN: usize = 8192;

/// `agent:tool-output` 的唯一出口 —— **stderr 前缀在这里加**，超过窗口上限时发一帧 `reset`。
///
/// ⚠️ 前缀为什么在 Rust：窗口化要发「整段替换」的帧，那一帧必须是界面**原样显示**的文本；
/// 前缀留在 JS 侧的话，Rust 手里的窗口与界面拼出来的串对不上（§11.117）。
///
/// 消费方约定：`reset: true` = 丢弃此前该 `toolCallId` 的全部实时输出，本帧 `chunk` 是新的起点。
/// 只保留尾部的消费方（CLI TUI 的 `tool_tail`，上限 4000 字符）不处理该字段也安全
/// （窗口的尾部与它已显示的内容相同，截尾后幂等）。
pub(crate) struct LiveOutput {
    /// 已发出的全文（含前缀，窗口化后只留尾部）
    text: String,
    /// 字符数（增量维护：不要每帧 `chars().count()` 一遍 1 MB）
    chars: usize,
}

impl LiveOutput {
    pub(crate) fn new() -> Self {
        Self {
            text: String::new(),
            chars: 0,
        }
    }

    /// 发一段输出。`stream` 只用于装饰（stderr）与排查，`chunk` 必须先解码好。
    pub(crate) fn emit(&mut self, ctx: &NativeToolCtx<'_>, stream: &str, chunk: &str) {
        if chunk.is_empty() {
            return;
        }
        let decorated = if stream == "stderr" {
            format!("[stderr] {chunk}")
        } else {
            chunk.to_string()
        };
        self.text.push_str(&decorated);
        self.chars += decorated.chars().count();
        if self.chars <= LIVE_OUTPUT_CAP_CHARS {
            emit_live(ctx, stream, &decorated, false);
            return;
        }
        // 超窗口：裁到尾部，并把**整个窗口**作为一帧 reset 发出去（界面整段替换）
        trim_live_window(&mut self.text, LIVE_OUTPUT_KEEP_CHARS);
        self.chars = self.text.chars().count();
        emit_live(ctx, stream, &self.text, true);
    }
}

fn emit_live(ctx: &NativeToolCtx<'_>, stream: &str, chunk: &str, reset: bool) {
    let mut payload = json!({
        "sessionId": ctx.session_id,
        "toolCallId": ctx.tool_call_id,
        "stream": stream,
        "chunk": chunk,
    });
    if reset {
        payload["reset"] = json!(true);
    }
    ctx.sink.emit_raw("agent:tool-output", payload);
}

/// 把窗口裁到 `keep` 个字符的尾部，并对齐到行首 + 补 SGR 复位。
///
/// 与前端 `utils/stream-window` 同口径：被丢掉的头部可能停在半行 / 半条转义序列 / 某个颜色里，
/// 从半行开始重放会让第一行错位、颜色串到后面。
fn trim_live_window(text: &mut String, keep: usize) {
    let total = text.chars().count();
    if total <= keep {
        return;
    }
    let cut = text
        .char_indices()
        .nth(total - keep)
        .map(|(idx, _)| idx)
        .unwrap_or(text.len());
    // 往前找最近的行首（找不到 / 太远就按字符位切）
    let start = text[cut..]
        .find('\n')
        .filter(|off| *off <= LIVE_OUTPUT_LINE_SCAN)
        .map(|off| cut + off + 1)
        .unwrap_or(cut);
    let tail = text[start..].to_string();
    text.clear();
    text.push_str("\x1b[0m");
    text.push_str(&tail);
}

/// 终端沙盒运行模式。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SandboxMode {
    On,
    Off,
    Readonly,
}

/// 解析当前沙盒模式：环境变量 VIRLEN_SANDBOX 优先（临时覆盖），
/// 否则回退到 security.sandbox_mode（默认 on）。
pub(crate) fn sandbox_mode(ctx: &NativeToolCtx<'_>) -> SandboxMode {
    if let Ok(v) = std::env::var("VIRLEN_SANDBOX") {
        match v.to_ascii_lowercase().as_str() {
            "off" | "0" | "false" => return SandboxMode::Off,
            "readonly" | "ro" => return SandboxMode::Readonly,
            "on" | "1" | "true" => return SandboxMode::On,
            _ => {}
        }
    }
    match ctx.security.sandbox_mode.to_ascii_lowercase().as_str() {
        "off" | "0" | "false" => SandboxMode::Off,
        "readonly" | "ro" => SandboxMode::Readonly,
        _ => SandboxMode::On,
    }
}
