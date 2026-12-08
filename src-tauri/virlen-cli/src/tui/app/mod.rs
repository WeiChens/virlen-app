//! TUI 模式 —— 内联视口的线程编排（主循环 + 它与引擎的通道）
//!
//! 目录按**职责**分三份（`Chat` 的 `impl` 跨文件合法，字段仍属这里）：
//!
//! | 文件 | 放什么 | 什么时候动它 |
//! |---|---|---|
//! | `mod.rs`（本文件） | `run_tui` / `tui_loop` / `Chat` 结构体 / `submit` / `handle` / `finish_turn` = **线程与回合的生死** | 改通道、改降级/退出、改回合生命周期 |
//! | [`ops`] | 一次已定型选择的**业务执行**（压缩 / 切会话 / 切模型 / 改设置 / 读清单） | 加一条命令要干的活 |
//! | [`commands`] | `Action::Slash` 的**分派**（`Report` 先走，其余按 `Slash` 逐个落地） | 加一个斜杠命令 |
//!
//! ⚠️ 分层是**可执行**的：`tui/tests.rs::app_layers_do_not_leak` 扫描源码，`ops.rs` 出现渲染库路径 /
//! 状态机类型名、或本文件出现业务符号（落库 / 压缩 / 请求组装）就报红。

use crate::session_rt::{
    agents_from_settings, apply_setting, compress_session, current_agent, current_context_tokens,
    default_compress_mode, report_line, save_setting, set_effort, setting_by_key, switch_agent,
    switch_model, CompressError, SessionRuntime,
};
use crate::tui::commands::{
    AgentArg, CompressArg, EffortArg, ModelArg, SessionArg, SettingsArg, Slash, ThemeArg, WorkspaceArg,
};
use crate::tui::keybinds;
use crate::tui::report;
use crate::tui::state::{Action, AgentChoice, Key, SessionChoice, UiEvent, UiState};
use crate::tui::theme;
use crate::EXIT_OK;
use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use virlen_core::agent::bridge::{self, AgentBridgeState};
use virlen_core::agent::cancellation::CancellationToken;
use virlen_core::agent::compress::{self as agent_compress, CompressMode};
use virlen_core::agent::engine::AgentEngine;
use virlen_core::agent::event_sink::EventSink;
use virlen_core::agent::host::HostEnv;
use virlen_core::agent::provider::DefaultProviderFactory;

mod commands;
mod ops;

use super::history::{
    history_lines, resume_hint, session_summary, session_title,
};
use super::plain::run_plain;
use super::sink::UiEventSink;
use super::{files, input, prompt_history, term, Input, POLL, REDRAW_EVERY};

/// 主题候选 + 当前主题名（`main` 下发给状态机的唯一来源：状态机不读文件、也不碰主题表）
pub(crate) fn theme_choices() -> (Vec<String>, String) {
    (
        theme::theme_names().into_iter().map(str::to_string).collect(),
        theme::current_theme_name().to_string(),
    )
}

// ==================== TUI 模式 ====================

/// 一次回合的结果（由 spawned 任务发回主循环）
struct TurnOutcome {
    result: Result<(), String>,
    elapsed_ms: i64,
}

/// 压缩的取消令牌（**跨两个线程共用一个**）
///
/// 为什么需要这层：主循环在 `compress` 上是**阻塞 await**（AI 摘要 = 一次模型调用，可能几十秒），
/// 期间收不到 `act_rx` —— 用户按「停止」时只能由 **TUI 线程**把令牌直接置位，压缩才收得了口。
/// 每轮压缩换一个新令牌（[`Self::reset`]）：否则取消过一次之后，后面每次压缩都会立刻「已取消」。
#[derive(Clone, Default)]
pub(crate) struct CompressCancel(std::sync::Arc<std::sync::Mutex<CancellationToken>>);

impl CompressCancel {
    /// 当前这轮的令牌（要交给 `compress_session` 的那一份）
    fn token(&self) -> CancellationToken {
        match self.0.lock() {
            Ok(t) => t.clone(),
            // 锁中毒：压缩线程已经没了，给一个新鲜令牌（宁可取消失效也不 panic）
            Err(_) => CancellationToken::new(),
        }
    }

    /// 开新一轮：丢掉上一轮的取消状态
    fn reset(&self) {
        if let Ok(mut t) = self.0.lock() {
            *t = CancellationToken::new();
        }
    }

    /// 「停止」：把当前这轮置为已取消（TUI 线程直接调，不等主循环）
    fn cancel(&self) {
        if let Ok(t) = self.0.lock() {
            t.cancel();
        }
    }
}

/// TUI 线程的退出报告
///
/// 退化的原因不在这里传（走 `Action::Degrade(String)` 这条既有通道，主循环从那里读到原因并切模式）；
/// 本枚举只是「怎么退的」的自述。
enum TuiExit {
    /// 用户主动退出（或收到 Shutdown）
    Quit,
    /// 终端连续失败 → 主循环切顺序输出模式
    Degrade,
}

/// 主循环的动作处理结果
enum Flow {
    Continue,
    Quit,
    Degrade(String),
}

pub(crate) async fn run_tui(
    host: &Arc<dyn HostEnv>,
    rt: SessionRuntime,
    out: &mut dyn Write,
    err: &mut dyn Write,
    input: &mut Input<'_>,
) -> i32 {
    let (evt_tx, evt_rx) = mpsc::unbounded_channel::<UiEvent>();
    let (act_tx, mut act_rx) = mpsc::unbounded_channel::<Action>();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();
    // 外置 palette（`<数据根>/cli-theme.json` / `cli-themes/*.json`）必须在**第一帧渲染之前**读入：
    // `theme()` 首次调用就把主题表固定下来（之后再加载也不会进表）。
    theme::load_palettes(&host.data_dir());
    // 键位覆盖（`<数据根>/cli-keybinds.json`）同样必须在第一帧之前装好：
    // 晚一步，第一屏的按键已按默认键位分派了
    let keymap_notes = keybinds::load(&host.data_dir());
    // 输入历史（跨进程 ↑↓）的落盘位置 —— 读写在两端：TUI 线程启动读一次，主循环提交时追加
    let hist_path = prompt_history::path(&host.data_dir());
    // 主循环也要用它（提交时追加）—— 交给 TUI 线程的那份是 clone
    let hist_for_chat = hist_path.clone();
    // 压缩的取消令牌：TUI 线程（按「停止」）与主循环（发起压缩）共用一个
    let compress_cancel = CompressCancel::default();
    let cancel_for_tui = compress_cancel.clone();

    let handle = std::thread::Builder::new()
        .name("virlen-cli-tui".to_string())
        .spawn(move || {
            let entered = term::Tui::enter();
            match entered {
                Ok(tui) => {
                    let _ = ready_tx.send(Ok(()));
                    tui_loop(tui, evt_rx, act_tx, hist_path, cancel_for_tui)
                }
                Err(e) => {
                    // 终端接管失败 → 主循环改用顺序输出模式（不 panic、不留半接管状态）
                    let _ = ready_tx.send(Err(e.to_string()));
                    TuiExit::Degrade
                }
            }
        });
    let Ok(handle) = handle else {
        // 线程都起不来（系统资源耗尽）：与「终端接管失败」同一条退路，不把用户卡在这里
        let _ = writeln!(err, "[chat] 起 TUI 线程失败，改用顺序输出模式");
        return run_plain(host, rt, out, err, input, None).await;
    };

    // 等接管结果（只在这一处阻塞：终端 init 是几个系统调用，TUI 线程已经起来了）
    match ready_rx.recv() {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            let _ = handle.join();
            let _ = writeln!(err, "[chat] 终端接管失败: {}", e);
            return run_plain(host, rt, out, err, input, None).await;
        }
        // TUI 线程没送出接管结果就没了（init 里 panic）—— 同样退回顺序输出模式
        Err(_) => {
            let _ = handle.join();
            let _ = writeln!(
                err,
                "[chat] 终端线程异常退出（详见 {}）",
                term::log_path().display()
            );
            return run_plain(host, rt, out, err, input, None).await;
        }
    }

    let bridge = Arc::new(AgentBridgeState::default());
    let sink: Arc<dyn EventSink> = Arc::new(UiEventSink::new(evt_tx.clone(), bridge.clone()));
    let engine = Arc::new(AgentEngine::with_deps(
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
    ));
    let (turn_tx, mut turn_rx) = mpsc::unbounded_channel::<TurnOutcome>();

    let mut chat = Chat {
        rt,
        engine,
        bridge,
        evt: evt_tx.clone(),
        turns: turn_tx.clone(),
        running: false,
        compressing: false,
        context_tokens: None,
        hist: hist_for_chat,
        compress_cancel,
    };
    // 键位覆盖的冲突 / 配置错误直接进消息区：这类问题不明说，用户只会以为「配了没用」
    if let Some(notes) = keymap_notes {
        for note in notes {
            let _ = evt_tx.send(UiEvent::Notice(note));
        }
    }
    // 续连（`chat --session <id>`）时先把历史窗口显示出来：窗口只含「能铺满一屏」的尾部消息，
    // 更早的在库里，上滑时再分页回补（`Action::LoadOlderHistory`）。
    // 顺序在「已就绪」**之前**：先看见历史，再看见就绪；新会话没有历史 → 什么也不显示。
    chat.push_history_window();
    // 会话元信息只走 `SessionChanged`（header / 输入块元信息行靠它），**不往消息区塞一条
    // 「已就绪 · 会话 … · 模型 … · 工作目录 …」**：那是重复信息，而且会把「无会话首页」顶掉
    // （首页只在 transcript 全空时出现，判定见 `state::UiState::landing`）。
    chat.push_session(chat.rt.messages_total);
    // 设置里的默认压缩方式（`app_settings.contextCompressMode`）→ 选择面板据此标「默认」
    if let Some(m) = default_compress_mode(&chat.rt.settings) {
        let _ = chat.evt.send(UiEvent::DefaultCompressMode(m));
    }
    // 「100% 对应多少」来自 `app_settings.contextWindowTokens`（与桌面端同一键；缺失→默认 200k）
    let window = agent_compress::window_tokens_from_settings(&chat.rt.settings);
    let _ = chat.evt.send(UiEvent::ContextWindowTokens(window));
    // 一上来就把上下文占用推给状态行（续连已有会话时立刻能看到百分比）
    chat.refresh_context().await;
    // 推理强度（输入块元信息行）与侧边栏的会话清单：同样一上来就备好
    chat.push_effort();
    // 主题候选（`/theme` 面板用）：内置三套 + 外置 palette
    chat.push_themes();
    chat.refresh_sessions().await;
    // 工程文件索引（`@` 补全）：扫描是 I/O，放后台阻塞任务；扫完再下发，界面不被卡住
    chat.rescan_files();

    let mut degraded: Option<String> = None;
    loop {
        tokio::select! {
            act = act_rx.recv() => {
                match act {
                    // TUI 线程没了（panic / 被关掉）→ 收摊
                    None => break,
                    Some(a) => match chat.handle(a).await {
                        Flow::Continue => {}
                        Flow::Quit => break,
                        Flow::Degrade(why) => { degraded = Some(why); break }
                    },
                }
            }
            outcome = turn_rx.recv() => {
                if let Some(o) = outcome {
                    chat.finish_turn(o).await;
                }
            }
        }
    }

    // 让 TUI 线程收摊（它自己会恢复终端）；已经在退出路上的情况下这句是无害的空操作
    let _ = chat.evt.send(UiEvent::Shutdown);
    match handle.join() {
        Ok(TuiExit::Quit) => term::log("TUI 线程退出：用户退出"),
        Ok(TuiExit::Degrade) => term::log("TUI 线程退出：降级"),
        // panic 已经把原因写进日志（自装的 panic 钩子）——这里只留一条时间线
        Err(_) => term::log("TUI 线程异常结束（panic），详见本文件上方日志"),
    }

    // 降级：把还在跑的回合**取消**再切模式 —— 否则那个回合的输出会随 TUI 线程一起丢掉
    if degraded.is_some() && chat.running {
        chat.engine.cancel(&chat.rt.session.id);
    }
    let rt = chat.rt;
    match degraded {
        None => {
            let _ = writeln!(err, "[chat] 已退出（会话已保存在库里，可随时续跑）");
            // 会话 id 必须**完整**打出来（状态行里那个只显示前 8 位，不足以续连）
            let _ = writeln!(err, "{}", resume_hint(&rt.session.id));
            EXIT_OK
        }
        Some(why) => {
            let _ = writeln!(
                err,
                "[chat] 终端界面不可用（{}）→ 改用顺序输出模式，会话继续",
                why
            );
            run_plain(host, rt, out, err, input, None).await
        }
    }
}

/// TUI 线程的主循环：**读事件 → 状态机 → 固化 → 绘制**（顺序不能反，见 `term.rs` 措施 #1）
fn tui_loop(
    mut tui: term::Tui,
    mut evt_rx: mpsc::UnboundedReceiver<UiEvent>,
    act_tx: mpsc::UnboundedSender<Action>,
    hist_path: std::path::PathBuf,
    compress_cancel: CompressCancel,
) -> TuiExit {
    let mut st = UiState::new();
    // 输入历史（上一次进程里问过的话）—— ≤ 50 条、几 KB，启动时同步读一次
    let hist = prompt_history::load(&hist_path);
    if !hist.is_empty() {
        st.seed_history(hist);
    }
    let mut keys: Vec<Key> = Vec::new();
    let mut last_draw = Instant::now() - REDRAW_EVERY;
    // resize 后必须**强制重绘一次**：`Terminal::resize` 会清空视口区域（`clear_viewport`），
    // 不在去抖结束时重绘就会在底部留下一块空白。
    let mut need_redraw = true;
    // 性能诊断（T7）：每 60 帧记一行到临时目录的日志（`VIRLEN_CLI_TUI_STATS=1`）
    let stats = std::env::var_os("VIRLEN_CLI_TUI_STATS").is_some();

    let exit = loop {
        // ① 引擎 / 宿主事件（非阻塞全取）
        while let Ok(ev) = evt_rx.try_recv() {
            st.apply(ev);
        }
        // ② 终端事件 —— 必须排在绘制之前：resize 那一下的 `draw` 正是会撞上故障的那次
        keys.clear();
        match input::drain(POLL, &mut keys) {
            Ok(Some((w, h))) => {
                // 诊断日志（%TEMP%\virlen-cli-tui.log）：先记「收到了 resize」再进去抖
                term::log(&format!(
                    "resize {w}x{h} → 进入 300ms 去抖（此期间不碰终端）"
                ));
                tui.note_resize();
                need_redraw = true;
            }
            Ok(None) => {}
            Err(e) => {
                // 读事件失败也算瞬时故障：记日志 + 退避，不退出
                term::log(&format!("读取终端事件失败: {e}"));
                std::thread::sleep(Duration::from_millis(250));
            }
        }
        for k in keys.drain(..) {
            match st.apply_key(k) {
                // 压缩中：主循环此刻**阻塞在压缩上**，收不到 `act_rx` —— 「停止」必须由这里
                // 直接把令牌置位（压缩按「用户取消」收场）；转发动作也只会排在压缩结束后才处理，
                // 那正是「按了没反应」的来源。
                Some(Action::Cancel) if st.compressing() => compress_cancel.cancel(),
                Some(a) => {
                    let _ = act_tx.send(a);
                }
                None => {}
            }
        }
        // 状态机只记「要复制什么 / 攒下了哪几句」，真正干活的是这两行：
        // * 复制 → 写系统剪贴板（Windows 原生，其余平台 OSC52），再把结果**回灌**状态机
        //   （它排队时不知道成败，回显文案只能由动手的那一方给）
        // * 排队提问 → 回合结束后逐条出队，走与手敲回车同一条 `Action::Submit`
        if let Some(job) = st.take_clipboard() {
            let outcome = super::clipboard::copy(&job.text);
            let chars = job.text.chars().count();
            // 直接 `apply`：与收到 `UiEvent::CopyResult` 走同一个解释入口，不必多一条通道
            st.apply(UiEvent::CopyResult {
                chars,
                total: job.total,
                outcome,
                report: job.report,
            });
        }
        // 注意力提示（PJ）：状态机只置位，真正写终端在这里（与剪贴板同一条约定）
        if let Some(title) = st.take_title() {
            term::set_title(&title);
        }
        if let Some(n) = st.take_bell() {
            term::bell(n);
        }
        if let Some(a) = st.take_next_queued() {
            let _ = act_tx.send(a);
        }
        // 上滑到顶 / 内容铺不满一屏 → 向主循环要一页更早的历史（状态机只置位，读库在主循环）
        if let Some(a) = st.take_history_request() {
            let _ = act_tx.send(a);
        }
        st.tick();
        if stats && st.frame() > 0 && st.frame().is_multiple_of(60) {
            term::log(&format!(
                "frame={} rows_builds={} scroll={} max_scroll={} view_rows={}",
                st.frame(),
                st.rows_builds(),
                st.scroll(),
                st.max_scroll(),
                st.view_rows()
            ));
        }
        if st.should_quit {
            break TuiExit::Quit;
        }
        // ③ 尺寸还在变（去抖窗口内）：整轮不碰终端
        if tui.in_debounce() {
            continue;
        }
        // ④ 绘制（有变化就画；resize 后强制一帧；运行中按 100ms 节流画 spinner 与用时）
        let due =
            st.is_dirty() || need_redraw || (st.running() && last_draw.elapsed() >= REDRAW_EVERY);
        if due {
            if let Err(e) = tui.draw(&mut st) {
                let _ = act_tx.send(Action::Degrade(e.clone()));
                break TuiExit::Degrade;
            }
            st.clear_dirty();
            need_redraw = false;
            last_draw = Instant::now();
        }
    };

    tui.restore();
    exit
}

/// 长驻会话的主循环状态：引擎 + 桥 + 与 UI / 回合任务的通道
struct Chat {
    rt: SessionRuntime,
    engine: Arc<AgentEngine>,
    bridge: Arc<AgentBridgeState>,
    evt: mpsc::UnboundedSender<UiEvent>,
    turns: mpsc::UnboundedSender<TurnOutcome>,
    running: bool,
    /// 正在压缩上下文（AI 摘要要一次模型调用，可能持续数秒）
    compressing: bool,
    /// 当前上下文占用（供 `/status` 显示；状态行那份由 UI 侧持有）
    context_tokens: Option<i64>,
    /// 输入历史文件（提交时追加；跨进程 ↑↓ 靠它）
    hist: std::path::PathBuf,
    /// 压缩的取消令牌（与 TUI 线程共用；见 [`CompressCancel`]）
    compress_cancel: CompressCancel,
}

impl Chat {
    fn note(&self, s: impl Into<String>) {
        let _ = self.evt.send(UiEvent::Notice(s.into()));
    }

    fn error(&self, s: impl Into<String>) {
        let _ = self.evt.send(UiEvent::Error(s.into()));
    }

    /// 把会话元信息推给状态行（会话 / 模型 / 工作目录 / 消息数）
    fn push_session(&self, messages: usize) {
        let s = &self.rt.session;
        let _ = self.evt.send(UiEvent::SessionChanged {
            session_id: s.id.clone(),
            title: session_title(s).to_string(),
            model: self.rt.resources.model_id.clone(),
            workspace: self.rt.resources.workspace.clone(),
            messages,
        });
    }

    /// 把主题候选推给状态机（`/theme` 面板的候选；启动时一次、每次切完再一次）
    fn push_themes(&self) {
        let (names, current) = theme_choices();
        let _ = self.evt.send(UiEvent::Themes { names, current });
    }

    /// 把当前会话状态推给 UI（状态行 + 提示）
    fn announce(&self, prefix: &str) {
        self.push_session(self.rt.messages_total);
        self.note(format!(
            "{} · 会话 {} · 模型 {} · 工作目录 {}",
            prefix, self.rt.session.id, self.rt.resources.model_id, self.rt.resources.workspace
        ));
    }

    /// 扫一遍工作目录，把文件索引下发给 `@` 补全
    ///
    /// 放 `spawn_blocking`：递归读目录在大仓库里要几百毫秒，不能占着主循环。
    /// 扫不到（权限 / 巨仓）时下发空表 —— 界面上只是 `@` 不弹浮层，其余一切照旧。
    fn rescan_files(&self) {
        let evt = self.evt.clone();
        let root = std::path::PathBuf::from(&self.rt.resources.workspace);
        tokio::spawn(async move {
            let list = tokio::task::spawn_blocking(move || files::scan(&root))
                .await
                .unwrap_or_default();
            let _ = evt.send(UiEvent::FileIndex(list));
        });
    }

    /// 启动时把「历史窗口」推给状态机（`chat --session <id>` 命中已有会话）。
    ///
    /// 行由 [`history_lines`] 按角色映射成**真消息**（`User` / `Assistant` / 工具行）——
    /// 不再是早先那种 `[你]/[AI]` 一行摘要：用户要看的是对话本身。
    /// 窗口外的更早历史靠上滑回补（[`Action::LoadOlderHistory`]）。
    fn push_history_window(&self) {
        let lines = history_lines(&self.rt.messages);
        if lines.is_empty() {
            return;
        }
        let _ = self.evt.send(UiEvent::SessionOpened {
            history: lines,
            has_more: self.rt.history_more,
        });
    }

    async fn finish_turn(&mut self, o: TurnOutcome) {
        self.running = false;
        let (ok, error) = match o.result {
            Ok(()) => (true, None),
            Err(e) => (false, Some(e)),
        };
        let _ = self.evt.send(UiEvent::RunFinished {
            ok,
            error,
            elapsed_ms: o.elapsed_ms,
        });
        // 回合结束后刷新上下文占用（此时库里已有本轮的 usage）
        self.refresh_context().await;
        // 新会话首回合后尝试 AI 标题（失败保持首行标题）；成功则同步状态行
        if self.rt.generate_title_if_needed().await.is_some() {
            self.push_session(self.rt.messages_total);
        }
        // 标题 / 时间变了 → 侧边栏跟上（首次提交后这条会话才真正入库）
        self.refresh_sessions().await;
    }

    async fn handle(&mut self, a: Action) -> Flow {
        match a {
            Action::Quit => {
                if self.running {
                    self.engine.cancel(&self.rt.session.id);
                }
                Flow::Quit
            }
            Action::Degrade(why) => Flow::Degrade(why),
            Action::Cancel => {
                if self.running {
                    self.engine.cancel(&self.rt.session.id);
                    self.note("[cancel] 已请求取消当前回合");
                } else if self.compressing {
                    // 防御：正常路径下 TUI 线程已经直接置位（主循环此刻正 blocked 在压缩上）
                    self.compress_cancel.cancel();
                    self.note("[cancel] 已请求取消压缩");
                }
                Flow::Continue
            }
            Action::Reply {
                request_id,
                payload,
            } => {
                // 交互回执必须发（未知类型也答过；见文件头）
                bridge::handle_user_interaction_response(&self.bridge, &request_id, payload).await;
                Flow::Continue
            }
            Action::Submit(text) => {
                self.submit(text).await;
                Flow::Continue
            }
            Action::Slash(cmd) => {
                self.dispatch(cmd).await;
                Flow::Continue
            }
            Action::Compress(mode) => {
                self.compress(mode).await;
                Flow::Continue
            }
            Action::SwitchSession(id) => {
                self.switch_session(&id).await;
                Flow::Continue
            }
            // 上滑到顶 / 内容铺不满一屏 → 回补一页更早的历史（分页读库，不阻塞 UI）
            Action::LoadOlderHistory => {
                self.load_older_history().await;
                Flow::Continue
            }
            Action::SwitchModel { provider_id, model } => {
                self.switch_model_to(&provider_id, &model).await;
                Flow::Continue
            }
            // `/agent` 面板选中：与 `/agent <id>` 同一条链（配置读 / 工具白名单 / 落库都在 ops）
            Action::SwitchAgent(id) => {
                self.switch_agent_to(&id).await;
                Flow::Continue
            }
            Action::SetTheme(name) => {
                self.set_theme_to(&name);
                Flow::Continue
            }
            Action::SetEffort(value) => {
                self.set_effort(value).await;
                Flow::Continue
            }
            Action::SetSetting { key, value } => {
                self.set_setting_from_panel(&key, value).await;
                Flow::Continue
            }
            // `/delete` 两段式确认后的真删（产品 PK）
            Action::DeleteSession => {
                self.delete_current_session().await;
                Flow::Continue
            }
        }
    }

    async fn submit(&mut self, prompt: String) {
        if self.running {
            // UI 侧也会拦（`state::submit_input`）—— 这里只是兜底，不改变状态
            self.error("上一个回合还没结束（Esc 可取消），该输入已忽略");
            return;
        }
        // 落盘输入历史（跨进程 ↑↓）：写失败只记日志，不影响本回合
        if let Err(e) = prompt_history::append(&self.hist, &prompt) {
            term::log(&format!("输入历史写入失败: {e}"));
        }
        let messages = match self.rt.turn_messages(&prompt).await {
            Ok(m) => m,
            Err(e) => {
                self.error(format!("错误: {}", e));
                // 回合没起来：让 UI 回到空闲（它提交时已把自己标成「运行中」）
                let _ = self.evt.send(UiEvent::RunFinished {
                    ok: false,
                    error: None,
                    elapsed_ms: 0,
                });
                return;
            }
        };
        let options = self.rt.send_options(messages);
        self.running = true;
        let engine = self.engine.clone();
        let tx = self.turns.clone();
        // 回合 spawn 出去：主循环还要继续处理 Esc / 新输入（见文件头「线程与任务」）
        tokio::spawn(async move {
            let started = virlen_core::telemetry::now_ms();
            let result = engine.send_message(options).await;
            let _ = tx.send(TurnOutcome {
                result,
                elapsed_ms: virlen_core::telemetry::now_ms() - started,
            });
        });
    }
}
