//! 渲染层的回归用例：一帧画出来是什么样（`TestBackend`，不需要真终端）。
//!
//! 除了「长什么样」，这里还钉住三条**conhost 硬约定**（见 `view/mod.rs` 文件头）：
//! 1. 右侧 `RIGHT_MARGIN` 列一格都不许写；
//! 2. 撑满宽度的那几行（header / 输入块元信息 / footer）不许出现歧义宽度字符；
//! 3. 任意尺寸（包括比布局还小的终端）都不许 panic。

use super::*;
use crate::session_rt::ModelGroup;
use crate::tui::commands::{ModelArg, Slash};
use crate::tui::state::{
    Action, Key, LineKind, OutLine, PickerPurpose, SessionChoice, UiEvent, UiState,
};
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use serde_json::json;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};
use virlen_core::agent::compress::CompressMode;

fn term(w: u16, h: u16) -> Terminal<TestBackend> {
    Terminal::new(TestBackend::new(w, h)).unwrap()
}

/// 把整屏转成文本
///
/// 必须跳过宽字符后面的填充格：`TestBackend` 给宽字符补一个空格格，逐格取 `symbol()` 会得到
/// `你 好`，中文断言会假失败。
fn text_of(t: &Terminal<TestBackend>) -> String {
    let buf = t.backend().buffer();
    let mut out = String::new();
    for y in 0..buf.area.height {
        let mut x = 0u16;
        while x < buf.area.width {
            let sym = buf[(x, y)].symbol();
            out.push_str(sym);
            x += UnicodeWidthStr::width(sym).max(1) as u16;
        }
        out.push('\n');
    }
    out
}

fn draw(st: &mut UiState, w: u16, h: u16) -> String {
    let mut t = term(w, h);
    t.draw(|f| render(f, st)).unwrap();
    text_of(&t)
}

/// 一条带会话信息的初始状态（header 靠它才有内容）
fn state() -> UiState {
    let mut st = UiState::new();
    st.apply(UiEvent::SessionChanged {
        session_id: "0123456789abcdef".into(),
        title: "重构 tui".into(),
        model: "deepseek-chat".into(),
        workspace: "E:/code/virlen/virlen-app".into(),
        messages: 2,
    });
    st
}

/// 同样带会话信息，但**已有一行内容**（= 已离开首页）：
/// 常规布局（header / 消息区 / 底部输入块 / footer）的用例用它。
fn state_with_content() -> UiState {
    let mut st = state();
    st.apply(UiEvent::Notice("已就绪".into()));
    st
}

/// 某一行的文本（按显示宽度跳过宽字符的填充格）
fn row_text(buf: &ratatui::buffer::Buffer, y: u16) -> String {
    let mut line = String::new();
    let mut x = 0u16;
    while x < buf.area.width {
        let sym = buf[(x, y)].symbol();
        line.push_str(sym);
        x += UnicodeWidthStr::width(sym).max(1) as u16;
    }
    line.trim_end().to_string()
}

fn submit(st: &mut UiState, text: &str) {
    for c in text.chars() {
        st.apply_key(Key::Char(c));
    }
    st.apply_key(Key::Enter);
}

/// 在某一行里找子串的起始**显示列**（找不到 `None`）
///
/// 点击用例必须用**真实渲染出来的坐标**：自己按布局算一遍等于把排版逻辑拄进测试里，
/// 那样即使可点区域错位（行号 / 列号对不上）测试也照样绿。
fn col_of(buf: &ratatui::buffer::Buffer, y: u16, needle: &str) -> Option<u16> {
    let mut line = String::new();
    let mut cols = Vec::new(); // line 里第 i 个 char 的起始列
    let mut x = 0u16;
    while x < buf.area.width {
        let sym = buf[(x, y)].symbol();
        line.push_str(sym);
        for _ in 0..sym.chars().count() {
            cols.push(x);
        }
        x += UnicodeWidthStr::width(sym).max(1) as u16;
    }
    let byte = line.find(needle)?;
    cols.get(line[..byte].chars().count()).copied()
}

/// 画一帧，然后在屏幕上找 `needle` 的坐标（列, 行）
fn find_text(st: &mut UiState, w: u16, h: u16, needle: &str) -> Option<(u16, u16)> {
    let mut t = term(w, h);
    t.draw(|f| render(f, st)).unwrap();
    let buf = t.backend().buffer();
    (0..buf.area.height).find_map(|y| col_of(buf, y, needle).map(|x| (x, y)))
}

/// 同上，但从**底部往上**找 —— 同一段文字可能上下各出现一次（模型名在 header 与输入块元信息行都有），
/// 而可点的那一份在下面。
fn find_text_last(st: &mut UiState, w: u16, h: u16, needle: &str) -> Option<(u16, u16)> {
    let mut t = term(w, h);
    t.draw(|f| render(f, st)).unwrap();
    let buf = t.backend().buffer();
    (0..buf.area.height)
        .rev()
        .find_map(|y| col_of(buf, y, needle).map(|x| (x, y)))
}

/// 侧边栏清单：30 条，第 0 条是当前会话
fn session_list() -> Vec<SessionChoice> {
    (0..30)
        .map(|i| SessionChoice {
            id: format!("s{i:02}"),
            label: format!("会话 {i:02} | 刚刚 | deepseek-chat"),
            title: format!("会话 {i:02}"),
            current: i == 0,
        })
        .collect()
}

/// `app_settings` 快照（`UiEvent::Settings` 的载荷形态）
fn settings_map(values: serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
    values.as_object().cloned().unwrap_or_default()
}

// ==================== 布局 ====================

#[test]
fn header_shows_brand_title_model_and_workspace() {
    let mut st = state_with_content();
    let text = draw(&mut st, 100, 24);
    assert!(text.contains("virlen"), "{text}");
    assert!(text.contains("重构 tui"), "会话标题: {text}");
    assert!(text.contains("deepseek-chat"), "模型: {text}");
    assert!(text.contains("virlen-app"), "工作目录短名: {text}");
    // 输入块与 footer
    assert!(text.contains("问点什么"), "空输入的占位提示: {text}");
    assert!(text.contains("/ 命令"), "footer 的键位提示: {text}");
    // 「Enter 发送」是人人皆知的键位，不再占 footer
    assert!(!text.contains("Enter 发送"), "{text}");
}

#[test]
fn user_message_is_rendered_as_a_panel_with_a_bar() {
    let mut st = state();
    submit(&mut st, "帮我改一下 tui");
    let text = draw(&mut st, 100, 24);
    // 竖条 + 2 列内边距（不是 1 列）
    assert!(text.contains("▌  帮我改一下 tui"), "{text}");
    // 提交之后输入框回到占位提示
    assert!(text.contains("问点什么"), "{text}");
}

#[test]
fn assistant_markdown_is_styled() {
    let mut st = state();
    submit(&mut st, "hi");
    st.apply(UiEvent::TextDelta {
        message_id: "m1".into(),
        delta: "## 结论\n\n- 第一点\n- 第二点\n\n```rust\nlet a = 1; // 注释\n```".into(),
    });
    let text = draw(&mut st, 100, 30);
    assert!(text.contains("结论"), "{text}");
    assert!(text.contains("· 第一点"), "{text}");
    assert!(text.contains("let a = 1;"), "代码块正文: {text}");
    assert!(text.contains("rust"), "代码块语言标签: {text}");
    assert!(text.contains("// 注释"), "注释不能被吞: {text}");
}

#[test]
fn tool_row_shows_status_icon_and_detail() {
    let mut st = state();
    submit(&mut st, "跑测试");
    st.apply(UiEvent::ToolStart {
        id: "tc1".into(),
        name: "execute_command".into(),
        detail: "cargo test".into(),
    });
    st.apply(UiEvent::ToolDone {
        ok: true,
        chars: 88,
        preview: "88 passed".into(),
    });
    let text = draw(&mut st, 100, 30);
    assert!(text.contains("✓ execute_command"), "{text}");
    assert!(text.contains("cargo test"), "{text}");
    assert!(text.contains("⎿ 88 passed"), "{text}");
}

#[test]
fn footer_reports_busy_state_and_elapsed_hint() {
    let mut st = state();
    submit(&mut st, "hi");
    let text = draw(&mut st, 110, 20);
    assert!(text.contains("思考中"), "{text}");
    assert!(text.contains("Esc 取消"), "{text}");
}

#[test]
fn header_and_prompt_show_context_usage() {
    let mut st = state();
    st.apply(UiEvent::ContextUsage {
        tokens: Some(40_000),
    });
    st.apply(UiEvent::Usage { total: 12_345 });
    let text = draw(&mut st, 110, 20);
    assert!(text.contains("ctx 20%"), "{text}");
    assert!(text.contains("12.3k tok"), "输入块元信息: {text}");
}

/// 没有用量数据时**不显示**百分比：`0%` 会被读成「上下文是空的」
#[test]
fn context_percent_is_hidden_without_data() {
    let mut st = state();
    let text = draw(&mut st, 110, 20);
    assert!(!text.contains("ctx "), "{text}");
}

// ==================== 光标 ====================

#[test]
fn cursor_sits_inside_the_prompt_block_after_cjk() {
    let mut st = state_with_content();
    for c in "帮我看看".chars() {
        st.apply_key(Key::Char(c));
    }
    let mut t = term(100, 24);
    t.draw(|f| render(f, &mut st)).unwrap();
    let pos = t.get_cursor_position().unwrap();
    // 侧边栏 27 列 + 输入块左外边距 1 列 + 竖条 1 列 + 左内边距 2 列 + 四个汉字 8 列
    assert_eq!(
        pos.x,
        sidebar::WIDTH + prompt::MARGIN_X + 1 + 2 + 8,
        "光标按显示列定位（含侧边栏与输入块外边距）"
    );
    assert!(t.backend().cursor_visible());
}

/// 浮层开着时不显示文本光标（暗示「这里可以输入」正是旧实现被误触的根源）
#[test]
fn dialogs_hide_the_cursor() {
    let mut st = state();
    st.apply(UiEvent::Interaction {
        request_id: "r1".into(),
        kind: "confirm_command_native".into(),
        data: json!({ "title": "删除目录", "desc": "rm -rf build", "hint": "不可恢复", "risk": "dangerous" }),
    });
    let mut t = term(100, 24);
    t.draw(|f| render(f, &mut st)).unwrap();
    assert!(!t.backend().cursor_visible(), "浮层期间不该有输入光标");
}

// ==================== 浮层 ====================

/// 授权浮层：显式二选一、默认高亮「拒绝」、不出现 `[y/N]`
#[test]
fn confirm_dialog_is_an_explicit_picker_with_deny_preselected() {
    let mut st = state();
    st.apply(UiEvent::Interaction {
        request_id: "r1".into(),
        kind: "confirm_command_native".into(),
        data: json!({ "title": "删除目录", "desc": "rm -rf build", "hint": "不可恢复", "risk": "dangerous" }),
    });
    let text = draw(&mut st, 100, 24);
    assert!(text.contains("需要授权"), "{text}");
    assert!(text.contains("删除目录"), "{text}");
    assert!(text.contains("dangerous"), "{text}");
    assert!(text.contains("rm -rf build"), "{text}");
    assert!(text.contains("[拒绝]"), "默认应高亮拒绝: {text}");
    assert!(!text.contains("[允许]"), "默认不得高亮允许: {text}");
    assert!(!text.contains("[y/N]"), "{text}");

    // → 之后高亮翻到「允许」
    st.apply_key(Key::Right);
    let text = draw(&mut st, 100, 24);
    assert!(text.contains("[允许]"), "{text}");
    assert!(!text.contains("[拒绝]"), "{text}");
}

#[test]
fn choice_dialog_lists_options_and_keeps_line_input() {
    let mut st = state();
    st.apply(UiEvent::Interaction {
        request_id: "r1".into(),
        kind: "user_choice".into(),
        data: json!({ "question": "用哪个方案？", "options": ["方案 A", "方案 B"], "multi": true }),
    });
    let mut t = term(100, 24);
    t.draw(|f| render(f, &mut st)).unwrap();
    let text = text_of(&t);
    assert!(text.contains("用哪个方案？"), "{text}");
    assert!(text.contains("1. 方案 A"), "{text}");
    assert!(text.contains("2. 方案 B"), "{text}");
    assert!(text.contains("可多选"), "{text}");
    assert!(t.backend().cursor_visible(), "行输入类交互仍要光标");
}

#[test]
fn compress_picker_dialog_marks_the_default() {
    let mut st = state();
    st.apply(UiEvent::DefaultCompressMode(CompressMode::Raw));
    for c in "/compress".chars() {
        st.apply_key(Key::Char(c));
    }
    st.apply_key(Key::Enter);
    let text = draw(&mut st, 100, 24);
    assert!(text.contains("压缩上下文：选择方式"), "{text}");
    assert!(text.contains("AI 摘要"), "{text}");
    assert!(
        text.contains("[正文压缩（默认）]"),
        "默认方式应预选: {text}"
    );
}

/// `/sessions` 面板：标题 + 每条带「标题 / 时间 / 模型」，当前会话带标记
#[test]
fn sessions_picker_lists_sessions_and_marks_the_current_one() {
    let mut st = state_with_content();
    st.apply(UiEvent::SessionChoices(vec![
        SessionChoice {
            id: "s-old".into(),
            label: "旧的对话 | 3 分钟前 | deepseek-chat".into(),
            title: "旧的对话".into(),
            current: false,
        },
        SessionChoice {
            id: "s-cur".into(),
            label: "重构 tui | 刚刚 | deepseek-chat | 当前".into(),
            title: "重构 tui".into(),
            current: true,
        },
    ]));
    let text = draw(&mut st, 100, 24);
    assert!(text.contains("切换会话"), "面板标题: {text}");
    assert!(text.contains("旧的对话"), "{text}");
    assert!(text.contains("3 分钟前"), "相对时间: {text}");
    assert!(
        text.contains("[重构 tui | 刚刚 | deepseek-chat | 当前]"),
        "当前会话应被预选: {text}"
    );
}

/// 输入块顶部有 1 行内边距（对齐 opencode 的 `paddingTop={1}`）：
/// 那一行只有面板底色与左侧竖条，文字从下一行开始
#[test]
fn prompt_block_has_one_row_of_top_padding() {
    let mut st = state_with_content();
    // 80 列：窄于侧边栏阈值，输入块从第 0 列开始（列下标才等于块内偏移）
    let mut t = term(80, 24);
    t.draw(|f| render(f, &mut st)).unwrap();
    let buf = t.backend().buffer();
    let mut y = None;
    for cy in 0..buf.area.height {
        if row_text(buf, cy).contains("问点什么") {
            y = Some(cy);
            break;
        }
    }
    let y = y.expect("占位提示没画出来");
    // 面板底色（`mono` 主题不涂底色，用 `panel().bg` 当基准）
    let panel_bg = crate::tui::theme::theme().panel().bg.unwrap_or_default();
    let bx = prompt::MARGIN_X; // 输入块左外边距：竖条不在第 0 列
    assert_eq!(row_text(buf, y - 1).trim(), "▌", "内边距行只应有左侧竖条");
    assert_eq!(buf[(bx, y - 1)].bg, panel_bg, "内边距行要带面板底色");
    assert_eq!(buf[(bx + 2, y - 1)].bg, panel_bg, "整行都是面板底色");
    assert_ne!(
        buf[(bx, y - 2)].bg,
        panel_bg,
        "面板上方不再是面板（只有 1 行内边距）"
    );
}

/// 「跳转到底部」在输入块**面板外**的那一行外边距里（opencode 同款）：
/// 没有面板底色、右对齐到面板右内边距所在的列，紧跟着的下一行才是面板第一行
#[test]
fn jump_to_bottom_sits_outside_the_prompt_panel() {
    let mut st = state();
    let long: String = (1..=60).map(|i| format!("第 {i} 行\n")).collect();
    st.apply(UiEvent::Notice(long));
    // 滑上去：只有「不在底部」时这个按钮才出现
    st.apply_key(Key::PageUp);

    let mut t = term(80, 20);
    t.draw(|f| render(f, &mut st)).unwrap();
    let buf = t.backend().buffer();
    let (x, y) = (0..buf.area.height)
        .find_map(|y| col_of(buf, y, "跳转到底部").map(|x| (x, y)))
        .expect("非底部时应出现跳转按钮");

    let panel_bg = crate::tui::theme::theme().panel().bg.unwrap_or_default();
    let bx = prompt::MARGIN_X; // 输入块左外边距（竖条不在第 0 列）
    assert_ne!(
        buf[(bx, y)].bg,
        panel_bg,
        "跳转按钮那一行在面板外，不该带面板底色"
    );
    // 紧跟着的才是面板：第一行是内边距（底色 + 只有左侧竖条）
    assert_eq!(buf[(bx, y + 1)].bg, panel_bg, "下一行才是面板");
    assert_eq!(row_text(buf, y + 1).trim(), "▌", "面板第一行只有竖条");
    // 右对齐到面板右内边距所在的列（不是屏幕右边）
    let right = 80 - RIGHT_MARGIN - prompt::MARGIN_X;
    assert!(
        x + crate::tui::view::draw::disp_width("跳转到底部") <= right,
        "按钮不能越过面板右缘"
    );
    assert!(x > bx, "右对齐，不是左对齐");
}

// ==================== 鼠标拖选（复制） ====================

/// 拖动时选中的格子要涂高亮（只改底色），松开后丢给状态机的快照就是那些字
#[test]
fn dragging_over_the_transcript_highlights_and_copies() {
    let mut st = state_with_content();
    // 80 列：没有侧边栏，消息区从行 2 开始（header 1 行 + 空行 1 行）
    let mut t = term(80, 24);
    t.draw(|f| render(f, &mut st)).unwrap();
    let buf = t.backend().buffer();
    let row = (0..buf.area.height)
        .find(|&y| row_text(buf, y).contains("已就绪"))
        .expect("消息内容没画出来");
    let x = col_of(buf, row, "已就绪").unwrap();

    // 按下 → 拖到这段文字的最后一列
    st.apply_key(Key::Click(x, row));
    st.apply_key(Key::Drag(x + 4, row));
    assert_eq!(st.selection(), Some(((x, row), (x + 4, row))));

    // 再画一帧：整段文字的每个格子都要带上选中底色（宽字符只算首格）
    let mut t = term(80, 24);
    t.draw(|f| render(f, &mut st)).unwrap();
    let buf = t.backend().buffer();
    let want = crate::tui::theme::theme().selection;
    assert_eq!(buf[(x, row)].bg, want, "首字要高亮");
    assert_eq!(buf[(x + 4, row)].bg, want, "末字要高亮");
    assert_ne!(
        buf[(x + 6, row)].bg,
        want,
        "选区右边的字不该被涂上"
    );

    // 松开 → 复制，内容就是这三个字（不会把左侧缩进或行尾空格带上）
    st.apply_key(Key::Release(x + 4, row));
    assert_eq!(st.take_clipboard().as_deref(), Some("已就绪"));
}

// ==================== 滚动 ====================

#[test]
fn paging_shows_older_content_and_reports_it() {
    let mut st = state();
    let long: String = (1..=60).map(|i| format!("第 {i} 行\n")).collect();
    st.apply(UiEvent::Notice(long));
    let text = draw(&mut st, 80, 20);
    assert!(text.contains("第 60 行"), "默认跟随底部: {text}");

    st.apply_key(Key::PageUp);
    let text = draw(&mut st, 80, 20);
    assert!(
        !text.contains("第 60 行"),
        "上翻之后底部内容应离开视口: {text}"
    );
    assert!(text.contains("↑ "), "footer 要提示已上翻: {text}");
    // 上翻之后：输入块顶部那一行右边出现「跳转到底部」，footer 不再提 Esc
    assert!(text.contains("跳转到底部"), "非底部时要给出回到底部的入口: {text}");
    assert!(!text.contains("Esc"), "Esc 不再承担「回到底部」: {text}");

    // Esc（空闲）不再改变滚动位置（那个职责搬到可点的按钮上）
    st.apply_key(Key::Esc);
    let text = draw(&mut st, 80, 20);
    assert!(!text.contains("第 60 行"), "Esc 不该改变滚动位置: {text}");

    // 点「跳转到底部」= 回到底部并恢复跟随；按钮随之消失
    let (x, y) = find_text_last(&mut st, 80, 20, "跳转到底部").expect("非底部时应能点到跳转按钮");
    st.apply_key(Key::Click(x, y));
    let text = draw(&mut st, 80, 20);
    assert!(text.contains("第 60 行"), "点一下就该回到底部: {text}");
    assert!(!text.contains("跳转到底部"), "到底之后按钮消失: {text}");
}

// ==================== conhost 硬约定 ====================

/// 约定 #1：右侧 `RIGHT_MARGIN` 列一格都不许写（三种屏都要守：常规 / 浮层 / 首页）
#[test]
fn nothing_is_drawn_in_the_right_margin() {
    // ① 常规布局：消息 + 正文 + 授权浮层
    let mut normal = state_with_content();
    submit(&mut normal, "帮我看看这个文件");
    normal.apply(UiEvent::TextDelta {
        message_id: "m1".into(),
        delta: "# 标题\n这是一个很长的正文，用来把宽度撑满，看看会不会写到右边去。".into(),
    });
    normal.apply(UiEvent::Interaction {
        request_id: "r1".into(),
        kind: "confirm_command_native".into(),
        data: json!({ "title": "t", "desc": "d", "risk": "r" }),
    });
    // ② 无会话首页（字标 / 居中输入块 / 提示行 / 版本号）
    let mut home = state();
    // ③ 常规布局 + 命令补全浮层
    let mut completing = state_with_content();
    type_text(&mut completing, "/");

    for (name, st) in [
        ("常规", &mut normal),
        ("首页", &mut home),
        ("补全", &mut completing),
    ] {
        for (w, h) in [(100u16, 24u16), (60, 16), (40, 10)] {
            let mut t = term(w, h);
            t.draw(|f| render(f, st)).unwrap();
            let buf = t.backend().buffer();
            for y in 0..buf.area.height {
                for x in (buf.area.width - RIGHT_MARGIN)..buf.area.width {
                    let cell = &buf[(x, y)];
                    assert_eq!(
                        cell.fg,
                        ratatui::style::Color::Reset,
                        "{name} {w}x{h} ({x},{y}) 写了前景"
                    );
                    assert_eq!(
                        cell.bg,
                        ratatui::style::Color::Reset,
                        "{name} {w}x{h} ({x},{y}) 写了底色"
                    );
                }
            }
        }
    }
}

/// 约定 #2：撑满宽度的行不许出现歧义宽度字符（终端按 2 列推进、ratatui 按 1 列）
#[test]
fn padded_rows_avoid_ambiguous_width_chars() {
    let mut normal = state_with_content();
    normal.apply(UiEvent::ContextUsage {
        tokens: Some(40_000),
    });
    normal.apply(UiEvent::Usage { total: 1234 });
    submit(&mut normal, "hi");
    // 首页与补全浮层也要守同一条（字标特意做成纯 ASCII，见 view/home.rs）
    let mut home = state();
    let mut completing = state_with_content();
    type_text(&mut completing, "/");

    for (name, st) in [
        ("常规", &mut normal),
        ("首页", &mut home),
        ("补全", &mut completing),
    ] {
        let mut t = term(110, 24);
        t.draw(|f| render(f, st)).unwrap();
        let buf = t.backend().buffer();
        for y in 0..buf.area.height {
            let row = row_text(buf, y);
            let ambiguous = row
                .chars()
                .filter(|ch| UnicodeWidthChar::width_cjk(*ch) != UnicodeWidthChar::width(*ch))
                .count();
            assert!(
                ambiguous <= 1,
                "{name} 第 {y} 行有 {ambiguous} 个歧义宽度字符（撑满宽度的行最多只能有左侧竖条那一个）: {row:?}"
            );
        }
    }
}

/// 约定 #3：极小终端不 panic（用户拖窗口时会真的发生）
#[test]
fn tiny_terminals_do_not_panic() {
    let mut st = state();
    st.apply(UiEvent::Interaction {
        request_id: "r1".into(),
        kind: "user_choice".into(),
        data: json!({ "question": "q", "options": ["A", "B", "C", "D", "E", "F"] }),
    });
    // 补全浮层也要能缩到极小（候选比可用行多）
    let mut completing = state_with_content();
    type_text(&mut completing, "/");
    for st in [&mut st, &mut completing] {
        for (w, h) in [(20u16, 6u16), (12, 5), (8, 4), (4, 2), (1, 1)] {
            let mut t = term(w, h);
            t.draw(|f| render(f, st)).unwrap();
        }
    }
}

// ==================== 历史窗口（真消息 + 上滑回补） ====================

/// 切会话 / 续连：历史按**真消息**渲染（用户块带竖条面板、助手正文），
/// 不再是早先那套 `[你]/[AI]` 的单行摘要
#[test]
fn opening_a_session_renders_real_messages() {
    let mut st = state();
    st.apply(UiEvent::SessionOpened {
        history: vec![
            OutLine::new(LineKind::User, "上次的问题"),
            OutLine::new(LineKind::Assistant, "上次的回答"),
        ],
        has_more: false,
    });
    let text = draw(&mut st, 100, 24);
    assert!(text.contains("▌  上次的问题"), "用户消息要带竖条面板: {text}");
    assert!(text.contains("上次的回答"), "助手正文要完整显示: {text}");
    assert!(!text.contains("[AI]"), "不再有角色前缀: {text}");
    assert!(!text.contains("历史预览"), "不再是预览摘要: {text}");
}

/// 顶部提示只在「上面还有更早的」时出现；发出请求后换成「正在加载」
#[test]
fn the_top_hint_shows_only_while_more_history_exists() {
    let mut st = state();
    st.apply(UiEvent::SessionOpened {
        history: vec![OutLine::new(LineKind::User, "最新一问")],
        has_more: false,
    });
    assert!(
        !draw(&mut st, 100, 24).contains("上滚加载更早的消息"),
        "没有更早的就不该有提示"
    );

    st.apply(UiEvent::SessionOpened {
        history: vec![OutLine::new(LineKind::User, "最新一问")],
        has_more: true,
    });
    assert!(draw(&mut st, 100, 24).contains("上滚加载更早的消息"));

    // 发出「加载更早」的请求 → 顶部换成「正在加载」（用户才知道滚了是有反应的）
    st.need_history();
    assert_eq!(st.take_history_request(), Some(Action::LoadOlderHistory));
    let text = draw(&mut st, 100, 24);
    assert!(text.contains("正在加载更早的消息"), "{text}");
}

/// 内容铺不满一屏 → 主动要一页（不能让用户对着一半空白猜「是不是没加载完」）
#[test]
fn a_short_history_keeps_loading_until_it_fills_the_screen() {
    let mut st = state();
    st.apply(UiEvent::SessionOpened {
        history: vec![OutLine::new(LineKind::User, "一句话")],
        has_more: true,
    });
    draw(&mut st, 100, 24);
    assert_eq!(st.take_history_request(), Some(Action::LoadOlderHistory));
}

/// 一屏都铺满了就不自己主动要（只在用户真的滑到顶时才要）
#[test]
fn a_full_screen_does_not_ask_for_more_on_its_own() {
    let mut st = state();
    let long: String = (1..=60).map(|i| format!("第 {i} 行\n")).collect();
    st.apply(UiEvent::SessionOpened {
        history: vec![OutLine::new(LineKind::User, long)],
        has_more: true,
    });
    draw(&mut st, 100, 24);
    assert_eq!(st.take_history_request(), None);
}

// ==================== 无会话首页 ====================

/// 首页：字标 + 居中输入块 + 提示行 + 右下角版本号，**没有** header（也就不显示会话标题）
#[test]
fn home_screen_shows_logo_prompt_hints_and_version() {
    let mut st = state();
    let text = draw(&mut st, 100, 26);
    // 字标（纯 ASCII，见 view/home.rs）
    assert!(text.contains("_ __"), "字标没画出来: {text}");
    // 输入块：占位提示 + 元信息行（模型）
    assert!(text.contains("问点什么"), "{text}");
    assert!(text.contains("virlen | deepseek-chat"), "{text}");
    // 提示行：左工作目录（全路径）、右键位
    assert!(text.contains("E:/code/virlen/virlen-app"), "{text}");
    assert!(text.contains("Tab 补全"), "{text}");
    // 右下角版本号
    assert!(text.contains(env!("CARGO_PKG_VERSION")), "{text}");
    // 首页不放 header
    assert!(!text.contains("重构 tui"), "首页不该有会话标题: {text}");
}

/// 输入块在首页里是**居中**的（左右留白相等）
#[test]
fn home_prompt_block_is_centered() {
    let mut st = state();
    // 88 列：窄于侧边栏阈值（≥ 89 才画），否则主区被吃掉 27 列、输入块只能铺满，
    // 那就测不出「居中」了
    let mut t = term(88, 26);
    t.draw(|f| render(f, &mut st)).unwrap();
    let buf = t.backend().buffer();
    let mut y = None;
    for cy in 0..buf.area.height {
        if row_text(buf, cy).contains("问点什么") {
            y = Some(cy);
        }
    }
    let y = y.expect("占位提示没画出来");
    let mut bar = None;
    for cx in 0..buf.area.width {
        if buf[(cx, y)].symbol() == "▌" {
            bar = Some(cx);
            break;
        }
    }
    // 内容宽度 88 - RIGHT_MARGIN、输入块最宽 76 → 块左缘留白 (86 - 76) / 2 = 5，
    // 再加输入块自己的 1 列外边距 → 竖条在第 6 列
    assert_eq!(
        bar,
        Some((88 - RIGHT_MARGIN - 76) / 2 + prompt::MARGIN_X),
        "输入块没有居中"
    );
}

/// 窄终端里字标让位（先保住能用的东西：输入块与提示行）
#[test]
fn home_screen_drops_the_logo_when_narrow() {
    let mut st = state();
    let text = draw(&mut st, 44, 20);
    assert!(!text.contains("_ __"), "窄终端不画字标: {text}");
    assert!(text.contains("问点什么"), "{text}");
}

/// 第一句话一发出去就切回常规布局
#[test]
fn first_message_leaves_the_home_screen() {
    let mut st = state();
    assert!(st.landing());
    submit(&mut st, "你好");
    assert!(!st.landing());
    let text = draw(&mut st, 100, 24);
    assert!(text.contains("重构 tui"), "常规布局有 header: {text}");
    assert!(!text.contains("_ __"), "首页字标应该消失了: {text}");
}

// ==================== 命令补全浮层 ====================

fn type_text(st: &mut UiState, s: &str) {
    for c in s.chars() {
        st.apply_key(Key::Char(c));
    }
}

/// 敲 `/` 就弹出全部候选（带说明），而且都画在输入块**上方**
#[test]
fn completion_popup_lists_commands_above_the_prompt() {
    let mut st = state_with_content();
    type_text(&mut st, "/");
    let text = draw(&mut st, 100, 30);
    for c in [
        "/compress",
        "/copy",
        "/exit",
        "/help",
        "/model",
        "/new",
        "/sessions",
        "/status",
        "/usage",
    ] {
        assert!(text.contains(c), "缺少 {c}: {text}");
    }
    assert!(text.contains("退出会话"), "候选要带说明: {text}");

    // 位置：候选行在输入块（元信息行）**上方**
    let mut t = term(100, 30);
    t.draw(|f| render(f, &mut st)).unwrap();
    let buf = t.backend().buffer();
    let (mut popup, mut block) = (None, None);
    for y in 0..buf.area.height {
        let line = row_text(buf, y);
        if line.contains("/compress") {
            popup = Some(y);
        }
        if line.contains("virlen | deepseek-chat") {
            block = Some(y);
        }
    }
    assert!(popup.unwrap() < block.unwrap(), "浮层应贴在输入块上方");
}

/// 过滤：`/he` 只剩一条（其余命令都消失）
#[test]
fn completion_popup_filters_as_you_type() {
    let mut st = state_with_content();
    type_text(&mut st, "/he");
    let text = draw(&mut st, 100, 30);
    assert!(text.contains("/help"), "{text}");
    assert!(!text.contains("/status"), "其余命令应被过滤: {text}");
    // `/help `（已进入参数阶段）不再弹浮层
    type_text(&mut st, "lp ");
    let text = draw(&mut st, 100, 30);
    assert!(!text.contains("/status"), "{text}");
    assert!(st.completion_items().is_empty());
}

/// Esc 关掉之后页面上就真的没有浮层了（不能让候选遮着消息区）
#[test]
fn completion_popup_disappears_after_escape() {
    let mut st = state_with_content();
    type_text(&mut st, "/");
    assert!(draw(&mut st, 100, 30).contains("/status"));
    st.apply_key(Key::Esc);
    let text = draw(&mut st, 100, 30);
    assert!(!text.contains("/status"), "{text}");
    assert!(!st.should_quit, "Esc 关浮层不该退出");
}

/// 菜单必须一眼看全：命令条数一旦超过浮层行数，末尾那几条在菜单里会**直接看不见**
/// （没有“列表还能滚”的视觉提示，用户只会以为命令没了）。
#[test]
fn command_menu_fits_every_command() {
    assert!(
        usize::from(completion::MAX_ROWS) >= crate::tui::commands::COMPLETIONS.len(),
        "加命令时要同步调大 completion::MAX_ROWS（否则末尾命令看不见）"
    );
}

/// `@` 文件补全：单列路径，长路径从**左边**截（尾部才是文件名）
#[test]
fn file_completion_popup_shows_paths() {
    let mut st = state_with_content();
    st.apply(UiEvent::FileIndex(vec![
        "src-tauri/virlen-cli/src/tui/app.rs".into(),
        "README.md".into(),
    ]));
    type_text(&mut st, "看看 @app");
    let text = draw(&mut st, 100, 30);
    assert!(text.contains("@src-tauri/virlen-cli/src/tui/app.rs"), "{text}");
    // 不和命令补全混在一起（`@` 触发时不该出现 `/status`）
    assert!(!text.contains("/status"), "{text}");
}

// ==================== 渲染性能（行缓存 + 可见切片） ====================

/// 纯滚动帧**一行都不重排**（「滚动卡顿」的回归钉）
///
/// 旧写法每帧重建整段 transcript（markdown 重解析 + 两次全量折行），一帧开销跟对话长度走；
/// 现在行与高度都缓存，滚动只是换个切片。这条用例看的是「重排次数」，不是像素。
#[test]
fn scrolling_and_redrawing_never_rebuilds_the_transcript() {
    let mut st = state();
    let long: String = (1..=200).map(|i| format!("第 {i} 行\n")).collect();
    st.apply(UiEvent::Notice(long));
    draw(&mut st, 80, 20);
    let built = st.rows_builds();

    // 反复上翻 + 重绘：全是纯滚动帧，缓存必须命中
    for _ in 0..3 {
        st.apply_key(Key::PageUp);
        draw(&mut st, 80, 20);
    }
    assert_eq!(st.rows_builds(), built, "纯滚动帧不该重排整段对话");

    // 内容变了 → 必须重排（多一行提示也不能沿用旧切片）
    st.apply(UiEvent::Notice("新的一行".into()));
    draw(&mut st, 80, 20);
    assert_eq!(st.rows_builds(), built + 1, "内容变了要重排");

    // 宽度变了 → 必须重排（折行只在该宽度下成立）
    draw(&mut st, 60, 20);
    assert_eq!(st.rows_builds(), built + 2, "宽度变了要重排");
}

/// 切片渲染不能丢内容：一路滚到顶，第一行必须在屏上
///（= `max_scroll` 与真实折行高度一致，差一行就会把第一行切掉）
#[test]
fn the_top_of_a_long_transcript_is_reachable() {
    let mut st = state();
    let long: String = (1..=200).map(|i| format!("第 {i} 行\n")).collect();
    st.apply(UiEvent::Notice(long));
    // 先画一帧（`view_rows` 才会被下发，PgUp 的步长靠它）
    draw(&mut st, 80, 20);
    for _ in 0..40 {
        st.apply_key(Key::PageUp);
        draw(&mut st, 80, 20);
    }
    let text = draw(&mut st, 80, 20);
    assert!(text.contains("第 1 行"), "滑到最顶要看到第一行: {text}");
    assert!(!text.contains("第 200 行"), "底部内容该离开视口: {text}");
}

// ==================== 侧边栏 ====================

/// 侧边栏：会话清单 + 当前会话带竖条 + 底部「新建会话」+ 放不下时标题行给 `起点-终点/总数`
#[test]
fn sidebar_lists_sessions_and_a_new_session_action() {
    let mut st = state_with_content();
    st.apply(UiEvent::SessionList(session_list()));
    let text = draw(&mut st, 120, 24);
    assert!(text.contains("会话"), "侧边栏标题: {text}");
    assert!(text.contains("▌会话 00"), "当前会话要带竖条: {text}");
    assert!(text.contains("+ 新建会话"), "底部动作行: {text}");
    assert!(
        text.contains("1-20/30"),
        "放不下时标题行要给区间与总数: {text}"
    );
}

/// 点侧边栏的一条会话 = 切过去（坐标来自真实渲染）
#[test]
fn clicking_a_sidebar_session_switches_to_it() {
    let mut st = state_with_content();
    st.apply(UiEvent::SessionList(session_list()));
    let (x, y) = find_text(&mut st, 120, 24, "会话 02").expect("清单里应有会话 02");
    assert_eq!(
        st.apply_key(Key::Click(x, y)),
        Some(Action::SwitchSession("s02".into()))
    );
}

/// 侧边栏滚轮：一格 2 条；滚动后**点击仍落到清单里的真实下标**（不是屏幕行号）
#[test]
fn the_sidebar_scrolls_with_the_wheel_and_rows_keep_their_identity() {
    let mut st = state_with_content();
    st.apply(UiEvent::SessionList(session_list()));
    let text = draw(&mut st, 120, 24);
    assert!(text.contains("会话 02"), "首屏从最新开始: {text}");

    // 指针落在侧边栏上（x < 侧边栏宽度）→ 滚的是会话清单，一格 2 条
    st.apply_key(Key::WheelDown(3, 5));
    st.apply_key(Key::WheelDown(3, 5));
    let text = draw(&mut st, 120, 24);
    assert!(text.contains("会话 04"), "一格 2 条、滚两格到 04: {text}");
    assert!(!text.contains("会话 02"), "滚出去的会话应从屏上消失: {text}");

    // 首行现在是「会话 04」→ 点「会话 06」必须切到 s06（不是 s02）
    let (x, y) = find_text(&mut st, 120, 24, "会话 06").expect("滚动后应能看到会话 06");
    assert_eq!(
        st.apply_key(Key::Click(x, y)),
        Some(Action::SwitchSession("s06".into())),
        "点击用的是清单真实下标"
    );
}

// ==================== 鼠标点击（输入块 / 面板行） ====================

/// 点输入块元信息行的模型名 = 敲 `/model`
#[test]
fn clicking_the_model_name_opens_the_model_picker() {
    let mut st = state_with_content();
    let (x, y) = find_text_last(&mut st, 100, 24, "deepseek-chat").expect("元信息行应有模型名");
    assert_eq!(
        st.apply_key(Key::Click(x, y)),
        Some(Action::Slash(Slash::Model(ModelArg::List)))
    );
}

/// 点品牌字（header 里的 virlen）什么也不做（没有登记成可点区域）
#[test]
fn clicking_the_brand_label_does_nothing() {
    let mut st = state_with_content();
    let (x, y) = find_text(&mut st, 100, 24, "virlen").expect("header 应有品牌字");
    assert_eq!(st.apply_key(Key::Click(x, y)), None);
    assert!(st.picker().is_none());
}

/// 点面板的候选行 = 高亮到该行并确认
#[test]
fn clicking_a_picker_row_picks_that_option() {
    let mut st = state_with_content();
    type_text(&mut st, "/compress");
    st.apply_key(Key::Enter);
    assert!(st.picker().is_some());
    let (x, y) = find_text(&mut st, 100, 24, "AI 摘要").expect("面板里应有 AI 摘要");
    assert_eq!(
        st.apply_key(Key::Click(x, y)),
        Some(Action::Compress(CompressMode::Ai))
    );
}

/// 面板开着时点模型名不该弹第二个面板（鼠标归浮层）
#[test]
fn clicking_the_model_name_while_a_picker_is_open_is_ignored() {
    let mut st = state_with_content();
    st.apply(UiEvent::SessionChoices(vec![SessionChoice {
        id: "s-cur".into(),
        label: "重构 tui | 刚刚".into(),
        title: "重构 tui".into(),
        current: true,
    }]));
    assert!(st.picker().is_some());
    let (x, y) = find_text_last(&mut st, 100, 24, "deepseek-chat").expect("元信息行应有模型名");
    assert_eq!(st.apply_key(Key::Click(x, y)), None);
    assert!(st.picker().is_some(), "已有的面板不该被点击关掉");
}

// ==================== 模型 / 强度 / 设置面板 ====================

/// 模型面板：按 Provider 分组，只展开当前那一组，顶部带搜索行
#[test]
fn model_picker_shows_provider_groups_and_a_search_box() {
    let mut st = state_with_content();
    st.apply(UiEvent::ModelChoices {
        groups: vec![
            ModelGroup {
                provider_id: "p1".into(),
                label: "本地".into(),
                models: vec!["m1".into(), "m2".into()],
                current: true,
            },
            ModelGroup {
                provider_id: "p2".into(),
                label: "远端".into(),
                models: vec!["x1".into()],
                current: false,
            },
        ],
        current: "m1".into(),
    });
    let text = draw(&mut st, 120, 26);
    assert!(text.contains("切换模型：全部 Provider"), "{text}");
    assert!(text.contains("本地"), "{text}");
    assert!(text.contains("[m1（当前）]"), "当前模型应预选: {text}");
    assert!(text.contains("+ 远端"), "非当前 Provider 的组默认折叠: {text}");
    assert!(!text.contains("x1"), "折叠组里的模型不列出来: {text}");
}

/// 输入块元信息行显示强度（生效值），点一下开强度面板
#[test]
fn prompt_shows_the_effort_and_clicking_it_opens_the_picker() {
    let mut st = state_with_content();
    st.apply(UiEvent::ReasoningEffort {
        current: Some("high".into()),
        default: "medium".into(),
        levels: vec!["low".into(), "medium".into(), "high".into()],
    });
    let text = draw(&mut st, 120, 24);
    assert!(text.contains("强度 高"), "{text}");

    let (x, y) = find_text_last(&mut st, 120, 24, "强度").expect("元信息行应有强度");
    assert_eq!(st.apply_key(Key::Click(x, y)), None);
    assert_eq!(st.picker().unwrap().purpose, PickerPurpose::Effort);
    assert!(draw(&mut st, 120, 24).contains("推理强度：模型思考档位"));
}

/// Provider 没声明档位时元信息行不放「强度 -」（点了也开不出面板，不如不画）
#[test]
fn prompt_hides_the_effort_when_the_provider_declares_no_levels() {
    let mut st = state_with_content();
    st.apply(UiEvent::ReasoningEffort {
        current: None,
        default: String::new(),
        levels: Vec::new(),
    });
    let text = draw(&mut st, 120, 24);
    assert!(!text.contains("强度"), "{text}");
}

/// 设置面板：每项一行、当前值 / 默认值都在，底部给键位提示
#[test]
fn settings_picker_lists_rows_with_values_and_a_hint() {
    let mut st = state_with_content();
    st.apply(UiEvent::Settings {
        values: settings_map(json!({ "sandboxMode": "off" })),
        focus: None,
    });
    let text = draw(&mut st, 120, 26);
    assert!(text.contains("设置：与桌面端共享 app_settings"), "{text}");
    assert!(text.contains("沙盒模式"), "{text}");
    assert!(text.contains("off 裸跑"), "库里那个值要显示出来: {text}");
    assert!(text.contains("默认"), "没改过的项显示默认值: {text}");
    assert!(text.contains("Enter 修改"), "键位提示: {text}");
}

/// 二级面板：列出该键的可选值并预选当前生效的那个
#[test]
fn setting_value_picker_shows_choices_and_marks_the_current_one() {
    let mut st = state_with_content();
    st.apply(UiEvent::Settings {
        values: settings_map(json!({ "sandboxMode": "off" })),
        focus: None,
    });
    // 声明顺序：0 上下文窗口 / 1 默认压缩方式 / 2 沙盒模式
    st.apply_key(Key::Down);
    st.apply_key(Key::Down);
    st.apply_key(Key::Enter);
    assert_eq!(
        st.picker().unwrap().purpose,
        PickerPurpose::SettingValue("sandboxMode")
    );
    let text = draw(&mut st, 120, 26);
    assert!(text.contains("设置：沙盒模式"), "{text}");
    assert!(text.contains("on 写隔离"), "{text}");
    assert!(text.contains("[off 裸跑"), "当前值应预选: {text}");
}
