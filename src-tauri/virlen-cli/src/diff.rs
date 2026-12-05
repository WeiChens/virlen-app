//! 工具结果的差异解析与 unified 排版（产品 PD）—— **一份数据、两种渲染**。
//!
//! 为什么不在 `tui/state/` 里：解析出来的东西有**两个**消费者 —— TUI 的彩色展开块（`view/diff.rs`）
//! 与顺序输出模式的纯文本日志（`run/render.rs`）。放在 `tui/` 下面会让 `run` 反过来依赖界面层，
//! 而各写一份 parser 就一定会「TUI 显示 +18/-6、日志显示 +0/-0」这类分叉。所以：解析与排版在这里
//! 一次做完，两边只负责上色 / 加缩进。
//!
//! 输入是引擎落的 `uiData`（`edit_file` / `write_file` 的 `Presenter::ui_data`，见
//! `virlen-core/src/agent/native_tools/file/{edit_file,write_file}.rs`）：
//! * `edit_file`：`{ fullPath, hash10, lineCount, blockCount, replacedCount, edits: [{ oldStartLine,
//!   oldEndLine, newEndLine, oldString, newString, replacedCount }] }`
//! * `write_file`：`{ fullPath, hash10, lineCount, byteSize, existed }`（没有 `edits`）
//!
//! ⚠️ 字段名与 `uiData` **逐字对齐**（`oldStartLine` → [`DiffBlock::old_start`]）：引擎改了字段名
//! 而这里没跟上的后果是「展开后空白一片」，界面上看不出是解析失败。守卫在 `diff::tests`。

use serde_json::Value;

/// 一次展开最多画几行 diff（超出的部分只报剩余行数）
///
/// 与 `BODY_ROWS` 同一条理由：一次大改可以几千行，全画出来会把消息区顶到无法翻阅。
pub(crate) const DIFF_MAX_LINES: usize = 200;

/// 一处改动（`uiData.edits[]` 的一项）
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiffBlock {
    /// 文件全路径（`uiData.fullPath`；同一份 `edits` 共用一个）
    pub path: String,
    /// 旧内容起始行号（1-based；`0` = 引擎没给）
    pub old_start: usize,
    pub old_string: String,
    pub new_string: String,
    /// 这一处替换命中的次数（`replacedCount`）
    pub replaced: usize,
}

/// unified 的一行（已经排好版，渲染层只上色 + 加缩进）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiffLineKind {
    /// 块头（`-- src/foo.rs:12 --`）
    Header,
    /// 旧内容（`-` 开头，红色）
    Removed,
    /// 新内容（`+` 开头，绿色）
    Added,
    /// 说明（截断提示）
    Note,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiffLine {
    pub kind: DiffLineKind,
    pub text: String,
}

/// `uiData` → 改动列表（没有 `edits` / 结构不对 → 空表，调用方退回「画结果正文」）
pub(crate) fn parse_edit_ui_data(ui: Option<&Value>) -> Vec<DiffBlock> {
    let Some(ui) = ui else {
        return Vec::new();
    };
    let path = ui
        .get("fullPath")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let Some(edits) = ui.get("edits").and_then(Value::as_array) else {
        return Vec::new();
    };
    edits
        .iter()
        .map(|e| DiffBlock {
            path: path.clone(),
            old_start: e
                .get("oldStartLine")
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize,
            old_string: e
                .get("oldString")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            new_string: e
                .get("newString")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            replaced: e
                .get("replacedCount")
                .and_then(Value::as_u64)
                .unwrap_or(1) as usize,
        })
        .collect()
}

/// 工具行 `detail` 末尾的那一小段统计：`3 处 · +18/-6` / `新增 42 行` / `覆盖 42 行`
///
/// `edit_file` 与 `write_file` 共用：前者有 `edits`，后者只有「写了多少行、是不是新建」。
/// 空串 = 这个工具没有可展示的差异（普通工具：调用它）。
pub(crate) fn summary_suffix(ui: Option<&Value>, blocks: &[DiffBlock]) -> String {
    if !blocks.is_empty() {
        let (added, removed) = count_lines(blocks);
        return format!("{} 处 · +{}/-{}", blocks.len(), added, removed);
    }
    let Some(ui) = ui else {
        return String::new();
    };
    // `write_file`：没有 edits，但有 lineCount + existed
    let Some(lines) = ui.get("lineCount").and_then(Value::as_u64) else {
        return String::new();
    };
    let created = !ui.get("existed").and_then(Value::as_bool).unwrap_or(true);
    if created {
        format!("新增 {lines} 行")
    } else {
        format!("覆盖 {lines} 行")
    }
}

/// 改动总量：`(新增行数, 删除行数)`
pub(crate) fn count_lines(blocks: &[DiffBlock]) -> (usize, usize) {
    let added = blocks
        .iter()
        .map(|b| split_lines(&b.new_string).len())
        .sum::<usize>();
    let removed = blocks
        .iter()
        .map(|b| split_lines(&b.old_string).len())
        .sum::<usize>();
    (added, removed)
}

/// 按 `\n` 切行（末尾的那个空行不算一行：`"a\nb\n"` 是两行，不是三行）
fn split_lines(s: &str) -> Vec<&str> {
    let s = s.trim_end_matches('\n');
    if s.is_empty() {
        return Vec::new();
    }
    s.split('\n').collect()
}

/// 改动列表 → unified 行（**唯一**的排版实现，TUI 与纯文本共用）
///
/// 行号列宽 4 右对齐（`-   12  let a = 1;`）：两列（`- `/`+ `）+ 4 列行号 + 2 空格，
/// 内容从第 9 列起 —— 折行由调用方的 `Paragraph` 决定，这里不手算宽度。
pub(crate) fn unified_lines(blocks: &[DiffBlock], max_lines: usize) -> Vec<DiffLine> {
    let mut out: Vec<DiffLine> = Vec::new();
    let mut omitted = 0usize;
    for b in blocks {
        let header = if b.old_start > 0 {
            format!("-- {}:{} --", b.path, b.old_start)
        } else {
            format!("-- {} --", b.path)
        };
        push_limited(&mut out, &mut omitted, max_lines, DiffLineKind::Header, header);
        for (i, text) in split_lines(&b.old_string).iter().enumerate() {
            push_limited(
                &mut out,
                &mut omitted,
                max_lines,
                DiffLineKind::Removed,
                format!("- {:>4}  {}", b.old_start + i, text),
            );
        }
        for (i, text) in split_lines(&b.new_string).iter().enumerate() {
            push_limited(
                &mut out,
                &mut omitted,
                max_lines,
                DiffLineKind::Added,
                format!("+ {:>4}  {}", b.old_start + i, text),
            );
        }
        if b.replaced > 1 {
            push_limited(
                &mut out,
                &mut omitted,
                max_lines,
                DiffLineKind::Note,
                format!("（这一处替换命中 {} 次）", b.replaced),
            );
        }
    }
    if omitted > 0 {
        out.push(DiffLine {
            kind: DiffLineKind::Note,
            text: format!("… 还有 {omitted} 行未显示"),
        });
    }
    out
}

/// 超上限就不再加行（只累加「省略了几行」）
fn push_limited(
    out: &mut Vec<DiffLine>,
    omitted: &mut usize,
    max_lines: usize,
    kind: DiffLineKind,
    text: String,
) {
    if out.len() >= max_lines {
        *omitted += 1;
        return;
    }
    out.push(DiffLine { kind, text });
}

/// 纯文本形态（`--no-tui` / `run` 的日志）：同一份 `unified_lines`，只加一层缩进
pub(crate) fn unified_text(blocks: &[DiffBlock], indent: &str) -> String {
    if blocks.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for l in unified_lines(blocks, DIFF_MAX_LINES) {
        out.push_str(indent);
        out.push_str(&l.text);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn edit_ui() -> Value {
        json!({
            "fullPath": "src/foo.rs",
            "hash10": "abc",
            "lineCount": 40,
            "blockCount": 1,
            "replacedCount": 1,
            "edits": [{
                "oldStartLine": 12,
                "oldEndLine": 13,
                "newEndLine": 14,
                "oldString": "let a = 1;\nlet b = 2;",
                "newString": "let a = 1;\nlet b = 3;\nlet c = 4;",
                "replacedCount": 1,
            }],
        })
    }

    /// 字段名必须与引擎下发的 `uiData` 逐字对齐（改了名字这一条就会红）
    #[test]
    fn parses_the_engine_edit_ui_data() {
        let ui = edit_ui();
        let blocks = parse_edit_ui_data(Some(&ui));
        assert_eq!(blocks.len(), 1);
        let b = &blocks[0];
        assert_eq!(b.path, "src/foo.rs");
        assert_eq!(b.old_start, 12);
        assert_eq!(b.old_string, "let a = 1;\nlet b = 2;");
        assert_eq!(b.new_string, "let a = 1;\nlet b = 3;\nlet c = 4;");
        assert_eq!(b.replaced, 1);
        assert_eq!(summary_suffix(Some(&ui), &blocks), "1 处 · +3/-2");
    }

    /// 缺字段 / `null` / 不是 edit 结果 —— 一律给空表（调用方退回画结果正文，不显示半个 diff）
    #[test]
    fn missing_or_broken_ui_data_is_empty() {
        assert!(parse_edit_ui_data(None).is_empty());
        assert!(parse_edit_ui_data(Some(&Value::Null)).is_empty());
        assert!(parse_edit_ui_data(Some(&json!({ "fullPath": "a.rs" }))).is_empty());
        assert!(parse_edit_ui_data(Some(&json!({ "edits": "nope" }))).is_empty());
        // 缺 oldString：仍然给一块（只是没有旧行），不能整份丢掉
        let blocks = parse_edit_ui_data(Some(&json!({
            "fullPath": "a.rs",
            "edits": [{ "oldStartLine": 3, "newString": "x" }]
        })));
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].old_string, "");
        assert_eq!(blocks[0].replaced, 1, "缺 replacedCount 时按 1 次算");
    }

    /// 同一份改动：TUI 拿行（上色），日志拿文本 —— 两边不会各排一次
    #[test]
    fn unified_layout_has_headers_and_signed_lines() {
        let blocks = parse_edit_ui_data(Some(&edit_ui()));
        let lines = unified_lines(&blocks, DIFF_MAX_LINES);
        assert_eq!(lines[0].kind, DiffLineKind::Header);
        assert_eq!(lines[0].text, "-- src/foo.rs:12 --");
        assert_eq!(lines[1].kind, DiffLineKind::Removed);
        assert_eq!(lines[1].text, "-   12  let a = 1;");
        assert_eq!(lines[3].kind, DiffLineKind::Added);
        assert_eq!(lines[3].text, "+   12  let a = 1;");
        // 新增比删多一行：第三行新内容带行号 14
        assert_eq!(lines[5].text, "+   14  let c = 4;");

        let text = unified_text(&blocks, "  ");
        assert!(text.starts_with("  -- src/foo.rs:12 --\n"), "{text}");
        assert!(text.contains("  -   13  let b = 2;\n"), "{text}");
        assert!(text.contains("  +   13  let b = 3;\n"), "{text}");
    }

    /// 超上限：只画前 N 行并说明还剩多少（大改动不能把消息区顶爆）
    #[test]
    fn long_diffs_are_truncated_with_a_note() {
        let big = (1..=300)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let blocks = parse_edit_ui_data(Some(&json!({
            "fullPath": "big.rs",
            "edits": [{ "oldStartLine": 1, "oldString": "", "newString": big }]
        })));
        let lines = unified_lines(&blocks, 20);
        assert_eq!(lines.len(), 21, "20 行 + 一行说明");
        assert_eq!(lines.last().unwrap().kind, DiffLineKind::Note);
        assert!(lines.last().unwrap().text.contains("还有 281 行未显示"), "{:?}", lines.last());
    }

    /// `write_file`（没有 edits）给的是「新增 / 覆盖 + 行数」
    #[test]
    fn write_file_summary_uses_existed_flag() {
        let created = json!({ "fullPath": "a.rs", "lineCount": 42, "existed": false });
        assert_eq!(summary_suffix(Some(&created), &[]), "新增 42 行");
        let overwritten = json!({ "fullPath": "a.rs", "lineCount": 42, "existed": true });
        assert_eq!(summary_suffix(Some(&overwritten), &[]), "覆盖 42 行");
        // 普通工具（read_file 之类）：不显示任何统计
        assert_eq!(summary_suffix(Some(&json!({ "name": "x" })), &[]), "");
        assert_eq!(summary_suffix(None, &[]), "");
    }

    /// 末尾换行不该多算一行（否则 `+N` 永远比真实新增多 1）
    #[test]
    fn trailing_newline_is_not_a_line() {
        let blocks = parse_edit_ui_data(Some(&json!({
            "fullPath": "a.rs",
            "edits": [{ "oldStartLine": 1, "oldString": "", "newString": "a\nb\n" }]
        })));
        assert_eq!(count_lines(&blocks), (2, 0));
    }
}
