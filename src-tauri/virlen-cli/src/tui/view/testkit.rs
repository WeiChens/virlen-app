//! 帧断言工具（T0 护栏）—— 把「画歪了 / 越界了 / 撑满行塞了两个歧义宽度字符」从「靠人眼」变成
//! 「CI 报红」。
//!
//! 为什么单独一层：`view/tests.rs` 里每个用例都自己造终端、自己按行取文本、自己数宽度 —— 同一套
//! 断言抄了十几遍，于是**新增**一块渲染时几乎没人会把三份都补上。这里只留一份口径，
//! 新块只要走 [`assert_fits`] 就自动被覆盖。
//!
//! 三条约定的原文见 `view/mod.rs` 文件头（conhost 真机踩过）：
//! 1. 任何一行都不许碰屏幕最后 [`RIGHT_MARGIN`] 列；
//! 2. 整帧逐格重画（与断言无关，由 `mark_full_repaint` 保证）；
//! 3. 撑满宽度的行里歧义宽度字符最多 1 个（左侧品牌竖条 `▌`）。

#![cfg(test)]

use super::{render, RIGHT_MARGIN};
use crate::tui::state::UiState;
use crate::tui::view::draw::disp_width;
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// 渲染一整帧并按行取回文本（宽字符后面的填充格要跳过：逐格取 `symbol()` 会得到 `你 好`）
pub(crate) fn frame_rows(st: &mut UiState, w: u16, h: u16) -> Vec<String> {
    let mut t = Terminal::new(TestBackend::new(w, h)).expect("TestBackend 构造不会失败");
    t.draw(|f| render(f, st)).expect("TestBackend 绘制不会失败");
    let buf = t.backend().buffer();
    let mut rows = Vec::with_capacity(usize::from(buf.area.height));
    for y in 0..buf.area.height {
        let mut line = String::new();
        let mut x = 0u16;
        while x < buf.area.width {
            let sym = buf[(x, y)].symbol();
            line.push_str(sym);
            x += UnicodeWidthStr::width(sym).max(1) as u16;
        }
        rows.push(line);
    }
    rows
}

/// 约定 #1：每一行的**显示宽度**都不许超过内容宽度（= 终端宽度 - 右侧保留列）
///
/// 比较前先 `trim_end`：缓冲区里没被写过的格子是空格，把「没写」当成「写了」会让断言永远红；
/// 真越界会写出非空白字符，`trim_end` 之后再量依旧超限。
pub(crate) fn assert_fits(name: &str, rows: &[String], area_width: u16) {
    let limit = usize::from(area_width.saturating_sub(RIGHT_MARGIN));
    for (y, row) in rows.iter().enumerate() {
        let text = row.trim_end();
        let w = usize::from(disp_width(text));
        assert!(
            w <= limit,
            "{name} 第 {y} 行宽 {w} 列，超出内容宽度 {limit}（会写进右侧保留列）: {text:?}"
        );
    }
}

/// 约定 #3：一屏里每行的歧义宽度字符不超过 1 个
///
/// 比约定本身**更严**（约定只要求「撑满宽度的行」≤1）：先严一档，新块一加进来就会撞红，
/// 而不是等它涨到满宽才由用户的手感发现问题。
pub(crate) fn assert_no_double_ambiguous(name: &str, rows: &[String]) {
    for (y, row) in rows.iter().enumerate() {
        let ambiguous = row
            .chars()
            .filter(|ch| UnicodeWidthChar::width_cjk(*ch) != UnicodeWidthChar::width(*ch))
            .count();
        assert!(
            ambiguous <= 1,
            "{name} 第 {y} 行有 {ambiguous} 个歧义宽度字符（最多只能有左侧竖条那一个）: {row:?}"
        );
    }
}
