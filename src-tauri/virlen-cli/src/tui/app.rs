//! TUI 模式 —— 内联视口的线程编排（主循环 + 它与引擎的通道）
//!
//! 三件事收在这里，因为它们的生命周期是**同一个**（`run_tui` 进、`tui_loop` 出、`Chat` 常驻）：
//!
//! | 角色 | 线程 | 职责 |
//! |---|---|---|
//! | `tui_loop` | TUI 线程 | **读事件 → 状态机 → 固化 → 绘制**（顺序不能反，见 `term.rs` 措施 #1） |
//! | `Chat` | 主循环 | 引擎 + 桥 + 通道；一次回合一个 spawned 任务 |
//! | `run_tui` | 调用方 | 接管终端、起线、receive 结果；失败超阈值则**降级**回顺序输出模式 |

use crate::session_rt::{
    apply_setting, compress_session, current_context_tokens, default_compress_mode, report_line,
    save_setting, set_effort, setting_by_key, switch_model, CompressError, SessionRuntime,
};
use crate::tui::commands::{CompressArg, ModelArg, SessionArg, SettingsArg, Slash, UsageArg};
use crate::tui::state::{Action, Key, SessionChoice, UiEvent, UiState};
use crate::usage;
use crate::EXIT_OK;
use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use virlen_core::agent::bridge::{self, AgentBridgeState};
use virlen_core::agent::compress::{self as agent_compress, CompressMode};
use virlen_core::agent::engine::AgentEngine;
use virlen_core::agent::event_sink::EventSink;
use virlen_core::agent::host::HostEnv;
use virlen_core::agent::provider::DefaultProviderFactory;

use super::history::{
    history_lines, resume_hint, session_summary, session_title, SESSION_LIST_MAX, SIDEBAR_LIST_MAX,
};
use super::plain::{run_plain, status_text};
use super::sink::UiEventSink;
use super::{commands, files, input, prompt_history, term, Input, POLL, REDRAW_EVERY};

/// `/usage all` 的默认时间窗（14 天）：整个账本按天铺开会把消息区刷满
const USAGE_ALL_WINDOW_MS: i64 = 14 * 24 * 3_600_000;

// ==================== TUI 模式 ====================

/// 一次回合的结果（由 spawned 任务发回主循环）
struct TurnOutcome {
    result: Result<(), String>,
    elapsed_ms: i64,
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
    // 输入历史（跨进程 ↑↓）的落盘位置 —— 读写在两端：TUI 线程启动读一次，主循环提交时追加
    let hist_path = prompt_history::path(&host.data_dir());
    // 主循环也要用它（提交时追加）—— 交给 TUI 线程的那份是 clone
    let hist_for_chat = hist_path.clone();

    let handle = std::thread::Builder::new()
        .name("virlen-cli-tui".to_string())
        .spawn(move || {
            let entered = term::Tui::enter();
            match entered {
                Ok(tui) => {
                    let _ = ready_tx.send(Ok(()));
                    tui_loop(tui, evt_rx, act_tx, hist_path)
                }
                Err(e) => {
                    // 终端接管失败 → 主循环改用顺序输出模式（不 panic、不留半接管状态）
                    let _ = ready_tx.send(Err(e.to_string()));
                    TuiExit::Degrade
                }
            }
        })
        .expect("起 TUI 线程失败");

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
    };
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
            if let Some(a) = st.apply_key(k) {
                let _ = act_tx.send(a);
            }
        }
        // 状态机只记「要复制什么 / 攒下了哪几句」，真正干活的是这两行：
        // * `/copy` → OSC52 写剪贴板（与画帧共用 stdout，但 OSC52 不移动光标）
        // * 排队提问 → 回合结束后逐条出队，走与手敲回车同一条 `Action::Submit`
        if let Some(text) = st.take_clipboard() {
            term::osc52_copy(&text);
        }
        if let Some(a) = st.take_next_queued() {
            let _ = act_tx.send(a);
        }
        // 上滑到顶 / 内容铺不满一屏 → 向主循环要一页更早的历史（状态机只置位，读库在主循环）
        if let Some(a) = st.take_history_request() {
            let _ = act_tx.send(a);
        }
        st.tick();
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

    /// 把当前会话状态推给 UI（状态行 + 提示）
    fn announce(&self, prefix: &str) {
        self.push_session(self.rt.messages_total);
        self.note(format!(
            "{} · 会话 {} · 模型 {} · 工作目录 {}",
            prefix, self.rt.session.id, self.rt.resources.model_id, self.rt.resources.workspace
        ));
    }

    /// 刷新「当前上下文占用」（读数尾窗；口径在 core `compress::context_tokens`）
    ///
    /// 为什么读库而不是用事件里的 usage：引擎是「先落库再 emit」，所以回合结束时库里
    /// 已经有带 `usage` 的助手消息 —— 与桌面端 token 环是同一个口径。
    async fn refresh_context(&mut self) {
        let tokens = current_context_tokens(&self.rt).await;
        self.context_tokens = tokens;
        let _ = self.evt.send(UiEvent::ContextUsage { tokens });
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

    /// 压缩上下文（方式已选定）。
    ///
    /// 为什么直接 `await`（不 spawn）：压缩是「一次性、无中间事件」的操作，
    /// 主循环等它即可 —— TUI 线程是独立的，照样在画 spinner 与「正在压缩」提示；
    /// 期间的按键会排在通道里，压缩结束后按原语义处理（输入已被状态机拦住）。
    async fn compress(&mut self, mode: CompressMode) {
        if self.running || self.compressing {
            self.error("正在运行或压缩中，请稍候");
            return;
        }
        self.compressing = true;
        let _ = self.evt.send(UiEvent::Compressing(true));
        self.note(format!(
            "正在压缩上下文（{}）…（AI 摘要需一次模型调用，请稍候）",
            mode.label()
        ));
        let result = compress_session(&mut self.rt, mode).await;
        self.compressing = false;
        let _ = self.evt.send(UiEvent::Compressing(false));
        match result {
            Ok(report) => {
                // 消息条数变了（多了一条 summary）→ 同步状态行
                self.rt.messages_total = report.message_count;
                self.push_session(report.message_count);
                self.context_tokens = Some(report.after);
                let _ = self.evt.send(UiEvent::ContextUsage {
                    tokens: Some(report.after),
                });
                let window = agent_compress::window_tokens_from_settings(&self.rt.settings);
                self.note(report_line(&report, window));
            }
            // 被闸拦下（上下文充裕 / 没有用量数据）：**提示**而不是报错
            Err(CompressError::Skipped(m)) => {
                self.note(m);
                self.refresh_context().await;
            }
            Err(e @ CompressError::Failed(_)) => {
                self.error(format!("压缩失败: {}", e.message()));
                self.refresh_context().await;
            }
        }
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
                self.slash(cmd).await;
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
            Action::SetEffort(value) => {
                self.set_effort(value).await;
                Flow::Continue
            }
            Action::SetSetting { key, value } => {
                self.set_setting_from_panel(&key, value).await;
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

    async fn slash(&mut self, cmd: Slash) {
        match cmd {
            Slash::Help => self.note(commands::help_text()),
            Slash::Exit => {} // 退出由 UI 侧直接处理（它已经发了 Action::Quit）
            Slash::Status => self.note(status_text(&self.rt, self.context_tokens)),
            Slash::Unknown(c) => self.note(format!("未知命令: /{}（/help 查看）", c)),
            Slash::Compress(arg) => match arg {
                // 防御分支：正常路径下「方式已定」由状态机直接发 `Action::Compress`，
                // 不会绕到这里（`submit_input`）。留着它不影响正确性，也避免将来多一个
                // 生产者时静默丢动作。
                CompressArg::Mode(m) => self.compress(m).await,
                CompressArg::Ask => self.note("用法: /compress [ai|raw]（不带参数会弹出选择面板）"),
                CompressArg::Invalid(name) => self.note(format!(
                    "未知压缩方式: {}（可用：ai = AI 摘要 / raw = 正文压缩）",
                    name
                )),
            },
            Slash::New => {
                if self.running || self.compressing {
                    self.error("忙时不能切会话（等当前操作结束）");
                    return;
                }
                match self.rt.activate(None).await {
                    Ok(()) => {
                        // transcript 整块清空：旧内容属于**上一个**会话，留着会和新建后的内容读串
                        // （与 `switch_session` 同一条口径；新建的会话没有历史，给空表）。
                        // 随后那一句「已新建会话」就落在空消息区里，不会再看到上段的尾巴。
                        let _ = self.evt.send(UiEvent::SessionOpened {
                            history: Vec::new(),
                            has_more: false,
                        });
                        self.announce("已新建会话");
                        self.refresh_context().await;
                        self.push_effort();
                        self.refresh_sessions().await;
                    }
                    Err(e) => self.error(format!("新建会话失败: {}", e)),
                }
            }
            Slash::Model(arg) => match arg {
                // TUI 里不带参数 = **弹面板**（顺序输出模式仍打印清单，见 `plain.rs`）
                ModelArg::List => {
                    let _ = self.evt.send(UiEvent::ModelChoices {
                        groups: self.rt.resources.model_groups.clone(),
                        current: self.rt.resources.model_id.clone(),
                    });
                }
                // 命令行只能给模型名：按「当前 Provider」解释（跨供应商请用面板）
                ModelArg::Set(id) => {
                    let provider_id = self.rt.resources.provider.provider_id.clone();
                    self.switch_model_to(&provider_id, &id).await
                }
            },
            // `/effort` 正常由状态机直接处理（弹面板 / 直写都产生 `Action::SetEffort`）；
            // 走到这里只可能是将来多了一个生产者
            Slash::Effort(_) => self.note("推理强度由界面直接处理（没收到档位）"),
            // 浏览 / 切换会话（与 `/new` 同一道忙闸：切会话会重建资源与系统提示词）
            Slash::Sessions(arg) => match arg {
                SessionArg::Pick => self.session_choices().await,
                SessionArg::Switch(id) => self.switch_session(&id).await,
            },
            // 用量账本：只读 `usage_ledger`，与 `usage` 子命令共用同一份渲染
            Slash::Usage(arg) => self.usage_report(arg).await,
            // `/copy` 全在 UI 侧完成（状态机已处理）；走到这里只可能是将来多了一个生产者
            Slash::Copy(_) => self.note("/copy 由界面直接处理（没收到可复制的文本）"),
            // 设置：清单 / 面板（不带参数）与直写（`/settings <键> <值>`）
            Slash::Settings(arg) => match arg {
                SettingsArg::List => self.push_settings(None).await,
                SettingsArg::Set { key, value } => {
                    let outcome = apply_setting(&mut self.rt, &key, &value).await;
                    match outcome {
                        Ok(msg) => {
                            self.note(msg);
                            // 状态行 / 压缩面板立刻跟上（其余项的消费方每回合现读 `rt.settings`）
                            self.announce_setting(&key);
                        }
                        Err(e) => self.note(e),
                    }
                }
                SettingsArg::MissingValue(key) => self.note(format!(
                    "用法: /settings {} <值>（不带参数则弹出设置面板；可改项见 /help）",
                    key
                )),
            },
        }
    }

    /// 把 `app_settings` 的当前快照推给 UI（状态机据此开设置面板）
    ///
    /// 为什么**读库**而不是用 `rt.settings`：桌面端可能刚改过配置 —— 面板要显示的是「现在库里是什么」
    /// （用户正是在排查「为什么桌面端改了 CLI 没变」）。读失败才退回内存快照。
    async fn push_settings(&mut self, focus: Option<&str>) {
        match self.rt.db.settings.get_all().await {
            Ok(values) => {
                // 内存快照同步：状态行 / 压缩闸 / `/status` 都读它
                self.rt.settings = values.clone();
                let _ = self.evt.send(UiEvent::Settings {
                    values,
                    focus: focus.map(str::to_string),
                });
            }
            Err(e) => self.error(format!("读取配置失败: {}（用的是本次启动时的快照）", e)),
        }
    }

    /// 设置写完后让 UI 侧读的那几份派生值跟上
    ///
    /// 只有两项需要：上下文窗口（状态行百分比 + 压缩闸）与默认压缩方式（`/compress` 面板的预选）。
    /// 其余项要么在 `save_setting` 里直接改了 `resources`，要么消费方每回合现读 `rt.settings`。
    fn announce_setting(&self, key: &str) {
        match key {
            "contextWindowTokens" => {
                let window = agent_compress::window_tokens_from_settings(&self.rt.settings);
                let _ = self.evt.send(UiEvent::ContextWindowTokens(window));
            }
            "contextCompressMode" => {
                let mode = default_compress_mode(&self.rt.settings);
                if let Some(m) = mode {
                    let _ = self.evt.send(UiEvent::DefaultCompressMode(m));
                }
            }
            _ => {}
        }
    }

    /// 设置面板里选中了一个值：写库 → 回显 → 用新快照重开面板（停在刚改的那一项）
    ///
    /// 失败也要重开：否则面板关了、错误一闪而过，用户以为改成功了。
    async fn set_setting_from_panel(&mut self, key: &str, value: serde_json::Value) {
        let Some(def) = setting_by_key(key) else {
            self.error(format!("未知设置项: {}", key));
            return;
        };
        match save_setting(&mut self.rt, def, value).await {
            Ok(msg) => {
                self.note(msg);
                self.announce_setting(def.key);
            }
            Err(e) => self.error(e),
        }
        self.push_settings(Some(def.key)).await;
    }

    /// `/usage`：本会话（按类型分桶）/ 全部会话（**最近 14 天**按天分桶）
    ///
    /// 为什么「全部」要带窗口：真账本按天铺开是几十行（实测 35+ 行 / 几百条流水），
    /// 会把消息区整个刷满 —— 看趋势 14 天已经够了，要看全部请用 `virlen-cli usage`。
    async fn usage_report(&mut self, arg: UsageArg) {
        let opts = match arg {
            UsageArg::Session => usage::UsageOptions {
                session: Some(self.rt.session.id.clone()),
                group_by: "kind".to_string(),
                ..Default::default()
            },
            UsageArg::All => usage::UsageOptions {
                from: Some(virlen_core::telemetry::now_ms() - USAGE_ALL_WINDOW_MS),
                ..Default::default()
            },
            UsageArg::Invalid(name) => {
                // 不静默退回默认范围：「本会话」与「全部会话」差得远，猜错会让用户拿错数
                self.note(format!(
                    "未知统计范围: {}（不带参数 = 本会话；all = 全部会话）",
                    name
                ));
                return;
            }
        };
        match usage::report_for(&self.rt.db, &opts).await {
            Ok(text) => self.note(text),
            Err(e) => self.error(e),
        }
    }

    /// 切模型（`/model <id>` 与面板选中共用）—— 校验 → 改内存 → 落库都在 `session_rt`
    async fn switch_model_to(&mut self, provider_id: &str, model: &str) {
        // 与切会话同一道忙闸：本回合的 `send_options` 已经拍下旧模型，此时改会让人以为
        // 「这句是用新模型跑的」（实际不是）——不如直接拦住。
        if self.running || self.compressing {
            self.error("忙时不能切模型（等当前回合结束）");
            return;
        }
        // 先把结果取出来（而不是在 match 的 scrutinee 里 await）：
        // scrutinee 里的临时变量活到整个 match 结束，会让下面的 `self.*` 借不到。
        let outcome = switch_model(&mut self.rt, provider_id, model).await;
        match outcome {
            Ok(msg) => {
                // 模型换了 → 状态行要立刻跟上（`SessionChanged` 带回 model 字段）；
                // 跨越 Provider 时档位表也变了 → 输入块元信息行的强度跟着重发
                self.push_session(self.rt.messages_total);
                self.push_effort();
                self.note(msg);
            }
            // 校验不过（模型不在 Provider 的 models 里）→ 给出可选清单，不静默换
            Err(e) => self.error(e),
        }
    }

    /// 设置推理强度（输入块元信息行里点「强度」→ 面板选中）
    async fn set_effort(&mut self, value: Option<String>) {
        if self.running || self.compressing {
            self.error("忙时不能切推理强度（等当前回合结束）");
            return;
        }
        let outcome = set_effort(&mut self.rt, value).await;
        match outcome {
            Ok(msg) => {
                self.push_effort();
                self.note(msg);
            }
            Err(e) => self.error(e),
        }
    }

    /// 把会话的推理强度（会话覆盖 / Provider 默认 / 档位）推给 UI
    ///
    /// 三份一起发：输入块显示生效值、面板要列出全部档位并标出当前那一档。
    fn push_effort(&self) {
        let _ = self.evt.send(UiEvent::ReasoningEffort {
            current: self.rt.session.params.reasoning_effort.clone(),
            default: self.rt.resources.reasoning_effort.clone(),
            levels: self.rt.resources.reasoning_effort_levels.clone(),
        });
    }

    /// 侧边栏的会话清单（读库 → 下发）
    ///
    /// 与 `/sessions` 的面板**同一条**取数逻辑（[`Self::load_session_choices`]），
    /// 只是这里不弹面板：侧边栏是常驻的，弹面板反而打扰。
    async fn refresh_sessions(&self) {
        // 侧边栏比 `/sessions` 面板列得多：它能滚，面板不能（面板只有 ↑↓ 与搜索）
        match self.load_session_choices(SIDEBAR_LIST_MAX).await {
            Ok(choices) => {
                let _ = self.evt.send(UiEvent::SessionList(choices));
            }
            // 侧边栏是辅助区：读不到就保持上一份，不往消息区丢错误
            Err(e) => crate::tui::term::log(&format!("读取会话清单失败（侧边栏）: {e}")),
        }
    }

    /// 会话清单（面板与侧边栏共用一份取数与排序；`max` = 各自的上限）
    async fn load_session_choices(&self, max: usize) -> Result<Vec<SessionChoice>, String> {
        let all = self
            .rt
            .db
            .repo
            .list_sessions()
            .await
            .map_err(|e| format!("读取会话失败: {}", e))?;
        let now = virlen_core::telemetry::now_ms();
        Ok(all
            .iter()
            .take(max)
            .map(|s| SessionChoice {
                id: s.id.clone(),
                label: session_summary(
                    session_title(s),
                    &s.model_id,
                    s.updated_at,
                    now,
                    s.id == self.rt.session.id,
                ),
                title: session_title(s).to_string(),
                current: s.id == self.rt.session.id,
            })
            .collect())
    }

    /// 把「最近使用的会话」推给 UI（`/sessions` 不带参数）—— 面板由状态机开，这里只负责读库
    ///
    /// 读失败不静默：用户敲了命令却什么也没发生是最难排查的一类体验。
    async fn session_choices(&self) {
        // 顺序 = 库给的 `updated_at` 降序（最近用过的在上）：面板初始高亮只认「当前」，
        // 但不改顺序 —— 用户扫的还是「最近用过的那几个」
        match self.load_session_choices(SESSION_LIST_MAX).await {
            Ok(choices) => {
                let _ = self.evt.send(UiEvent::SessionChoices(choices));
            }
            Err(e) => self.error(e),
        }
    }

    /// 切到另一个会话：与 `/new` 同一条入口（`SessionRuntime::activate`），只是多了历史窗口。
    ///
    /// transcript **整块换成**新会话的历史窗口 —— 旧的属于上一个会话，留在屏幕上会读串。
    async fn switch_session(&mut self, id: &str) {
        if self.running || self.compressing {
            self.error("忙时不能切会话（等当前操作结束）");
            return;
        }
        if id == self.rt.session.id {
            self.note("已经在这个会话里");
            return;
        }
        let outcome = self.rt.activate(Some(id)).await;
        match outcome {
            Ok(()) => {
                let history = history_lines(&self.rt.messages);
                let has_more = self.rt.history_more;
                let _ = self.evt.send(UiEvent::SessionOpened { history, has_more });
                self.push_session(self.rt.messages_total);
                let total = self.rt.messages_total;
                self.note(if has_more {
                    format!(
                        "已切换到会话: {}（共 {} 条消息，已加载最新一批；上滚加载更早的）",
                        session_title(&self.rt.session),
                        total
                    )
                } else {
                    format!(
                        "已切换到会话: {}（{} 条消息）",
                        session_title(&self.rt.session),
                        total
                    )
                });
                self.refresh_context().await;
                self.push_effort();
                self.refresh_sessions().await;
                // 工作目录变了 → 文件索引跟着重扫（`@` 补全不能还指向上一个工程）
                self.rescan_files();
            }
            Err(e) => self.error(format!("切换会话失败: {}", e)),
        }
    }

    /// 向上回补一页更早的历史（`Action::LoadOlderHistory`）
    ///
    /// 失败也要回一条 `HistoryPrepended`（空行 + `more = false`）：否则状态机永远停在
    /// 「加载中」，之后再滑到顶也不会再请求 —— 而用户看到的只是「上滚没反应」。
    async fn load_older_history(&mut self) {
        match self.rt.load_older_history().await {
            Ok(msgs) => {
                let lines = history_lines(&msgs);
                let _ = self.evt.send(UiEvent::HistoryPrepended {
                    lines,
                    more: self.rt.history_more,
                });
            }
            Err(e) => {
                let _ = self.evt.send(UiEvent::HistoryPrepended {
                    lines: Vec::new(),
                    more: false,
                });
                self.error(e);
            }
        }
    }
}
