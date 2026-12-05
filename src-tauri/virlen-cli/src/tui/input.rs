//! 终端按键读取与映射。
//!
//! 不起单独线程，由 TUI 线程自己 `poll(60ms)` 读键 —— 状态与绘制都在 TUI 线程、键位处理是纯逻辑，
//! 多线程只多一个同步点；代价是「退避重试」期间（≤250ms）按键晚一拍，可接受。
//!
//! 只做两件事：把 crossterm `KeyEvent` 归一化成 `state::Key`（纯函数，可单测），以及读一批待处理
//! 事件（含 resize 通知）。

use crate::tui::state::Key;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use std::time::Duration;

/// crossterm 按键 → 归一化按键；不关心的键返回 `None`
pub(crate) fn map_key(k: &KeyEvent) -> Option<Key> {
    let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
    let shift = k.modifiers.contains(KeyModifiers::SHIFT);
    let alt = k.modifiers.contains(KeyModifiers::ALT);
    // Super 组合键不参与（系统级快捷键，抢不到也不该抢）
    if k.modifiers.contains(KeyModifiers::SUPER) {
        return None;
    }
    // 多行输入：Shift+Enter / Alt+Enter = 换行，Enter = 提交。
    // ⚠️ 这两个组合要靠终端把它报成「带修饰的 Enter」：Windows Terminal / 现代 xterm 下 Shift+Enter
    //    通常是原生支持的；老 conhost 可能只送一个 `\r`（那就只能提交）。多行还可以靠**粘贴**得到
    //    （`Event::Paste` 里的换行会被映射成 `Newline`），所以不依赖某一家的支持。
    if let KeyCode::Enter = k.code {
        return Some(if shift || alt {
            Key::Newline
        } else {
            Key::Enter
        });
    }
    // 其余 Alt 组合不参与（避免把 Alt+G 之类误当普通字符）
    if alt {
        return None;
    }
    Some(match k.code {
        KeyCode::Char('c') if ctrl => Key::CtrlC,
        KeyCode::Char('d') if ctrl => Key::CtrlD,
        KeyCode::Char(c) if !ctrl => Key::Char(c),
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Delete => Key::Delete,
        KeyCode::Left => Key::Left,
        KeyCode::Right => Key::Right,
        KeyCode::Home => Key::Home,
        KeyCode::End => Key::End,
        KeyCode::Up => Key::Up,
        KeyCode::Down => Key::Down,
        KeyCode::PageUp => Key::PageUp,
        KeyCode::PageDown => Key::PageDown,
        // Tab = 采纳补全（补全浮层没开时状态机什么也不做）
        KeyCode::Tab => Key::Tab,
        KeyCode::Esc => Key::Esc,
        _ => return None,
    })
}

/// 粘贴文本 → 按键序列（纯函数，可单测）。
///
/// 这是 bracketed paste 的落地口径（`term.rs` 进了备用屏就开着它）：
/// * `\r` 丢掉、`\n` 变 [`Key::Newline`] —— 多行粘贴**不能**被当成回车提交；
/// * 其余字符逐字进输入框（与手打完全同一条路径，补全 / 光标 / 撤销语义都一样）。
pub(crate) fn map_paste(s: &str) -> Vec<Key> {
    let mut keys = Vec::new();
    for c in s.chars() {
        match c {
            '\r' => {}
            '\n' => keys.push(Key::Newline),
            c => keys.push(Key::Char(c)),
        }
    }
    keys
}

/// 读一批待处理事件，最多阻塞 `timeout`；返回收到的 resize 尺寸（`None` = 没收到）。调用方据此进入
/// 去抖窗口（见 `term.rs` 措施 #1）并记日志 —— 「resize 有没有送到底」是排查那类问题的第一个问号。
pub(crate) fn drain(timeout: Duration, keys: &mut Vec<Key>) -> Result<Option<(u16, u16)>, String> {
    let mut resized = None;
    if !event::poll(timeout).map_err(|e| format!("读取终端事件失败: {}", e))? {
        return Ok(None);
    }
    loop {
        match event::read().map_err(|e| format!("读取终端事件失败: {}", e))? {
            // Release 事件在 Windows 上会跟着 Press 一起来 —— 不滤会变成「按一次出两个字」
            Event::Key(k) if k.kind != KeyEventKind::Release => {
                if let Some(key) = map_key(&k) {
                    keys.push(key);
                }
            }
            Event::Resize(w, h) => resized = Some((w, h)),
            // 粘贴：**换行要保留**（多行输入就是把多行 paste 进来）—— 所以必须开 bracketed paste
            // （`term.rs::enter`），不开时粘贴会逐字符到 Key 事件、换行直接变成 Enter = 提前提交。
            Event::Paste(s) => keys.extend(map_paste(&s)),
            _ => {}
        }
        if !event::poll(Duration::ZERO).map_err(|e| format!("读取终端事件失败: {}", e))? {
            break;
        }
    }
    Ok(resized)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::crossterm::event::KeyEventState;

    fn k(code: KeyCode, m: KeyModifiers) -> KeyEvent {
        KeyEvent {
            code,
            modifiers: m,
            kind: KeyEventKind::Press,
            state: KeyEventState::NONE,
        }
    }

    #[test]
    fn maps_plain_keys() {
        assert_eq!(
            map_key(&k(KeyCode::Char('中'), KeyModifiers::NONE)),
            Some(Key::Char('中'))
        );
        assert_eq!(
            map_key(&k(KeyCode::Enter, KeyModifiers::NONE)),
            Some(Key::Enter)
        );
        assert_eq!(
            map_key(&k(KeyCode::Backspace, KeyModifiers::NONE)),
            Some(Key::Backspace)
        );
        assert_eq!(
            map_key(&k(KeyCode::Esc, KeyModifiers::NONE)),
            Some(Key::Esc)
        );
        assert_eq!(map_key(&k(KeyCode::Up, KeyModifiers::NONE)), Some(Key::Up));
        assert_eq!(
            map_key(&k(KeyCode::Home, KeyModifiers::NONE)),
            Some(Key::Home)
        );
    }

    /// 全屏消息区要能翻页
    #[test]
    fn maps_page_keys() {
        assert_eq!(
            map_key(&k(KeyCode::PageUp, KeyModifiers::NONE)),
            Some(Key::PageUp)
        );
        assert_eq!(
            map_key(&k(KeyCode::PageDown, KeyModifiers::NONE)),
            Some(Key::PageDown)
        );
    }

    /// 多行输入：Enter 提交、Shift+Enter / Alt+Enter 换行
    #[test]
    fn modified_enter_inserts_a_newline() {
        for m in [KeyModifiers::SHIFT, KeyModifiers::ALT] {
            assert_eq!(map_key(&k(KeyCode::Enter, m)), Some(Key::Newline), "{m:?}");
        }
        assert_eq!(
            map_key(&k(KeyCode::Enter, KeyModifiers::NONE)),
            Some(Key::Enter)
        );
    }

    #[test]
    fn maps_control_keys() {
        assert_eq!(
            map_key(&k(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            Some(Key::CtrlC)
        );
        assert_eq!(
            map_key(&k(KeyCode::Char('d'), KeyModifiers::CONTROL)),
            Some(Key::CtrlD)
        );
        // 其它 Ctrl 组合不产生输入
        assert_eq!(map_key(&k(KeyCode::Char('a'), KeyModifiers::CONTROL)), None);
    }

    #[test]
    fn ignores_alt_and_function_keys() {
        assert_eq!(map_key(&k(KeyCode::Char('g'), KeyModifiers::ALT)), None);
        assert_eq!(map_key(&k(KeyCode::F(1), KeyModifiers::NONE)), None);
    }

    /// Tab 用于采纳补全（Shift+Tab 也当 Tab：我们不用它做别的）
    #[test]
    fn maps_tab_to_completion() {
        assert_eq!(
            map_key(&k(KeyCode::Tab, KeyModifiers::NONE)),
            Some(Key::Tab)
        );
        assert_eq!(
            map_key(&k(KeyCode::Tab, KeyModifiers::SHIFT)),
            Some(Key::Tab)
        );
    }

    /// 粘贴：多行文本必须变成「字符 + 换行」——**不能在换行处提交**
    #[test]
    fn paste_keeps_newlines_as_newlines() {
        assert_eq!(
            map_paste("a\r\nb\nc"),
            vec![
                Key::Char('a'),
                Key::Newline,
                Key::Char('b'),
                Key::Newline,
                Key::Char('c'),
            ]
        );
        // CRLF 不会变出两个换行（Windows 剪贴板常见）
        assert_eq!(map_paste("a\r\nb").iter().filter(|k| **k == Key::Newline).count(), 1);
        assert!(map_paste("").is_empty());
    }
}
