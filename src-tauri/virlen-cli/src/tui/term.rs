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

use crate::tui::state::UiState;
use crate::tui::view;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::cursor;
use ratatui::crossterm::event::{DisableBracketedPaste, EnableBracketedPaste};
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
            let _ = disable_raw_mode();
            let mut out = io::stdout();
            let _ = execute!(
                out,
                LeaveAlternateScreen,
                DisableBracketedPaste,
                cursor::Show
            );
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
        if let Err(e) = execute!(io::stdout(), EnterAlternateScreen, EnableBracketedPaste) {
            let _ = disable_raw_mode();
            return Err(e);
        }
        let backend = CrosstermBackend::new(io::stdout());
        let terminal = match Terminal::new(backend) {
            Ok(t) => t,
            Err(e) => {
                let _ = execute!(io::stdout(), LeaveAlternateScreen);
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
        let _ = execute!(
            io::stdout(),
            LeaveAlternateScreen,
            DisableBracketedPaste,
            cursor::Show
        );
        let _ = disable_raw_mode();
        log("TUI 退出: 已恢复终端（备用屏已退出）");
    }

    /// 画一帧；瞬时失败自动退避重试，连续失败超阈值 → `Err`（调用方切顺序输出模式）
    pub(crate) fn draw(&mut self, st: &mut UiState) -> Result<(), String> {
        loop {
            // autoresize 与 draw 分开调（draw 内部也会 autoresize）——分开只为把失败点记清楚
            let r = self
                .terminal
                .autoresize()
                .and_then(|()| self.terminal.draw(|f| view::render(f, st)).map(|_| ()));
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

/// 写进系统剪贴板（失败只记日志：复制不成功不该打断会话）
///
/// ⚠️ 只该由 TUI 线程调用：它与画帧共用 stdout（画帧是整帧重绘、OSC52 不移动光标，不会画乱）。
pub(crate) fn osc52_copy(text: &str) {
    let seq = osc52_sequence(text);
    let mut out = io::stdout();
    if let Err(e) = out.write_all(seq.as_bytes()).and_then(|()| out.flush()) {
        log(&format!("剪贴板写入失败（OSC52）: {e}"));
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
}
