//! 终端按键读取与映射。
//!
//! 不起单独线程，由 TUI 线程自己 `poll(60ms)` 读键 —— 状态与绘制都在 TUI 线程、键位处理是纯逻辑，
//! 多线程只多一个同步点；代价是「退避重试」期间（≤250ms）按键晚一拍，可接受。
//!
//! 只做两件事：把 crossterm `KeyEvent` 归一化成 `state::Key`（纯函数，可单测），以及读一批待处理
//! 事件（含 resize 通知）。

use crate::tui::state::Key;
use crate::tui::keybinds;
use ratatui::crossterm::event::{
    self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use std::time::Duration;

/// crossterm 按键 → 归一化按键，再过一遍键位覆盖表（`<数据根>/cli-keybinds.json`）。
///
/// `normalize` 是唯一的语义实现；覆盖表只在它之后做 `Key → Key` 的替换（`None` = 该键被禁用）。
pub(crate) fn map_key(k: &KeyEvent) -> Option<Key> {
    keybinds::apply(normalize(k))
}

/// crossterm 按键 → 归一化按键；不关心的键返回 `None`
fn normalize(k: &KeyEvent) -> Option<Key> {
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
        // 帮助浮层（产品 PI）：`F1`。功能键不被终端当字符抢（`F1` 在 Windows Terminal /
        // conhost 都能拿到），不会被误当成正文输入
        KeyCode::F(1) => Key::Help,
        // ---- 新增的 Ctrl 组合（产品 PA / PB）：
        // 刻意避开 `Ctrl+S` / `Ctrl+Q`（XON/XOFF 流控，老终端会「假死」）、`Ctrl+M`（= Enter）、
        // `Ctrl+I`（= Tab）、`Ctrl+J`（= LF）—— 见产品方案 §4 的键位总表。
        KeyCode::Char('o') if ctrl => Key::ToggleToolBlock,
        // 思考区开关 / 会话内搜索（产品 PE / PF）
        KeyCode::Char('t') if ctrl => Key::ToggleThinking,
        KeyCode::Char('f') if ctrl => Key::Find,
        // 消息级操作（产品 PH）：Ctrl+E = 把上一条用户消息取回输入框
        KeyCode::Char('e') if ctrl => Key::EditLast,
        KeyCode::Char('z') if ctrl => Key::Undo,
        // 重做改到 `Ctrl+Shift+Z`：`Ctrl+Y` 让给「粘回刚删掉的内容」（readline 的 yank）。
        // ⚠️ 老 xterm / 部分终端不区分 Ctrl+Shift+Z 与 Ctrl+Z（都送 0x1A）—— 那里重做退回撤销。
        KeyCode::Char('Z') if ctrl => Key::Redo,
        KeyCode::Char('y') if ctrl => Key::Yank,
        KeyCode::Char('k') if ctrl => Key::KillToEnd,
        KeyCode::Char('u') if ctrl => Key::KillToStart,
        KeyCode::Char(c) if !ctrl => Key::Char(c),
        KeyCode::Backspace if ctrl => Key::WordDeleteBackward,
        KeyCode::Delete if ctrl => Key::WordDeleteForward,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Delete => Key::Delete,
        KeyCode::Left if ctrl => Key::WordLeft,
        KeyCode::Right if ctrl => Key::WordRight,
        KeyCode::Left => Key::Left,
        KeyCode::Right => Key::Right,
        KeyCode::Home if ctrl => Key::DocStart,
        KeyCode::End if ctrl => Key::DocEnd,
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

/// 鼠标事件 → 归一化按键；不关心的鼠标事件（无按键的移动 / 右中键 / 横向滚轮）返回 `None`。
///
/// * **滚轮** → `WheelUp/WheelDown(列, 行)`（消息区一次 3 行，见 `state/key.rs::WHEEL_STEP`；
///   侧边栏一次一条）。**必须带坐标**：同一个滚轮在侧边栏上是「翻会话清单」、在主区上是
///   「翻消息」，不带坐标就只能二选一（这就是侧边栏加进来后才暴露的缺口）；
/// * **左键按下** → `Click(列, 行)`（终端格坐标）—— 真正的「点到什么」由状态机按上一帧登记的
///   可点区域反查（`state::mod.rs::ClickArea`）；没点到东西而落在消息区里 = **选区起点**；
/// * **左键拖动** → `Drag(列, 行)`（选区的终点跟着走）；
/// * **左键抬起** → `Release(列, 行)`（有非空选区就复制，对齐 opencode 的 copy-on-release）；
/// * 右中键 / 横向滚轮 / **无按键的移动** 一律丢掉。最后一条必须说清楚：为了选文字我们
///   已经收下了拖动，而 Windows 控制台在快速编辑被关掉（`EnableMouseCapture` 正是那个模式）后
///   会**把每一次鼠标移动都报上来**（`Moved`，crossterm 在 `MOUSE_MOVED` 且无按键时给的就是它）；
///   把它也当拖动就会出现「没按鼠标也在选区」。
pub(crate) fn map_mouse(ev: &MouseEvent) -> Option<Key> {
    match ev.kind {
        MouseEventKind::ScrollUp => Some(Key::WheelUp(ev.column, ev.row)),
        MouseEventKind::ScrollDown => Some(Key::WheelDown(ev.column, ev.row)),
        MouseEventKind::Down(MouseButton::Left) => Some(Key::Click(ev.column, ev.row)),
        MouseEventKind::Drag(MouseButton::Left) => Some(Key::Drag(ev.column, ev.row)),
        MouseEventKind::Up(MouseButton::Left) => Some(Key::Release(ev.column, ev.row)),
        _ => None,
    }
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
            // 鼠标：滚轮（滚动）+ 左键按下（点击 / 选区起点）+ 拖动（选区终点）+ 抬起（复制）；
            // 其余（右中键 / 横向滚轮 / 无按键的移动）在 `map_mouse` 里丢掉
            Event::Mouse(m) => {
                if let Some(key) = map_mouse(&m) {
                    keys.push(key);
                }
            }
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
    use ratatui::crossterm::event::{KeyEventState, MouseButton};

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

    /// 滚轮 → WheelUp / WheelDown（带坐标：侧边栏与消息区要分开滚）；左键的
    /// 按下 / 拖动 / 抬起 → Click / Drag / Release；其余一律丢
    ///
    /// 开了鼠标捕获后终端会把**无按键的移动**也报过来（Unix 的 `?1003` 全量移动、
    /// Windows 关掉快速编辑后同样如此），它们全在 `map_mouse` 里被丢掉 —— 否则鼠标一划
    /// 就被当成按键，甚至被当成拖选。
    #[test]
    fn maps_the_wheel_the_click_and_the_drag() {
        let mut ev = MouseEvent {
            kind: MouseEventKind::ScrollUp,
            column: 10,
            row: 4,
            modifiers: KeyModifiers::NONE,
        };
        assert_eq!(map_mouse(&ev), Some(Key::WheelUp(10, 4)));
        ev.kind = MouseEventKind::ScrollDown;
        assert_eq!(map_mouse(&ev), Some(Key::WheelDown(10, 4)));
        // 左键按下带上终端格坐标（点哪儿由状态机反查；没点到东西就是选区起点）
        ev.kind = MouseEventKind::Down(MouseButton::Left);
        assert_eq!(map_mouse(&ev), Some(Key::Click(10, 4)));
        // 按住拖动 / 抬起：拖选的三个环节，一个都不能少
        ev.kind = MouseEventKind::Drag(MouseButton::Left);
        assert_eq!(map_mouse(&ev), Some(Key::Drag(10, 4)));
        ev.kind = MouseEventKind::Up(MouseButton::Left);
        assert_eq!(map_mouse(&ev), Some(Key::Release(10, 4)));
        for kind in [
            MouseEventKind::Down(MouseButton::Right),
            MouseEventKind::Up(MouseButton::Right),
            MouseEventKind::Drag(MouseButton::Right),
            MouseEventKind::Moved,
            MouseEventKind::ScrollLeft,
            MouseEventKind::ScrollRight,
        ] {
            ev.kind = kind;
            assert_eq!(map_mouse(&ev), None, "{kind:?}");
        }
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
        // `F1` 是帮助浮层（产品 PI）；其余功能键仍然不参与
        assert_eq!(
            map_key(&k(KeyCode::F(1), KeyModifiers::NONE)),
            Some(Key::Help)
        );
        assert_eq!(map_key(&k(KeyCode::F(2), KeyModifiers::NONE)), None);
        assert_eq!(map_key(&k(KeyCode::F(5), KeyModifiers::NONE)), None);
    }

    /// 输入编辑增强的键位（产品 PB）+ 工具块展开（PA）
    #[test]
    fn maps_the_editing_and_tool_block_keys() {
        for (code, want) in [
            (KeyCode::Char('o'), Key::ToggleToolBlock),
            (KeyCode::Char('t'), Key::ToggleThinking),
            (KeyCode::Char('f'), Key::Find),
            (KeyCode::Char('e'), Key::EditLast),
            (KeyCode::Char('z'), Key::Undo),
            (KeyCode::Char('y'), Key::Yank),
            (KeyCode::Char('k'), Key::KillToEnd),
            (KeyCode::Char('u'), Key::KillToStart),
            (KeyCode::Backspace, Key::WordDeleteBackward),
            (KeyCode::Delete, Key::WordDeleteForward),
            (KeyCode::Left, Key::WordLeft),
            (KeyCode::Right, Key::WordRight),
            (KeyCode::Home, Key::DocStart),
            (KeyCode::End, Key::DocEnd),
        ] {
            assert_eq!(map_key(&k(code, KeyModifiers::CONTROL)), Some(want), "{code:?}");
        }
        // 不带 Ctrl 时这些键仍是原来的意思（不叠义）
        assert_eq!(map_key(&k(KeyCode::Home, KeyModifiers::NONE)), Some(Key::Home));
        // 重做在 `Ctrl+Shift+Z`（跨平台取大写 `Z`：Windows 由 ToUnicodeEx 的大小写决定，
        // Unix 终端在带 CSI-u 时也一样）
        assert_eq!(
            map_key(&k(
                KeyCode::Char('Z'),
                KeyModifiers::CONTROL | KeyModifiers::SHIFT
            )),
            Some(Key::Redo)
        );
        assert_eq!(
            map_key(&k(KeyCode::Char('o'), KeyModifiers::NONE)),
            Some(Key::Char('o'))
        );
        // 流控键刻意不用（老终端上 Ctrl+S 会「假死」）
        assert_eq!(map_key(&k(KeyCode::Char('s'), KeyModifiers::CONTROL)), None);
        assert_eq!(map_key(&k(KeyCode::Char('q'), KeyModifiers::CONTROL)), None);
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
