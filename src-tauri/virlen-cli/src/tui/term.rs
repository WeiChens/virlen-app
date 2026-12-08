//! 终端接管与恢复 —— raw mode + **备用屏（alt-screen）**、重试退避、降级判定。
//!
//! Windows 上改窗口尺寸期间 conhost 会让 `CONOUT$` 查询/写入短暂失败（`os error 233`），约
//! 0.25–5s 自愈，而 `draw` / `size` 都走这条路径。真的崩是因为我们把瞬时失败当致命错误、退出路径
//! `println!` 再失败 → panic → abort。故四条措施：
//! 1. **resize 去抖**：收到 resize 后 300ms 内不碰终端，调用方须把读事件排在绘制之前；
//! 2. **退避重试**：`draw` / `size` 失败先记日志 + 退避 250ms 重试；
//! 3. **禁止 `println!`**：输出走 `writeln!` 且忽略错误；自装 panic 钩子先把消息与 backtrace 落盘；
//! 4. **降级**：连续失败超阈值（20 × 250ms ≈ 5s）→ 返回 `Err`，调用方切顺序输出模式。
//!
//! ⚠️ 形态从「内联视口 + 把正文固化进终端原生滚动区」改成了**备用屏全屏**（对齐 opencode 的观感）：
//! 代价是退出后终端里不留正文（备用屏恢复后回到进入前的屏幕），滚动完全由 `view` 自己算；
//! 换来的是能做「整屏一帧」的布局（header / 可滚动消息区 / 输入块 / 浮层），也不会再有
//! 「固化分块 / 宽字符 continuation / 视口高度写死」那一堆内联视口专属的坑。
//!
//! ⚠️ **鼠标捕获**（`EnableMouseCapture`）与备用屏同进同退，四处必须一一对应，漏一处就会把
//! 终端留在「鼠标被程序占着」的状态（现象：退出后终端里选不了字、滚轮不滚回滚区，只能等下次
//! 前台进程重设或重置终端）：
//! 1. `enter()` 里与 `EnterAlternateScreen` 同一条 `execute!`；
//! 2. `enter()` 失败的回滚（[`rollback_terminal_modes`]）；
//! 3. `restore()`（正常退出 **和** 降级共用）；
//! 4. `install_panic_hook()`（panic 时不走 `restore()`）。
//!
//! 后三条统一走 [`leave_terminal_modes`]，收敛成一份序列。
//!
//! 开了捕获后滚轮不再滚终端自己的回滚区（备用屏本来也没有回滚区），而是变成 `Event::Mouse`
//! 交给状态机 → `Key::WheelUp/WheelDown(列, 行)`（见 `input.rs::map_mouse`；**带坐标**是为了
//! 按指针位置分流：侧边栏上翻会话清单 / 主区上翻消息）。
//!
//! 左键同理：`Down` → `Key::Click`（点可点区域 / 选区起点）、`Drag` → `Key::Drag`、
//! `Up` → `Key::Release`（松手即复制选区）。代价是**终端自己的拖选不再生效**（鼠标事件全被程序
//! 收走）—— 所以界面里自己实现了「拖选 → 高亮 → OSC52 写剪贴板」（与 opencode 同一条路），
//! 真要用终端原生选区可以按住 `Shift` 拖（Windows Terminal / conhost 都支持这个绕行）。
//!
//! ⚠️ `EnableMouseCapture` 在两个平台上是**两种完全不同的东西**（读 crossterm 0.29 源码确认）：
//! * **Windows**：`is_ansi_code_supported() = false` → 走 `execute_winapi`，即把控制台输入模式
//!   改成 `ENABLE_MOUSE_INPUT | ENABLE_WINDOW_INPUT | ENABLE_EXTENDED_FLAGS`（**不写任何转义序列**），
//!   关闭时恢复「enable 那一刻」的整字 mode。所以：`DisableMouseCapture` 必须在
//!   `disable_raw_mode()` **之前**跑（否则刚恢复的 cooked 模式又被改回 raw），且 `ENABLE_WINDOW_INPUT`
//!   仍开着 → resize 事件不受影响。
//! * **Unix**：写 `?1000h ?1002h ?1003h ?1015h ?1006h`（含 `?1003` 全量移动），关时逐条反向。
//!   这意味着**鼠标在窗口上滑动就会持续产生事件**（Windows 的控制台只在按住键时送移动），
//!   它们全在 `input.rs` 被丢掉：一次 `drain` 批量读完，不产生绘制，也就不拖慢循环。

use crate::tui::state::UiState;
use crate::tui::view;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::cursor;
use ratatui::crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::{DefaultTerminal, Terminal};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::Once;
use std::time::{Duration, Instant};

/// resize 去抖窗口：这段时间内完全不碰终端
const DEBOUNCE: Duration = Duration::from_millis(300);
/// 单次失败后的退避
const BACKOFF: Duration = Duration::from_millis(250);
/// 连续失败上限（20 × 250ms ≈ 5s）→ 降级
const MAX_FAILS: u32 = 20;

/// 诊断日志（崩溃 / 失败 / 恢复都记这里）。
///
/// 放**临时目录**而不是数据目录：数据目录可能不可写，而这条日志恰恰要在"什么都可能坏"的时候可用。
pub(crate) fn log_path() -> PathBuf {
    std::env::temp_dir().join("virlen-cli-tui.log")
}

/// 记一行日志（**永远忽略错误** —— 日志写不进去也不能影响主流程）
pub(crate) fn log(msg: &str) {
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path())
    {
        let ts = chrono::Local::now().format("%H:%M:%S%.3f");
        let _ = writeln!(f, "[{}] {}", ts, msg);
    }
}

/// 退出时要关掉的终端模式（顺序见 [`leave_plan`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ModeOp {
    MouseOff,
    AltScreenOff,
    PasteOff,
    CursorShow,
}

/// 退出序列 —— **纯函数**，所以能跨平台断言顺序
///
/// ⚠️ `MouseOff` 必须第 0 位：Windows 上它恢复的是「`EnableMouseCapture` 那一刻」的 console mode
/// （那时已经是 raw），所以必须赶在 `disable_raw_mode()` **之前**跑；而 `disable_raw_mode()` 在
/// 调用方（[`Tui::restore`] / panic 钩子）里，两个平台都一样。
pub(crate) fn leave_plan() -> [ModeOp; 4] {
    [
        ModeOp::MouseOff,
        ModeOp::AltScreenOff,
        ModeOp::PasteOff,
        ModeOp::CursorShow,
    ]
}

/// 关掉与备用屏同进的那几样外设模式（退出 / 回滚 / panic 共用同一份）。
///
/// 两处顺序都是有原因的，别按好看改：
/// * `DisableMouseCapture` **单独一条** `execute!` 且排在最前：Windows 上它恢复的是
///   「`EnableMouseCapture` 那一刻」的 console mode（那时已经是 raw 模式了），因此必须赶在
///   `disable_raw_mode()` **之前**跑 —— 反过来的话，它会把刚刚恢复的 cooked 模式又改回 raw。
///   单独一条是为了「它失败时不连裂后面几条」（没人 enable 过时它会返回 Err，因
///   `original_console_mode` 未初始化）。
/// * 其余几条保持原顺序：离开备用屏 → 关粘贴 → 显示光标。
fn leave_terminal_modes(out: &mut impl Write) {
    for op in leave_plan() {
        match op {
            ModeOp::MouseOff => {
                let _ = execute!(out, DisableMouseCapture);
            }
            ModeOp::AltScreenOff => {
                let _ = execute!(out, LeaveAlternateScreen);
            }
            ModeOp::PasteOff => {
                let _ = execute!(out, DisableBracketedPaste);
            }
            ModeOp::CursorShow => {
                let _ = execute!(out, cursor::Show);
            }
        }
    }
    // 窗口标题也在这一份里写回：退出 / 降级 / panic 三条路径共用它（PJ）
    let _ = write!(out, "{}", restore_title_sequence());
}

/// `enter()` 失败时的回滚：与 [`leave_terminal_modes`] 同口径，但没有「显示光标」那一步（还没画过任何东西）。
fn rollback_terminal_modes(out: &mut impl Write) {
    let _ = execute!(out, DisableMouseCapture);
    let _ = execute!(out, LeaveAlternateScreen, DisableBracketedPaste);
}

/// 措施 #3：自装 panic 钩子。
///
/// 这样无论谁 panic：先恢复终端 → 再把消息 + backtrace 落盘。
/// 只装一次（进程级）：重复装会把自己的钩子串成一条链，日志重复且难读。
fn install_panic_hook() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            // 绝对不能 println!/eprintln!（stdout 可能正是坏掉的那个）→ 一律 writeln! 并忽略错误
            let mut out = io::stdout();
            // ⚠️ 先关鼠标捕获、再关 raw mode（顺序见 [`leave_terminal_modes`]）
            leave_terminal_modes(&mut out);
            let _ = disable_raw_mode();
            log(&format!(
                "!!! PANIC: {info}\n!!! BACKTRACE:\n{}",
                std::backtrace::Backtrace::force_capture()
            ));
            prev(info);
        }));
    });
}

/// 终端句柄（进入 = 备用屏 + raw mode；离开 = 恢复）
pub(crate) struct Tui {
    terminal: DefaultTerminal,
    quiet_until: Option<Instant>,
    fails: u32,
}

impl Tui {
    /// 接管终端。失败时已经把 raw mode / 备用屏回滚（不留"半接管"状态）。
    pub(crate) fn enter() -> io::Result<Self> {
        install_panic_hook();
        enable_raw_mode()?;
        // **启用 bracketed paste**：不开时粘贴的多行文本会变成一串 Enter 键事件
        // → 在第一行就把消息提交出去（`input.rs` 的 `Event::Paste` 分支也永远收不到）。
        // 顺带开鼠标捕获（滚轮）：它与备用屏同进同退，见文件头。
        if let Err(e) = execute!(
            io::stdout(),
            EnterAlternateScreen,
            EnableBracketedPaste,
            EnableMouseCapture
        ) {
            // 回滚要**对称**：可能已经写下前半段（备用屏 / 粘贴 / 鼠标捕获）
            rollback_terminal_modes(&mut io::stdout());
            let _ = disable_raw_mode();
            return Err(e);
        }
        let backend = CrosstermBackend::new(io::stdout());
        let terminal = match Terminal::new(backend) {
            Ok(t) => t,
            Err(e) => {
                rollback_terminal_modes(&mut io::stdout());
                let _ = disable_raw_mode();
                return Err(e);
            }
        };
        log(&format!(
            "TUI 启动: alt-screen 全屏 size={:?}",
            terminal.size().map(|s| (s.width, s.height))
        ));
        Ok(Self {
            terminal,
            quiet_until: None,
            fails: 0,
        })
    }

    /// 收到 resize：进入去抖窗口（窗口内调用方不得绘制）
    pub(crate) fn note_resize(&mut self) {
        self.quiet_until = Some(Instant::now() + DEBOUNCE);
    }

    pub(crate) fn in_debounce(&self) -> bool {
        matches!(self.quiet_until, Some(t) if Instant::now() < t)
    }

    /// 恢复终端（消费 self：恢复后不能再画）
    ///
    /// 备用屏里画的东西会随 `LeaveAlternateScreen` 一起消失，不需要额外清屏
    /// （`Terminal::clear` 反而会把退出前那一帧闪一下）。
    pub(crate) fn restore(mut self) {
        let _ = self.terminal.show_cursor();
        // 顺序见 [`leave_terminal_modes`]：鼠标捕获 → 备用屏/粘贴/光标 → raw mode
        leave_terminal_modes(&mut io::stdout());
        let _ = disable_raw_mode();
        log("TUI 退出: 已恢复终端（备用屏已退出）");
    }

    /// 画一帧；瞬时失败自动退避重试，连续失败超阈值 → `Err`（调用方切顺序输出模式）
    pub(crate) fn draw(&mut self, st: &mut UiState) -> Result<(), String> {
        loop {
            // autoresize 与 draw 分开调（draw 内部也会 autoresize）——分开只为把失败点记清楚
            let sync = !sync_disabled();
            let r = {
                let mut out = io::stdout();
                // 整帧包在同步输出里：终端要么看到上一帧、要么看到这一帧，不会看到半帧
                run_synced(&mut out, sync, || {
                    self.terminal.autoresize().and_then(|()| {
                        self.terminal.draw(|f| view::render(f, st)).map(|_| ())
                    })
                })
            };
            match r {
                Ok(()) => {
                    if self.fails > 0 {
                        log(&format!("绘制已恢复（连续失败 {} 次后）", self.fails));
                    }
                    self.fails = 0;
                    return Ok(());
                }
                Err(e) => {
                    self.fails += 1;
                    log(&format!("绘制失败 #{}: {}", self.fails, e));
                    if self.fails >= MAX_FAILS {
                        return Err(format!(
                            "终端连续 {} 次绘制失败（最后一次: {}）",
                            self.fails, e
                        ));
                    }
                    std::thread::sleep(BACKOFF);
                }
            }
        }
    }
}

// ==================== 逐帧同步输出（CSI 2026） ====================

/// 同步输出的开始 / 结束序列
///
/// 为什么要它：`view::mark_full_repaint` 每帧把整屏逐格重写（conhost 宽字符残影的代价），
/// 终端在两批写入之间取帧就会看到**半帧** —— 流式回答时表现为撕裂 / 闪烁。
/// 不支持的终端（conhost 的 VT 解析器 / tmux < 3.2）会把未知私有模式**直接丢弃**，
/// 于是退化为无同步；2026 只是「暂缓渲染」的提示，不支持就根本不暂存，不存在「卡在 begin 里」。
pub(crate) const SYNC_BEGIN: &str = "\x1b[?2026h";
pub(crate) const SYNC_END: &str = "\x1b[?2026l";

/// 逃生阀：排障时禁掉逐帧同步（`VIRLEN_CLI_NO_SYNC_UPDATE=1`，不进 `/help`）
fn sync_disabled() -> bool {
    std::env::var_os("VIRLEN_CLI_NO_SYNC_UPDATE").is_some()
}

/// 用 begin / end 包住一次写操作 —— **成对性只在这一处**
///
/// 拆成独立函数只为可测：注入一个 `Vec<u8>` 就能断言「闭包返回 Err 也一定写了 end」。
/// ⚠️ begin/end 的 IO 错误**不进 `fails` 计数**：否则「不认 2026 的终端」会被判成连续绘制失败，
/// 误降级到顺序输出模式。真正决定降级的仍然只有 `draw` 本身。
fn run_synced<W: Write, T>(out: &mut W, sync: bool, f: impl FnOnce() -> T) -> T {
    if !sync {
        return f();
    }
    // 先 flush begin：不然它会和帧字节一起被冲出去，终端就没机会「暂缓」了
    let _ = out.write_all(SYNC_BEGIN.as_bytes());
    let _ = out.flush();
    let value = f();
    // 无论闭包里发生什么（Err / 提前 return），都不能把终端留在「暂缓渲染」态
    let _ = out.write_all(SYNC_END.as_bytes());
    let _ = out.flush();
    value
}

// ==================== 剪贴板（OSC52） ====================

/// 裸 OSC52 序列（纯函数：不读环境、不碰终端，可以单测）
///
/// `c` = 系统剪贴板；`\x07`（BEL）作终止符 —— 比 ST（`ESC \`）兼容面更宽。
fn osc52_raw(text: &str) -> String {
    format!("\x1b]52;c;{}\x07", base64(text.as_bytes()))
}

/// tmux 会拦下未知序列，需要 `ESC Ptmux; … ESC \` 包一层（内层 ESC 加倍）
fn wrap_tmux(seq: &str) -> String {
    format!("\x1bPtmux;{}\x1b\\", seq.replace('\x1b', "\x1b\x1b"))
}

/// 把文本写成 OSC52 序列
///
/// OSC52 =「叫终端自己把它写进系统剪贴板」，不依赖剪贴板库与平台 API。现代终端基本都支持
/// （Windows Terminal / iTerm2 / kitty / WezTerm / alacritty …）；不支持的终端会把它当不可见
/// 转义序列吞掉 —— 所以 `/copy` 的回显必须把「复制了什么、多少字」写清楚。
pub(crate) fn osc52_sequence(text: &str) -> String {
    let seq = osc52_raw(text);
    if std::env::var_os("TMUX").is_some() {
        wrap_tmux(&seq)
    } else {
        seq
    }
}

/// 写进系统剪贴板（OSC52）—— 返回「序列真的写进 stdout 了吗」
///
/// ⚠️ 返回 `true` **不等于**剪贴板拿到了文本：OSC52 是叫终端自己写，终端不支持时
/// 会把序列当不可见控制符吞掉（conhost 就是）。所以调用方的回显只能说「已发送」。
/// 返回 `false` 则是**确定失败**（写 stdout 就错了）。
///
/// ⚠️ 只该由 TUI 线程调用：它与画帧共用 stdout（画帧是整帧重绘、OSC52 不移动光标，不会画乱）。
pub(crate) fn osc52_copy(text: &str) -> bool {
    write_seq(&osc52_sequence(text), "剪贴板")
}

// ==================== 窗口标题 / 提示音（PJ） ====================

/// 退出时写回的标题
///
/// Windows 上没有可移植的「查询当前控制台标题」接口，Linux 侧也不能保证终端会回应 ——
/// 所以统一退化为这个固定串（文档与 `/help` 都要说明，否则用户会以为标题被永久改掉了）。
pub(crate) const FALLBACK_TITLE: &str = "virlen-cli";

/// 裸 OSC 0（设置窗口标题）
fn title_raw(text: &str) -> String {
    format!("\x1b]0;{}\x07", text)
}

/// 设置标题的完整序列（tmux 会拦未知序列，与 OSC52 同一套包装）
pub(crate) fn title_sequence(text: &str) -> String {
    let seq = title_raw(text);
    if std::env::var_os("TMUX").is_some() {
        wrap_tmux(&seq)
    } else {
        seq
    }
}

/// 退出时写回的标题序列
pub(crate) fn restore_title_sequence() -> String {
    title_sequence(FALLBACK_TITLE)
}

/// 设置窗口标题（失败只记日志：标题写不进去不该打断会话）
///
/// ⚠️ 只该由 TUI 线程调用（与画帧共用 stdout）。
pub(crate) fn set_title(text: &str) {
    write_seq(&title_sequence(text), "标题");
}

/// 响 `n` 声（BEL）
///
/// 很多终端会静音或直接忽略它（VS Code 集成终端 / 部分 conhost）—— 所以它只是「尽力而为」
/// 的注意力提示，`/bell off` 可以关掉。
pub(crate) fn bell(n: u8) {
    if n == 0 {
        return;
    }
    write_seq(&"\x07".repeat(usize::from(n)), "提示音");
}

/// 写一段转义序列（与画帧共用 stdout）；返回是否真的写出去了
fn write_seq(seq: &str, what: &str) -> bool {
    let mut out = io::stdout();
    match out.write_all(seq.as_bytes()).and_then(|()| out.flush()) {
        Ok(()) => true,
        Err(e) => {
            log(&format!("{what}写入失败: {e}"));
            false
        }
    }
}

/// 标准 base64（`+/` 字母表、`=` 补齐）—— 只为 OSC52 用，不为它引入一个新 crate
fn base64(input: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_path_is_in_temp_dir() {
        assert!(log_path().to_string_lossy().contains("virlen-cli-tui.log"));
        log("单元测试写日志（应当成功且不 panic）");
        let content = std::fs::read_to_string(log_path()).unwrap_or_default();
        assert!(content.contains("单元测试写日志"));
    }

    /// 三个长度类别的 base64（含中文：OSC52 传的是 UTF-8 字节）
    #[test]
    fn base64_matches_the_standard_alphabet() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"h"), "aA==");
        assert_eq!(base64(b"he"), "aGU=");
        assert_eq!(base64(b"hel"), "aGVs");
        assert_eq!(base64(b"hello"), "aGVsbG8=");
        assert_eq!(base64("你好".as_bytes()), "5L2g5aW9");
    }

    /// 序列形态：以 OSC52 开头、BEL 结尾，负载就是 base64（终端拿到的必须是这个形状）
    #[test]
    fn osc52_sequence_shape() {
        let seq = osc52_raw("hi");
        assert_eq!(seq, "\x1b]52;c;aGk=\x07");
        // tmux 包装：首尾是 DCS，内层 ESC 加倍
        let wrapped = wrap_tmux(&seq);
        assert!(wrapped.starts_with("\x1bPtmux;"));
        assert!(wrapped.ends_with("\x1b\\"));
        assert!(wrapped.contains("\x1b\x1b]52;c;aGk="));
    }

    /// 标题序列：OSC 0 + BEL；恢复用的是固定串（Windows 拿不回原标题）
    #[test]
    fn title_sequences_are_oshaped() {
        assert_eq!(title_raw("virlen · 完成"), "\x1b]0;virlen · 完成\x07");
        assert_eq!(
            restore_title_sequence(),
            title_sequence(FALLBACK_TITLE),
            "退出写回的必须与进入时同一个底座"
        );
        assert!(restore_title_sequence().contains(FALLBACK_TITLE));
    }

    /// 退出序列的顺序：鼠标捕获必须排在最前（Windows 上它恢复的是 raw 模式下的 console mode）
    #[test]
    fn leave_plan_puts_mouse_capture_first() {
        let plan = leave_plan();
        assert_eq!(plan[0], ModeOp::MouseOff, "DisableMouseCapture 必须第一个跑");
        assert_eq!(
            plan,
            [
                ModeOp::MouseOff,
                ModeOp::AltScreenOff,
                ModeOp::PasteOff,
                ModeOp::CursorShow
            ]
        );
    }

    /// 同步输出的一对序列就是规范字节（多一个或少一个都不行：终端按字面匹配）
    #[test]
    fn sync_sequences_are_exactly_the_spec_bytes() {
        assert_eq!(SYNC_BEGIN.as_bytes(), b"\x1b[?2026h");
        assert_eq!(SYNC_END.as_bytes(), b"\x1b[?2026l");
    }

    /// 闭包里返回 Err 也必须写 end（否则终端永远「暂缓渲染」= 整屏不刷新）
    #[test]
    fn with_sync_writes_end_even_when_the_closure_fails() {
        let mut buf: Vec<u8> = Vec::new();
        let r: Result<(), String> = run_synced(&mut buf, true, || Err("boom".to_string()));
        assert!(r.is_err(), "闭包的返回值必须原样传回");
        assert_eq!(
            String::from_utf8_lossy(&buf),
            format!("{SYNC_BEGIN}{SYNC_END}"),
            "begin / end 必须成对且紧贴"
        );
    }

    /// 逃生阀：关掉时一个字节都不写
    #[test]
    fn sync_can_be_switched_off() {
        let mut buf: Vec<u8> = Vec::new();
        assert_eq!(run_synced(&mut buf, false, || 7), 7);
        assert!(buf.is_empty(), "关掉同步就不该写任何序列");
    }
}
