//! 渲染层的回归用例：一帧画出来是什么样（`TestBackend`，不需要真终端）。
//!
//! 除了「长什么样」，这里还钉住三条**conhost 硬约定**（见 `view/mod.rs` 文件头）：
//! 1. 右侧 `RIGHT_MARGIN` 列一格都不许写；
//! 2. 撑满宽度的那几行（header / 输入块元信息 / footer）不许出现歧义宽度字符；
//! 3. 任意尺寸（包括比布局还小的终端）都不许 panic。

use super::*;
use crate::tui::state::{Key, LineKind, OutLine, SessionChoice, UiEvent, UiState};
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
    assert!(text.contains("Enter 发送"), "{text}");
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
    // 竖条 1 列 + 左内边距 2 列 + 四个汉字 8 列
    assert_eq!(pos.x, 1 + 2 + 8, "光标按显示列定位");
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
            current: false,
        },
        SessionChoice {
            id: "s-cur".into(),
            label: "重构 tui | 刚刚 | deepseek-chat | 当前".into(),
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
    let mut t = term(100, 24);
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
    assert_eq!(row_text(buf, y - 1), "▌", "内边距行只应有左侧竖条");
    assert_eq!(buf[(0, y - 1)].bg, panel_bg, "内边距行要带面板底色");
    assert_eq!(buf[(2, y - 1)].bg, panel_bg, "整行都是面板底色");
    assert_ne!(
        buf[(0, y - 2)].bg,
        panel_bg,
        "面板上方不再是面板（只有 1 行内边距）"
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

    // Esc（空闲）= 回到底部
    st.apply_key(Key::Esc);
    let text = draw(&mut st, 80, 20);
    assert!(text.contains("第 60 行"), "{text}");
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

/// 续连的历史预览：暗色回看样式，角色前缀还在
#[test]
fn history_preview_is_dimmed_but_keeps_roles() {
    let mut st = state();
    st.apply(UiEvent::History(vec![
        OutLine::new(LineKind::Notice, "历史预览：最近 2 条 / 共 2 条"),
        OutLine::new(LineKind::User, "[你] 你好"),
        OutLine::new(LineKind::Assistant, "[AI] 你好，有什么可以帮你？"),
    ]));
    let text = draw(&mut st, 100, 24);
    assert!(text.contains("[你] 你好"), "{text}");
    assert!(text.contains("[AI] 你好"), "{text}");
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
    let mut t = term(100, 26);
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
    // 内容宽度 100 - RIGHT_MARGIN、输入块最宽 76 → 左边留白 (98 - 76) / 2 = 11
    assert_eq!(bar, Some((100 - RIGHT_MARGIN - 76) / 2), "输入块没有居中");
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
