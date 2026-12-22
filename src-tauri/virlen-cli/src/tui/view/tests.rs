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

/// 这一行的内容是不是**顶到了右侧保留区**（= 撑满宽度的行）
///
/// 约定 #2 管的是「撑满行里的歧义宽度字符会把尾巴推进保留列」。居中 / 短行（首页字标、正文）
/// 就算错位也不会碰到保留区，不归它管（字标本身就是块状艺术字，见 `view/home.rs`）。
fn reaches_right_edge(buf: &ratatui::buffer::Buffer, y: u16) -> bool {
    let limit = buf.area.width.saturating_sub(RIGHT_MARGIN + 1);
    let mut x = 0u16;
    while x < buf.area.width {
        let sym = buf[(x, y)].symbol();
        if x >= limit && !sym.trim().is_empty() {
            return true;
        }
        x += UnicodeWidthStr::width(sym).max(1) as u16;
    }
    false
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
        body: String::new(),
        ui: None,
        ms: Some(4200),
    });
    let text = draw(&mut st, 100, 30);
    assert!(text.contains("✓ execute_command"), "{text}");
    assert!(text.contains("cargo test"), "{text}");
    assert!(text.contains("⎿ 88 passed"), "{text}");
    // 耗时落在 detail 尾部（引擎给的 `elapsedMs`）
    assert!(text.contains("4.2s"), "{text}");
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
    assert_eq!(
        st.take_clipboard().map(|j| j.text),
        Some("已就绪".to_string())
    );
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

/// 约定 #2：**撑满宽度**的行（header / 输入块元信息 / footer / 浮层行）不许出现歧义宽度字符
#[test]
fn padded_rows_avoid_ambiguous_width_chars() {
    let mut normal = state_with_content();
    normal.apply(UiEvent::ContextUsage {
        tokens: Some(40_000),
    });
    normal.apply(UiEvent::Usage { total: 1234 });
    submit(&mut normal, "hi");
    // 首页与补全浮层也要守同一条（字标是块状艺术字，不撑满宽度 → 不归这条管）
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
            if !reaches_right_edge(buf, y) {
                continue;
            }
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
    // 字标（块状艺术字，见 view/home.rs）：取中间一行的字形片段
    assert!(text.contains("██████╗ ██╗"), "字标没画出来: {text}");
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
    assert!(!text.contains("██████╗"), "窄终端不画字标: {text}");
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
    assert!(!text.contains("██████╗"), "首页字标应该消失了: {text}");
}

// ==================== 命令补全浮层 ====================

fn type_text(st: &mut UiState, s: &str) {
    for c in s.chars() {
        st.apply_key(Key::Char(c));
    }
}

/// 敲 `/` 就弹出全部候选（带说明），而且都画在输入块**上方**
///
/// 用 40 行终端：命令已有 23 条，浮层高度受「输入块上方剩余行数」限制，30 行下末尾几条
/// 只能靠 ↓ 滚出来（窗口会跟着高亮项走）。这里验的是「够高的终端上一屏看全」。
#[test]
fn completion_popup_lists_commands_above_the_prompt() {
    let mut st = state_with_content();
    type_text(&mut st, "/");
    let text = draw(&mut st, 100, 40);
    for c in [
        "/agent",
        "/cd",
        "/compress",
        "/copy",
        "/exit",
        "/help",
        "/model",
        "/new",
        "/sessions",
        "/status",
        "/usage",
        "/find",
        "/think",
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

/// Agent 面板：标题 / 候选 / 键位提示（翻页 + 搜索）都要看得见
#[test]
fn agent_picker_draws_candidates_and_the_paging_hint() {
    let mut st = state_with_content();
    st.apply(UiEvent::AgentChoices(vec![
        crate::tui::state::AgentChoice {
            id: "a1".into(),
            label: "只读助手 · 只能看文件".into(),
            current: false,
        },
        crate::tui::state::AgentChoice {
            id: "a2".into(),
            label: "全能助手（当前）".into(),
            current: true,
        },
    ]));
    let text = draw(&mut st, 100, 30);
    assert!(text.contains("切换 Agent"), "{text}");
    assert!(text.contains("只读助手"), "{text}");
    assert!(text.contains("PgUp"), "长清单要告诉用户能翻页: {text}");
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

/// 光标停在分组头上时整行反显（键盘移到头上必须有反馈，否则看着像按坏了）
#[test]
fn the_group_header_under_the_cursor_is_highlighted() {
    let mut st = state_with_content();
    st.apply(UiEvent::ModelChoices {
        groups: vec![
            ModelGroup {
                provider_id: "p1".into(),
                label: "本地".into(),
                models: vec!["m1".into()],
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
    st.apply_key(Key::Down); // m1（唯一可见项）→ 「远端」分组头
    let mut t = term(120, 26);
    t.draw(|f| render(f, &mut st)).unwrap();
    let buf = t.backend().buffer();
    let modifier_at = |needle: &str| {
        let y = (0..buf.area.height)
            .find(|y| row_text(buf, *y).contains(needle))
            .unwrap_or_else(|| panic!("应画出 {needle}"));
        let x = col_of(buf, y, needle).unwrap_or_else(|| panic!("应找到 {needle}"));
        buf[(x, y)].modifier
    };
    assert!(
        modifier_at("远端").contains(ratatui::style::Modifier::REVERSED),
        "光标所在的分组头应反显"
    );
    assert!(
        !modifier_at("本地").contains(ratatui::style::Modifier::REVERSED),
        "其余分组头不反显"
    );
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
    // 声明顺序：0 上下文窗口 / 1 上下文阈值 / 2 默认压缩方式 / 3 沙盒模式
    st.apply_key(Key::Down);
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

// ==================== 工具块展开（产品 PA）/ Esc 双击（PC） ====================

/// 一份 30 行的工具结果正文（超过展开上限 20 行）
fn long_tool_body() -> String {
    (1..=30)
        .map(|i| format!("输出行 {i}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// 一条带正文的工具结果（折叠态）
fn state_with_tool_body() -> UiState {
    let mut st = state_with_content();
    submit(&mut st, "跑测试");
    st.apply(UiEvent::ToolStart {
        id: "tc1".into(),
        name: "execute_command".into(),
        detail: "cargo test".into(),
    });
    st.apply(UiEvent::ToolDone {
        ok: true,
        chars: long_tool_body().chars().count(),
        preview: "输出行 1".into(),
        body: long_tool_body(),
        ui: None,
        ms: None,
    });
    st
}

/// 折叠态给一句「Ctrl+O 展开」；点摘要行就展开；展开后前 20 行 + 尾部计数都在，且不越界
#[test]
fn tool_block_expands_on_click_and_stays_inside_the_frame() {
    let mut st = state_with_tool_body();
    let rows = testkit::frame_rows(&mut st, 80, 30);
    assert!(rows.iter().any(|r| r.contains("Ctrl+O 展开")), "{rows:?}");
    assert!(
        !rows.iter().any(|r| r.contains("输出行 10")),
        "折叠态不能有正文: {rows:?}"
    );

    let (x, y) = find_text(&mut st, 80, 30, "Ctrl+O 展开").expect("提示行必须能点到");
    st.apply_key(Key::Click(x, y));

    let rows = testkit::frame_rows(&mut st, 80, 30);
    assert!(rows.iter().any(|r| r.contains("输出行 10")), "{rows:?}");
    assert!(
        rows.iter().any(|r| r.contains("共 30 行，已显示前 20 行")),
        "超过上限要报行数: {rows:?}"
    );
    testkit::assert_fits("展开的工具块", &rows, 80);
    testkit::assert_no_double_ambiguous("展开的工具块", &rows);

    // 再点一下（或 Ctrl+O）收起
    st.apply_key(Key::ToggleToolBlock);
    let rows = testkit::frame_rows(&mut st, 80, 30);
    assert!(
        !rows.iter().any(|r| r.contains("输出行 10")),
        "收起后正文要消失: {rows:?}"
    );
}

/// 80 列窄终端下：展开的长行也不越界、不串行（三条硬约定里的 1 与 3）
#[test]
fn expanded_tool_block_fits_a_narrow_terminal() {
    let mut st = state_with_tool_body();
    st.apply_key(Key::ToggleToolBlock);
    for width in [80u16, 60, 40] {
        let rows = testkit::frame_rows(&mut st, width, 30);
        testkit::assert_fits("窄终端展开", &rows, width);
        testkit::assert_no_double_ambiguous("窄终端展开", &rows);
    }
}

/// 回合中按一次 Esc：不取消，footer 提示「再按一次」；再按一次才取消
#[test]
fn esc_asks_for_confirmation_in_the_footer() {
    let mut st = state_with_content();
    submit(&mut st, "跑个长任务");
    assert_eq!(st.apply_key(Key::Esc), None, "第一次 Esc 不得取消回合");
    let rows = testkit::frame_rows(&mut st, 100, 24);
    assert!(
        rows.iter().any(|r| r.contains("再按一次 Esc 取消回合")),
        "{rows:?}"
    );
    testkit::assert_fits("Esc 待确认", &rows, 100);
    testkit::assert_no_double_ambiguous("Esc 待确认", &rows);
    assert_eq!(st.apply_key(Key::Esc), Some(Action::Cancel));
}

// ==================== W2-PD：diff 视图 ====================

/// 造一条 `edit_file` 结果（带 `uiData.edits`）
fn state_with_edit() -> UiState {
    let mut st = state_with_content();
    st.apply(UiEvent::ToolStart {
        id: "t1".into(),
        name: "edit_file".into(),
        detail: "src/foo.rs".into(),
    });
    st.apply(UiEvent::ToolDone {
        ok: true,
        chars: 30,
        preview: "File edited: src/foo.rs".into(),
        body: "File edited: src/foo.rs".into(),
        ui: Some(json!({
            "fullPath": "src/foo.rs",
            "edits": [{ "oldStartLine": 5, "oldString": "let a = 1;", "newString": "let a = 2;" }]
        })),
        ms: None,
    });
    st
}

/// 折叠态：调用行带 `±` 统计，结果行提示可展开
#[test]
fn edit_block_shows_diff_stats_when_collapsed() {
    let mut st = state_with_edit();
    let text = draw(&mut st, 100, 30);
    assert!(text.contains("1 处 · +1/-1"), "{text}");
    assert!(text.contains("Ctrl+O 展开"), "{text}");
    assert!(!text.contains("let a = 2;"), "没展开时不画 diff: {text}");
}

/// 展开态：画 unified diff（`-` 旧行 / `+` 新行 / 块头带行号），字符上不上色不影响断言
#[test]
fn expanded_edit_block_renders_a_unified_diff() {
    let mut st = state_with_edit();
    st.apply_key(Key::ToggleToolBlock);
    let rows = testkit::frame_rows(&mut st, 100, 30);
    assert!(rows.iter().any(|r| r.contains("-- src/foo.rs:5 --")), "{rows:?}");
    assert!(rows.iter().any(|r| r.contains("-    5  let a = 1;")) || rows.iter().any(|r| r.contains("-   5  let a = 1;")), "{rows:?}");
    assert!(rows.iter().any(|r| r.contains("+ " ) && r.contains("let a = 2;")), "{rows:?}");
    assert!(rows.iter().any(|r| r.contains("Ctrl+O 收起")), "{rows:?}");
    testkit::assert_fits("展开 diff", &rows, 100);
}

// ==================== W2-PE：思考折叠区 ====================

fn state_with_thinking() -> UiState {
    let mut st = state_with_content();
    st.apply(UiEvent::ReasoningDelta {
        message_id: "m1".into(),
        delta: "先读文件\n再看测试".into(),
    });
    st.apply(UiEvent::TextDelta {
        message_id: "m1".into(),
        delta: "改好了".into(),
    });
    st
}

/// 折叠态：只有一行 `▸ 思考（N 字）`，而且它在正文**上方**
#[test]
fn thinking_is_one_line_above_the_answer() {
    let mut st = state_with_thinking();
    let text = draw(&mut st, 100, 30);
    assert!(text.contains("▸ 思考（9 字）"), "{text}");
    assert!(!text.contains("先读文件"), "折叠时不该画正文: {text}");
    let (_, think_row) = find_text(&mut st, 100, 30, "▸ 思考").unwrap();
    let (_, answer_row) = find_text(&mut st, 100, 30, "改好了").unwrap();
    assert!(think_row < answer_row, "思考要在正文上方");
}

/// 点那一行就展开（可点区域是渲染期登记的，用真实坐标点）
#[test]
fn clicking_the_thinking_row_expands_it() {
    let mut st = state_with_thinking();
    let (x, y) = find_text(&mut st, 100, 30, "▸ 思考").unwrap();
    st.apply_key(Key::Click(x + 1, y));
    let text = draw(&mut st, 100, 30);
    assert!(text.contains("先读文件"), "{text}");
    assert!(text.contains("再看测试"), "{text}");
}

/// `Ctrl+T` / `/think off` 后整屏不出现思考行（内容仍在，切回即显）
#[test]
fn think_off_hides_every_thinking_row() {
    let mut st = state_with_thinking();
    st.apply_key(Key::ToggleThinking);
    let text = draw(&mut st, 100, 30);
    assert!(!text.contains("▸ 思考"), "{text}");
    assert!(text.contains("改好了"), "正文不受影响: {text}");
    st.apply_key(Key::ToggleThinking);
    assert!(draw(&mut st, 100, 30).contains("▸ 思考"));
}

// ==================== W2-PF：会话内搜索 ====================

fn state_with_hits() -> UiState {
    let mut st = state_with_content();
    st.apply(UiEvent::SessionOpened {
        history: vec![
            OutLine::new(LineKind::User, "第一句 target"),
            OutLine::new(LineKind::Assistant, "第二句"),
            OutLine::new(LineKind::Notice, "第三句 target"),
        ],
        has_more: false,
    });
    st
}

/// 搜索行占消息区顶部一行：`⌕ 关键字 (1/2)`；Esc 退出后这一行消失
#[test]
fn find_row_sits_on_top_of_the_transcript() {
    let mut st = state_with_hits();
    st.find_open("target");
    let rows = testkit::frame_rows(&mut st, 100, 24);
    let find_row = rows
        .iter()
        .position(|r| r.contains("⌕ target"))
        .expect("应有搜索行");
    assert!(rows[find_row].contains("(1/2)"), "{rows:?}");
    // 搜索行在消息区顶部（header 两行 + 它）：正文第一行在它**下面**
    let first_content = rows
        .iter()
        .position(|r| r.contains("第一句 target"))
        .expect("正文应在");
    assert!(find_row < first_content, "{rows:?}");
    testkit::assert_fits("搜索行", &rows, 100);
    st.apply_key(Key::Esc);
    assert!(!draw(&mut st, 100, 24).contains("⌕"), "Esc 后搜索行消失");
}

/// 命中行只改底色：文字一个不动（复制走的仍是同一份屏幕文本）
#[test]
fn find_highlights_hits_without_changing_text() {
    let mut st = state_with_hits();
    st.find_open("target");
    let mut t = term(100, 24);
    t.draw(|f| render(f, &mut st)).unwrap();
    let buf = t.backend().buffer();
    let y = (0..buf.area.height)
        .find(|y| row_text(buf, *y).contains("第一句 target"))
        .expect("应有命中行");
    // 行首几列（没写过字的空白）不该有底色；命中行里「第一句」那一列要有
    // 命中行的**正文列**要有底色（列号用真实渲染坐标算：宽终端左侧还有侧边栏）
    let x = col_of(buf, y, "第一句").expect("应能定位到正文列");
    let blank = buf[(buf.area.width - 1, y)].bg;
    let hit_bg = buf[(x, y)].bg;
    assert_ne!(hit_bg, blank, "命中行要涂底色（第 {y} 行第 {x} 列）");
    assert!(row_text(buf, y).contains("第一句 target"), "文字不能变");
}

// ==================== W3-PG：排队项面板 ====================

/// footer 的「队列 N」是**可点**的：点它 = `/queue`（与键盘入口同一条链）
#[test]
fn queue_badge_in_the_footer_opens_the_queue_panel() {
    let mut st = state_with_content();
    // 跑起来并排两句
    submit(&mut st, "第一句");
    for m in ["第二句", "第三句"] {
        for c in m.chars() {
            st.apply_key(Key::Char(c));
        }
        st.apply_key(Key::Enter);
    }
    assert_eq!(st.queued_len(), 2);
    let text = draw(&mut st, 100, 24);
    assert!(text.contains("队列 2"), "footer 要显示队列条数: {text}");

    let (x, y) = find_text_last(&mut st, 100, 24, "队列 2").expect("footer 应有队列徽标");
    st.apply_key(Key::Click(x, y));
    let p = st.picker().expect("点徽标应打开排队面板");
    assert_eq!(p.purpose, PickerPurpose::Queued);
    assert_eq!(p.list.items().len(), 2);
    // 点开后的面板也画得下（不越界、不留半行）
    let rows = testkit::frame_rows(&mut st, 100, 24);
    testkit::assert_fits("排队面板", &rows, 100);
}

// ==================== W3-PH：消息级操作 ====================

/// 被 `/edit` 取回过的用户消息在块尾标「已编辑」（正文仍在，不回滚历史）
#[test]
fn edited_user_message_shows_a_marker() {
    let mut st = state();
    st.apply(UiEvent::SessionOpened {
        history: vec![
            OutLine::new(LineKind::UserEdited, "改过的那句"),
            OutLine::new(LineKind::Assistant, "回答"),
        ],
        has_more: false,
    });
    let rows = testkit::frame_rows(&mut st, 100, 24);
    let idx = rows
        .iter()
        .position(|r| r.contains("改过的那句"))
        .expect("旧消息必须还在");
    assert!(rows[idx].contains("（已编辑）"), "{rows:?}");
    testkit::assert_fits("已编辑消息块", &rows, 100);
}

// ==================== W4-PI：主题与帮助浮层 ====================

/// `F1` 浮层：分组头 + 键位都在屏幕里，且不越界
#[test]
fn help_overlay_lists_keybindings_and_fits() {
    let mut st = state_with_content();
    st.apply_key(Key::Help);
    assert!(st.help_open());
    let rows = testkit::frame_rows(&mut st, 100, 40);
    testkit::assert_fits("帮助浮层", &rows, 100);
    let text = rows.join("\n");
    for want in ["键位帮助", "对话", "输入", "面板", "鼠标", "Ctrl+O", "Ctrl+E", "F1"] {
        assert!(text.contains(want), "帮助浮层里缺少 {want}:\n{text}");
    }
    // 浮层开着时不显示输入框光标（不许暗示「能一边看帮助一边打字」）
    assert!(!text.is_empty());
}

/// 窗口太矮：浮层截断并说明，边框不被内容挤掉
#[test]
fn help_overlay_truncates_in_a_short_window() {
    let mut st = state_with_content();
    st.apply_key(Key::Help);
    let rows = testkit::frame_rows(&mut st, 80, 12);
    testkit::assert_fits("帮助浮层（小窗口）", &rows, 80);
    let text = rows.join("\n");
    assert!(text.contains("窗口太小"), "{text}");
    assert!(text.contains("键位帮助"), "标题必须还在: {text}");
}

// ==================== T0：perf 骨架（只抓「退化一个数量级」） ====================

/// 滚一个长 transcript 不许变成「每帧重排整段」（宽松上限：只在退化一个数量级时才红）
///
/// `#[ignore]`：CI 不跑（机器差异大），本地 / release 手跑：
/// `cargo test -p virlen-cli --lib -- --ignored`
#[test]
#[ignore = "性能骨架：本地 / release 手跑（cargo test -p virlen-cli --lib -- --ignored）"]
fn scrolling_a_long_transcript_is_cheap() {
    let mut st = state_with_content();
    for i in 0..3000 {
        st.apply(UiEvent::Notice(format!("第 {i} 行")));
    }
    // 先建一次缓存（之后再滚就不该重排了）
    let _ = st.transcript_rows(100);
    let built = st.rows_builds();
    let start = std::time::Instant::now();
    for _ in 0..1000 {
        st.apply_key(Key::WheelUp(50, 20));
        st.apply_key(Key::WheelDown(50, 20));
        let cache = st.transcript_rows(100);
        let _ = cache.total();
        let _ = cache.slice(0, 40);
    }
    let us = start.elapsed().as_micros();
    // 滚轮帧只换切片：重排次数必须一动不动（与 `scrolling_and_redrawing_never_rebuilds_the_transcript` 同一口径）
    assert_eq!(
        st.rows_builds(),
        built,
        "1000 次滚轮里发生了重排（{}ms）——缓存又被打穿了",
        us / 1000
    );
    eprintln!(
        "[perf] 3000 行 × 2000 次滚轮帧: {}ms（每帧 ≈ {:.1}µs），rows_builds 增量 0",
        us / 1000,
        us as f64 / 2000.0
    );
    assert!(us < 500_000, "1000 次滚动切片花了 {}ms（是不是又每帧重排整段了？）", us / 1000);
}

/// 一帧 3000 行 transcript 的构建 + 折行不许超过 300ms（debug；release 会快一个量级）
///
/// 这是 T7 的 perf gate：只抓「退化一个数量级」（比如把 `RowsCache` 拆了、或每帧重建整段）。
#[test]
#[ignore = "性能骨架：本地 / release 手跑（cargo test -p virlen-cli --lib -- --ignored）"]
fn one_frame_of_3000_lines_is_under_300ms() {
    let mut st = state_with_content();
    for i in 0..3000 {
        st.apply(UiEvent::Notice(format!("第 {i} 行")));
    }
    let start = std::time::Instant::now();
    let rows = st.transcript_rows(100);
    let n = rows.total();
    let _ = rows.slice(0, 24);
    let ms = start.elapsed().as_millis();
    assert!(n > 0, "3000 行应该真的进了 transcript");
    eprintln!("[perf] 3000 行首帧（构建 + 24 行切片）: {ms}ms，共 {n} 行");
    assert!(ms < 300, "一帧 3000 行花了 {ms}ms（上限 300ms）");
}

// ==================== golden 帧（T7 第 2 步） ====================
//
// 四个关键画面整帧逐行快照，防「改排版把别处画歪」。只锁**结构行**：样式（背景色 / 加粗）不进快照，
// 那部分交给 `testkit::assert_fits` 与 conhost 三条硬约定。
//
// 改排版后重写快照：`VIRLEN_CLI_TUI_GOLDEN=update cargo test -p virlen-cli --lib golden`。
// 帧稳的前提：① `st.frame` 固定 0（spinner 取第 0 帧）；② 用时 / 路径 / workspace 都用字面值；
// ③ 不锁「上滑回补」场景（`pinned` 的行数随会话历史变化，见 contract-v5）；
// ④ 版本号（首页右下角）不进快照口径，比对时换成 `VERSION_PLACEHOLDER`（见 `golden_frames_match_snapshots`）。

/// 快照里代表「当前 crate 版本」的占位符（发版改版本号不用重写快照）
const VERSION_PLACEHOLDER: &str = "<VERSION>";

/// 快照目录（与本文件同名的子目录，里面只有 `.txt`）
fn golden_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("tui")
        .join("view")
        .join("golden")
}

/// 一条带**固定**会话信息的初始状态（header / footer 靠它才有内容；workspace 不能取真 cwd）
fn golden_state() -> UiState {
    let mut st = UiState::new();
    st.apply(UiEvent::SessionChanged {
        session_id: "0123456789abcdef".into(),
        title: "重构 tui".into(),
        model: "deepseek-chat".into(),
        workspace: "src/virlen-cli".into(),
        messages: 4,
    });
    st
}

/// 一次已完成的回合：用户块 + 助手正文 + 一对工具行 + 完成提示
fn golden_chat() -> UiState {
    let mut st = golden_state();
    // 用户行没有对应的 `UiEvent`（进程内由 `start_turn` / `echo_command` 直接 push），
    // 这里用同一个构造，帧里就是用户真正看到的那个块
    st.push(OutLine::new(
        LineKind::User,
        "把 render 拆成几块，别让 rows.rs 继续长".to_string(),
    ));
    st.apply(UiEvent::TextDelta {
        message_id: "m1".into(),
        delta: "拆成 `tool_block` / `message_block` / `plain_block` 三块，编排层只分派。".into(),
    });
    st.apply(UiEvent::ToolStart {
        id: "t1".into(),
        name: "read_file".into(),
        detail: "src/tui/view/rows.rs".into(),
    });
    st.apply(UiEvent::ToolDone {
        ok: true,
        chars: 18,
        preview: "1..160".into(),
        body: "mod rows;\nmod tool_block;".into(),
        ui: None,
        // 固定耗时：结果行的 detail 因此带 `· 4.2s`（快照里可见）
        ms: Some(4200),
    });
    st.apply(UiEvent::RunFinished {
        ok: true,
        error: None,
        elapsed_ms: 4200,
    });
    st
}

/// 四个场景：`(文件名, 状态)` —— 尺寸统一 100×26，行数一变就会当场报
fn golden_scenes() -> Vec<(&'static str, UiState)> {
    // ① 无会话首页：字标 + 输入块 + 提示行 + 右下角版本号
    let home = golden_state();

    // ② 常规对话 + 工具行
    let chat = golden_chat();

    // ③ 授权浮层：fail-closed 的二选一面板（默认高亮「拒绝」）
    let permission = {
        let mut st = golden_chat();
        st.apply(UiEvent::Interaction {
            request_id: "r1".into(),
            kind: "confirm_command_native".into(),
            data: json!({ "title": "删除构建产物", "desc": "rm -rf target", "risk": "dangerous" }),
        });
        st
    };

    // ④ 模型面板：跨 Provider 分组，当前组展开、其余折叠
    let models = {
        let mut st = golden_chat();
        st.apply(UiEvent::ModelChoices {
            groups: vec![
                ModelGroup {
                    provider_id: "p1".into(),
                    label: "本地".into(),
                    models: vec!["deepseek-chat".into(), "deepseek-reasoner".into()],
                    current: true,
                },
                ModelGroup {
                    provider_id: "p2".into(),
                    label: "远端".into(),
                    models: vec!["gpt-4o".into()],
                    current: false,
                },
            ],
            current: "deepseek-chat".into(),
        });
        st
    };

    vec![
        ("home", home),
        ("chat", chat),
        ("permission", permission),
        ("models", models),
    ]
}

/// 四帧逐行相等；`VIRLEN_CLI_TUI_GOLDEN=update` 时改为重写快照（评审能看到文件 diff）
///
/// 版本号（首页右下角 `env!("CARGO_PKG_VERSION")`）**不进快照口径**：它不是布局，每次发版都要重写一遍
/// 是纯噪声（`1.1.69 → 1.1.72` 就红过一次 CI）。比对前把实际帧里的当前版本串换成 `VERSION_PLACEHOLDER`，
/// 快照里也写占位符。
#[test]
fn golden_frames_match_snapshots() {
    let update = std::env::var("VIRLEN_CLI_TUI_GOLDEN").is_ok_and(|v| v.trim() == "update");
    let dir = golden_dir();
    std::fs::create_dir_all(&dir).expect("建不了 golden 目录");
    let mut bad = Vec::new();
    for (name, mut st) in golden_scenes() {
        let mut got = draw::frame_text(&mut st, 100, 26).join("\n");
        got.push('\n');
        // 两侧都归一：快照里存的是占位符，实际帧里是当前 crate 版本
        let got = got.replace(env!("CARGO_PKG_VERSION"), VERSION_PLACEHOLDER);
        let path = dir.join(format!("{name}.txt"));
        if update {
            std::fs::write(&path, &got).expect("写不了 golden 快照");
            continue;
        }
        let want = std::fs::read_to_string(&path).unwrap_or_else(|e| {
            panic!("读不到快照 {}（{e}）；首次生成用 VIRLEN_CLI_TUI_GOLDEN=update", path.display())
        });
        // 快照是 LF 写的，但别的机器 `core.autocrlf=true` 会 checkout 成 CRLF —— 只在比对时归一
        let want = want.replace("\r\n", "\n");
        if got != want {
            bad.push(golden_diff(name, &want, &got));
        }
    }
    assert!(
        bad.is_empty(),
        "golden 帧不一致（确认是想要的变化后跑 VIRLEN_CLI_TUI_GOLDEN=update 重写）:\n{}",
        bad.join("\n")
    );
}

// ==================== 行缓存失效（内容写入点负责推进版本号） ====================

/// 提交后的**同一帧**就要看到自己那句：它由 `start_turn` → `push` 写进内容，
/// 没有对应的引擎事件。缓存只看 `rev`，写入点不推进就“发了消息屏幕上却没东西”（等下一个事件才出现）。
#[test]
fn the_submitted_prompt_is_visible_in_the_same_frame() {
    let mut st = state_with_content();
    let _ = draw(&mut st, 100, 20);
    submit(&mut st, "hello-probe");
    let text = draw(&mut st, 100, 20);
    assert!(text.contains("hello-probe"), "提交后本帧就应看到用户消息: {text}");
}

/// 同上：完全不经过引擎的提示（`/copy` / `Ctrl+C` 清空草稿 / 排队回显）也必须立刻上屏。
/// 旧实现里它们要等到下一个引擎事件（可能永远等不到）。
#[test]
fn a_key_driven_notice_is_visible_in_the_same_frame() {
    let mut st = state_with_content();
    let _ = draw(&mut st, 100, 20);
    st.apply_key(Key::Char('x'));
    st.apply_key(Key::CtrlC); // 清空草稿 → 推一条提示行
    let text = draw(&mut st, 100, 20);
    assert!(
        text.contains("输入已清空"),
        "按键产生的提示行必须本帧可见: {text}"
    );
}

/// 搜索命中高亮是**画进行里**的（`rows::paint_hits`）：开搜索 / 移命中 / 关搜索都得让缓存失效。
///
/// 断言看的是“有没有重排”（不是像素）：颜色在 `TestBackend` 里也能抽样，但这条回归的病是
/// “缓存没失效”（根本不重画），行数口径更直接。
#[test]
fn the_find_highlight_invalidates_the_row_cache() {
    use crate::tui::state::UiEvent;
    let mut st = state();
    st.apply(UiEvent::Notice("找到我".into()));
    let _ = draw(&mut st, 80, 20);
    let built = st.rows_builds();

    st.find_open("找到");
    let _ = draw(&mut st, 80, 20);
    assert_eq!(st.rows_builds(), built + 1, "开搜索（高亮）要重排");

    st.find_close();
    let _ = draw(&mut st, 80, 20);
    assert_eq!(st.rows_builds(), built + 2, "关搜索（去高亮）也要重排");
}

/// 纯计数事件（`Usage` / 上下文占用）**不能**清掉鼠标选区：
/// 它们每帧都来，一律清的话“回合进行中拖选一段复制”永远不可能成功。
#[test]
fn counter_only_events_keep_the_mouse_selection() {
    let mut st = state_with_content();
    let _ = draw(&mut st, 100, 20);
    st.apply_key(Key::Click(40, 2));
    st.apply_key(Key::Drag(50, 3));
    assert!(st.selection().is_some(), "拖选应已建立");

    st.apply(UiEvent::Usage { total: 42 });
    st.apply(UiEvent::ContextUsage { tokens: Some(1) });
    assert!(
        st.selection().is_some(),
        "纯计数事件不得作废选区"
    );

    // 但内容真的变了就必须作废（选区存的是屏幕坐标）
    st.apply(UiEvent::Notice("新的一行".into()));
    assert!(st.selection().is_none(), "内容变了选区必须失效");
}

/// 只报「第一处不同的行」：整帧倒出来反而看不见差在哪儿
fn golden_diff(name: &str, want: &str, got: &str) -> String {
    for (i, (a, b)) in want.lines().zip(got.lines()).enumerate() {
        if a != b {
            return format!("[{name}] 第 {} 行不同\n  快照: {a:?}\n  实际: {b:?}", i + 1);
        }
    }
    format!(
        "[{name}] 行数不同（快照 {} / 实际 {}）—— 尺寸变了？",
        want.lines().count(),
        got.lines().count()
    )
}

// ==================== 本轮（A / B / C / H）：过程态、耗时与上下文分级 ====================

/// footer 的最后一行（撑满宽度那一行）
fn footer_row(buf: &ratatui::buffer::Buffer) -> u16 {
    buf.area.height - 1
}

/// 重试横幅：`正在重试 2/5（3s 后）`，并且**替换**掉「思考中」（本回合用时此刻没人关心）
#[test]
fn retrying_shows_attempt_and_countdown_in_the_footer() {
    let mut st = state_with_content();
    submit(&mut st, "查一下");
    st.apply(UiEvent::Retrying {
        attempt: 2,
        max: 5,
        delay_ms: 3000,
        error: "连接被重置".into(),
    });
    let mut t = term(110, 20);
    t.draw(|f| render(f, &mut st)).unwrap();
    let buf = t.backend().buffer();
    let y = footer_row(buf);
    let row = row_text(buf, y);
    assert!(row.contains("正在重试 2/5（3s 后）"), "{row}");
    assert!(!row.contains("思考中"), "重试期间不该还显示用时: {row}");
    // warning 色：重试**不是**失败，不能用错误色
    let x = col_of(buf, y, "正在重试").expect("footer 里应有重试文案");
    assert_eq!(buf[(x, y)].fg, crate::tui::theme::theme().warning);
}

/// 参数累积追加在「思考中」之后（不是替换）：两件事可以同时成立
#[test]
fn tool_progress_is_appended_to_the_footer() {
    let mut st = state_with_content();
    submit(&mut st, "改一下");
    st.apply(UiEvent::ToolProgress {
        name: "edit_file".into(),
        chars: 1200,
    });
    let text = draw(&mut st, 110, 20);
    assert!(text.contains("思考中"), "{text}");
    assert!(text.contains("正在写入 edit_file（1.2k 字符）"), "{text}");
}

/// 工具结果行带耗时（`· 4.2s`）——引擎给的 `elapsedMs` 一路落到 detail
#[test]
fn tool_row_shows_the_elapsed() {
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
        body: String::new(),
        ui: None,
        ms: Some(4200),
    });
    let text = draw(&mut st, 100, 30);
    assert!(text.contains("ok · 88 字符 · 4.2s"), "{text}");
}

/// 撑满宽度的那几行不许出现第二个歧义宽度字符（footer 的 `⏸` 就是在本轮被清掉的）
#[test]
fn footer_line_has_no_ambiguous_width() {
    // 三种 footer 形态都过一遍：空闲 / 思考中 + 队列 / 重试
    let mut idle = state_with_content();
    let mut busy = state_with_content();
    submit(&mut busy, "hi");
    let mut retrying = state_with_content();
    submit(&mut retrying, "hi");
    retrying.apply(UiEvent::Retrying {
        attempt: 2,
        max: 5,
        delay_ms: 3000,
        error: "timeout".into(),
    });
    // Esc 待确认（以前这里有一个 `⏸`）
    let mut armed = state_with_content();
    submit(&mut armed, "hi");
    armed.apply_key(Key::Esc);
    assert!(armed.interrupt_armed());

    for (name, st) in [
        ("空闲", &mut idle),
        ("思考中", &mut busy),
        ("重试", &mut retrying),
        ("Esc 待确认", &mut armed),
    ] {
        let rows = draw::frame_text(st, 100, 20);
        let footer = rows.last().expect("有 footer");
        let amb = footer
            .chars()
            .filter(|c| UnicodeWidthChar::width_cjk(*c) != UnicodeWidthChar::width(*c))
            .count();
        assert_eq!(amb, 0, "{name} 的 footer 有 {amb} 个歧义宽度字符: {footer:?}");
    }
}

/// 上下文百分比按阈值分级上色（>=90 红+粗体 / >=70 黄 / 其余暗）；
/// 阈值**只影响颜色**：`/status` 与压缩闸门读的是同一份 `context_percent()`，一点没变
#[test]
fn context_percent_colour_depends_on_the_usage() {
    let cases = [(20_000u32, "faint"), (75_000, "warning"), (95_000, "error")];
    for (used, want) in cases {
        // 首页没有 header：要一条已有内容的状态（常规布局）
        let mut st = state_with_content();
        st.apply(UiEvent::ContextWindowTokens(100_000));
        st.apply(UiEvent::ContextUsage {
            tokens: Some(i64::from(used)),
        });
        let mut t = term(110, 20);
        t.draw(|f| render(f, &mut st)).unwrap();
        let buf = t.backend().buffer();
        let x = col_of(buf, 0, "ctx ").expect("header 里应有 ctx");
        let cell = &buf[(x, 0)];
        let theme = crate::tui::theme::theme();
        let want_color = match want {
            "error" => theme.error,
            "warning" => theme.warning,
            _ => theme.faint,
        };
        assert_eq!(cell.fg, want_color, "{used} → {want}");
        let bold = cell.modifier.contains(ratatui::style::Modifier::BOLD);
        assert_eq!(bold, want == "error", "{used} → 只有 >=90 才加粗");
    }
}
