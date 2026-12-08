//! 键位覆盖表（`<数据根>/cli-keybinds.json`，技术方案 contract-v4 第 5 步）。
//!
//! 只做**一层替换**：`input.rs` 先把 crossterm 事件归一化成 `Key`，再查这张表把 `Key` 换成另一个
//! `Key`（或丢掉 = 禁用）。`state/key.rs` 的语义 match 一行不动 —— 它是唯一实现。
//!
//! 文件格式（键名与 `--tui-selftest` 脚本、`F1` 浮层同一套）：
//! ```jsonc
//! { "scrollUp": "ctrl+u", "toggleTool:disabled": true }
//! ```
//! ⚠️ 认不出的动作名 / 键名 / 值类型 → **整份不生效**并报错：静默退回默认会让用户以为「设了没效果」
//! （与 `theme::parse_palette` 同口径）。唯一不报错的是「指回默认键」—— 那是没改，按没改处理。

use crate::tui::state::Key;
use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

/// 可覆盖的动作：名字 → 默认键 → 人话（名字表是唯一源；语义在 `state/key.rs` 的 match 里）
///
/// 只收「非文本输入」的键：`Enter` / 方向键 / `Backspace` 这类是输入框的命脉，改了也只会把自己坑住
/// （真要换，用户还能改源码）。
pub(crate) const ACTIONS: &[(&str, Key, &str)] = &[
    ("scrollUp", Key::PageUp, "上翻一页"),
    ("scrollDown", Key::PageDown, "下翻一页"),
    ("cancelTurn", Key::Esc, "取消回合 / 关闭浮层"),
    ("toggleTool", Key::ToggleToolBlock, "展开 / 折叠工具块"),
    ("toggleThinking", Key::ToggleThinking, "显示 / 隐藏思考区"),
    ("find", Key::Find, "会话内搜索"),
    ("editLast", Key::EditLast, "取回上一条消息"),
    ("help", Key::Help, "键位帮助"),
    ("interrupt", Key::CtrlC, "中断 / 清空草稿 / 退出"),
    ("quit", Key::CtrlD, "退出"),
    ("undo", Key::Undo, "撤销"),
    ("redo", Key::Redo, "重做"),
    ("wordLeft", Key::WordLeft, "按词左移"),
    ("wordRight", Key::WordRight, "按词右移"),
    ("deleteWordBack", Key::WordDeleteBackward, "往前删一个词"),
    ("deleteWordForward", Key::WordDeleteForward, "往后删一个词"),
    ("killToStart", Key::KillToStart, "删到行首"),
    ("killToEnd", Key::KillToEnd, "删到行尾"),
    ("yank", Key::Yank, "粘回刚删掉的内容"),
    ("docStart", Key::DocStart, "跳到开头"),
    ("docEnd", Key::DocEnd, "跳到末尾"),
];

/// 装好的表（进程内一份；`load` 在 TUI 线程启动、第一帧之前灌入）
#[derive(Debug, Default)]
pub(crate) struct Table {
    /// 归一化键 → 替换结果（`None` = 这个键被禁用了）
    swaps: HashMap<Key, Option<Key>>,
    /// 动作名 → 当前键（只有被覆盖过的动作在这张表里；`None` = 禁用）
    current: HashMap<&'static str, Option<Key>>,
    /// 动作名 → 新键的显示写法（`Ctrl+U`）
    labels: HashMap<&'static str, String>,
}

static TABLE: OnceLock<Table> = OnceLock::new();

/// 配置文本 → 覆盖项（动作名 → 新键名；`None` = 禁用）
pub(crate) fn parse(text: &str) -> Result<Vec<(&'static str, Option<String>)>, String> {
    let value: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("不是合法 JSON: {e}"))?;
    let obj = value
        .as_object()
        .ok_or_else(|| "键位表必须是一个 JSON 对象".to_string())?;
    let mut out = Vec::new();
    for (raw, val) in obj {
        let (name, disabled) = match raw.strip_suffix(":disabled") {
            Some(n) => (n, true),
            None => (raw.as_str(), false),
        };
        let action = ACTIONS
            .iter()
            .find(|(n, _, _)| *n == name)
            .map(|(n, _, _)| *n)
            .ok_or_else(|| format!("未知动作名: {name}（可用: {}）", action_names()))?;
        if disabled {
            if val.as_bool() != Some(true) {
                return Err(format!("{name}:disabled 的值必须是 true"));
            }
            out.push((action, None));
        } else {
            let key = val
                .as_str()
                .ok_or_else(|| format!("{name} 的值必须是键名字符串"))?;
            out.push((action, Some(key.to_string())));
        }
    }
    Ok(out)
}

/// 覆盖项 → 表 + 启动警告。键名认不出 / 绑到普通字符 → `Err`（整份不生效）
pub(crate) fn build(
    overrides: &[(&'static str, Option<String>)],
) -> Result<(Table, Vec<String>), String> {
    let mut table = Table::default();
    // (动作, 新键, 用户写的键名) —— 键名留着给警告文案用
    let mut moved: Vec<(&'static str, Key, &str)> = Vec::new();
    for (action, spec) in overrides {
        let default = default_key(action).ok_or_else(|| format!("未知动作名: {action}"))?;
        match spec {
            None => {
                table.current.insert(action, None);
                table.swaps.insert(default, None);
            }
            Some(name) => {
                let key = parse_key_name(name)?;
                if is_input_key(key) {
                    return Err(format!(
                        "不能把 {action} 绑到 {name:?}：它是输入框的命脉（提交 / 换行 / 制表 / 删字），抢走它等于把输入改坏"
                    ));
                }
                if key == default {
                    // 指回默认键 = 没改；不记进 `current`，浮层才不会显示「已覆盖」
                    continue;
                }
                table.current.insert(action, Some(key));
                table.labels.insert(action, pretty(name));
                moved.push((action, key, name.as_str()));
            }
        }
    }
    // ⚠️ 两个动作绑到**同一个新键** = 后写覆盖先写：其中一个会静默失效（而且 `conflicts` 会
    // 跳过双方都在 `moved` 里的情况，一句警告都不会有）—— 与「认不出的一律整份报错」同口径：拒绝。
    for (i, (action, key, name)) in moved.iter().enumerate() {
        if let Some((other, _, _)) = moved.iter().skip(i + 1).find(|(_, k, _)| k == key) {
            return Err(format!(
                "键位覆盖：键位 {name:?} 被 {action} 与 {other} 同时占用（一个键只能对应一个动作）"
            ));
        }
    }
    // 顺序有意义：旧键先失效、新键后生效 —— 当 A 的新键正好是 B 的默认键时，后者覆盖前者
    for (action, _, _) in &moved {
        if let Some(d) = default_key(action) {
            table.swaps.insert(d, None);
        }
    }
    for (action, key, _) in &moved {
        if let Some(d) = default_key(action) {
            table.swaps.insert(*key, Some(d));
        }
    }
    let warnings = conflicts(&moved);
    Ok((table, warnings))
}

/// 抢占别人默认键的警告（双方互换不算冲突 —— 那正是用户想要的）
fn conflicts(moved: &[(&'static str, Key, &str)]) -> Vec<String> {
    let mut out = Vec::new();
    for (action, key, name) in moved {
        for (other, other_key, desc) in ACTIONS {
            if other == action || other_key != key {
                continue;
            }
            if moved.iter().any(|(a, _, _)| a == other) {
                continue;
            }
            out.push(format!(
                "键位覆盖：{} 原本是「{}」（{}），已被「{}」（{}）占用；还需要它的话，请把它也映射到别的键",
                pretty(name),
                desc,
                other,
                action_desc(action),
                action
            ));
        }
    }
    out
}

/// 归一化按键 → 覆盖后的按键（表为空时原样返回）
pub(crate) fn apply(key: Option<Key>) -> Option<Key> {
    let raw = key?;
    match TABLE.get().and_then(|t| t.swaps.get(&raw)) {
        Some(v) => *v,
        None => Some(raw),
    }
}

/// `F1` 浮层里的默认键名 → 实际生效的键名（没有覆盖时原样返回）
pub(crate) fn rewrite_keys(text: &str) -> String {
    match TABLE.get() {
        Some(table) => rewrite_keys_with(table, text),
        None => text.to_string(),
    }
}

/// 实际的替换（纯函数：全局表只能装一次，用例要自己造表，不能碰全局）
fn rewrite_keys_with(table: &Table, text: &str) -> String {
    if table.current.is_empty() {
        return text.to_string();
    }
    let mut pairs: Vec<(String, String)> = Vec::new();
    for (action, default, _) in ACTIONS {
        let Some(cur) = table.current.get(action) else {
            continue;
        };
        let Some(label) = key_label(*default) else {
            continue;
        };
        let to = match cur {
            Some(_) => table.labels.get(action).cloned().unwrap_or_default(),
            None => "(禁用)".to_string(),
        };
        if !to.is_empty() {
            pairs.push((label.to_string(), to));
        }
    }
    // 长的先换：`Ctrl+Backspace` 不能被更短的名字切碎
    pairs.sort_by_key(|p| std::cmp::Reverse(p.0.len()));
    let mut out = text.to_string();
    for (from, to) in pairs {
        out = out.replace(&from, &to);
    }
    out
}

/// 读一份配置并建表（不装全局表：用例可以拿临时文件跑它，不会污染进程状态）
pub(crate) fn load_file(path: &Path) -> Result<(Table, Vec<String>), String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    parse(&text).and_then(|ov| build(&ov))
}

/// 读 `<数据根>/cli-keybinds.json` 并装表。
///
/// 返回要告诉用户的话（冲突警告 / 配置错误）；`None` = 没有配置文件或一切正常（正常只写日志，
/// 不往消息区塞一条「已生效」—— 每次启动都提示等于噪音）。
pub(crate) fn load(dir: &Path) -> Option<Vec<String>> {
    let path = dir.join("cli-keybinds.json");
    if !path.is_file() {
        return None;
    }
    match load_file(&path) {
        Ok((table, warnings)) => {
            let applied = table.current.len();
            crate::tui::term::log(&format!(
                "键位覆盖：{} 项生效（{}）",
                applied,
                path.display()
            ));
            let _ = TABLE.set(table);
            if warnings.is_empty() {
                None
            } else {
                Some(warnings)
            }
        }
        Err(e) => Some(vec![format!("键位覆盖未生效（{}）: {e}", path.display())]),
    }
}

/// 动作名 → 默认键
pub(crate) fn default_key(action: &str) -> Option<Key> {
    ACTIONS
        .iter()
        .find(|(n, _, _)| *n == action)
        .map(|(_, k, _)| *k)
}

/// 动作名 → 人话（警告文案用）
fn action_desc(action: &'static str) -> &'static str {
    ACTIONS
        .iter()
        .find(|(n, _, _)| *n == action)
        .map(|(_, _, d)| *d)
        .unwrap_or(action)
}

fn action_names() -> String {
    ACTIONS
        .iter()
        .map(|(n, _, _)| *n)
        .collect::<Vec<_>>()
        .join(" / ")
}

/// 输入框的命脉键：绑上去等于把输入改坏（普通字符同理 —— 那个字就打不出来了）
fn is_input_key(key: Key) -> bool {
    matches!(
        key,
        Key::Char(_) | Key::Enter | Key::Newline | Key::Tab | Key::Backspace | Key::Delete
    )
}

/// 键的显示写法（`F1` 浮层的键名列口径：ASCII、与 `KEY_HINTS` 一致）；文本输入键没有标签
fn key_label(key: Key) -> Option<&'static str> {
    Some(match key {
        Key::Enter => "Enter",
        Key::Newline => "Shift+Enter",
        Key::Tab => "Tab",
        Key::Esc => "Esc",
        Key::PageUp => "PgUp",
        Key::PageDown => "PgDn",
        Key::CtrlC => "Ctrl+C",
        Key::CtrlD => "Ctrl+D",
        Key::ToggleToolBlock => "Ctrl+O",
        Key::ToggleThinking => "Ctrl+T",
        Key::Find => "Ctrl+F",
        Key::EditLast => "Ctrl+E",
        Key::Help => "F1",
        Key::Undo => "Ctrl+Z",
        // 重做在 `Ctrl+Shift+Z`（`Ctrl+Y` 改给 yank，见 `state/key.rs`）
        Key::Redo => "Ctrl+Shift+Z",
        Key::Yank => "Ctrl+Y",
        Key::WordLeft => "Ctrl+Left",
        Key::WordRight => "Ctrl+Right",
        Key::WordDeleteBackward => "Ctrl+Backspace",
        Key::WordDeleteForward => "Ctrl+Delete",
        Key::KillToStart => "Ctrl+U",
        Key::KillToEnd => "Ctrl+K",
        Key::DocStart => "Ctrl+Home",
        Key::DocEnd => "Ctrl+End",
        _ => return None,
    })
}

/// 用户写的键名 → 显示写法（`ctrl+u` → `Ctrl+U`）
fn pretty(name: &str) -> String {
    name.split('+')
        .map(pretty_part)
        .collect::<Vec<_>>()
        .join("+")
}

fn pretty_part(part: &str) -> String {
    match part.to_ascii_lowercase().as_str() {
        "ctrl" => "Ctrl".to_string(),
        "shift" => "Shift".to_string(),
        "alt" => "Alt".to_string(),
        "esc" | "escape" => "Esc".to_string(),
        "enter" => "Enter".to_string(),
        "newline" => "Shift+Enter".to_string(),
        "tab" => "Tab".to_string(),
        "space" => "Space".to_string(),
        "pgup" | "pageup" => "PgUp".to_string(),
        "pgdn" | "pagedown" => "PgDn".to_string(),
        "backspace" => "Backspace".to_string(),
        "delete" | "del" => "Delete".to_string(),
        "home" => "Home".to_string(),
        "end" => "End".to_string(),
        "left" => "Left".to_string(),
        "right" => "Right".to_string(),
        "up" => "Up".to_string(),
        "down" => "Down".to_string(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
                None => String::new(),
            }
        }
    }
}

/// 键名 → `Key`（与 `input.rs::normalize` 的可达集**逐一对应**：这里认得出的名字，
/// 一定是真的能按出来的键；认不出的一律报错，不做「配了也用不上」的宽容）
pub(crate) fn parse_key_name(name: &str) -> Result<Key, String> {
    let n = name.trim().to_ascii_lowercase();
    if let Some(rest) = n.strip_prefix("char:") {
        return rest
            .chars()
            .next()
            .map(Key::Char)
            .ok_or_else(|| format!("char: 后面要跟一个字符（读到 {name:?}）"));
    }
    let key = match n.as_str() {
        "enter" => Key::Enter,
        "newline" | "shift+enter" | "alt+enter" => Key::Newline,
        "esc" | "escape" => Key::Esc,
        "tab" | "shift+tab" => Key::Tab,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" | "pgup" => Key::PageUp,
        "pagedown" | "pgdn" => Key::PageDown,
        "backspace" => Key::Backspace,
        "delete" | "del" => Key::Delete,
        "space" => Key::Char(' '),
        "ctrl+c" => Key::CtrlC,
        "ctrl+d" => Key::CtrlD,
        "ctrl+o" => Key::ToggleToolBlock,
        "ctrl+t" => Key::ToggleThinking,
        "ctrl+f" => Key::Find,
        "ctrl+e" => Key::EditLast,
        "ctrl+z" => Key::Undo,
        "ctrl+shift+z" => Key::Redo,
        "ctrl+y" => Key::Yank,
        "ctrl+k" => Key::KillToEnd,
        "ctrl+u" => Key::KillToStart,
        "ctrl+left" => Key::WordLeft,
        "ctrl+right" => Key::WordRight,
        "ctrl+backspace" => Key::WordDeleteBackward,
        "ctrl+delete" => Key::WordDeleteForward,
        "ctrl+home" => Key::DocStart,
        "ctrl+end" => Key::DocEnd,
        "f1" => Key::Help,
        _ => {
            return Err(format!(
                "未知键位 {name:?}（可用: Enter / Esc / Tab / PgUp / PgDn / Ctrl+O / F1 / char:x …）"
            ))
        }
    };
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(name: &'static str, key: &str) -> Vec<(&'static str, Option<String>)> {
        vec![(name, Some(key.to_string()))]
    }

    /// 名字表本身的一致性：名字不重、默认键不重、人话不空（浮层的键位替换靠「默认键唯一」成立）
    #[test]
    fn the_action_table_is_unambiguous() {
        let mut names: Vec<&str> = ACTIONS.iter().map(|(n, _, _)| *n).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), ACTIONS.len(), "动作名重复");

        let mut keys: Vec<Key> = ACTIONS.iter().map(|(_, k, _)| *k).collect();
        keys.sort_unstable_by_key(|k| format!("{k:?}"));
        keys.dedup();
        assert_eq!(keys.len(), ACTIONS.len(), "两个动作指向同一个默认键");

        for (name, key, desc) in ACTIONS {
            assert!(!desc.is_empty(), "{name} 没有说明");
            assert!(key_label(*key).is_some(), "{name} 的默认键没有显示名");
        }
    }

    /// 覆盖把动作搬到新键，旧键随即失效（否则一个动作两个键）
    #[test]
    fn overriding_moves_the_action_and_frees_the_old_key() {
        let (table, warnings) = build(&one("scrollUp", "ctrl+u")).expect("build");
        assert_eq!(table.swaps.get(&Key::KillToStart), Some(&Some(Key::PageUp)));
        assert_eq!(table.swaps.get(&Key::PageUp), Some(&None));
        assert_eq!(table.current.get("scrollUp"), Some(&Some(Key::KillToStart)));
        assert_eq!(table.labels.get("scrollUp").map(String::as_str), Some("Ctrl+U"));
        // `Ctrl+U` 原本是「删到行首」→ 必须警告，且两个名字都要出现
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("Ctrl+U"), "{}", warnings[0]);
        assert!(warnings[0].contains("killToStart"), "{}", warnings[0]);
        assert!(warnings[0].contains("scrollUp"), "{}", warnings[0]);
    }

    /// 两个动作绑到**同一个新键**：后写会覆盖先写（其中一个静默失效）→ 整份拒绝，
    /// 而不是“配了但没生效”（与“认不出的一律报错”同口径）。
    #[test]
    fn two_actions_on_the_same_new_key_are_rejected() {
        let ov = vec![
            ("scrollUp", Some("home".to_string())),
            ("toggleThinking", Some("home".to_string())),
        ];
        let err = build(&ov).expect_err("重复新键要报错");
        assert!(err.contains("scrollUp"), "{err}");
        assert!(err.contains("toggleThinking"), "{err}");

        // 写成不同大小写也算同一个键（先归一化再比）
        let ov = vec![
            ("scrollUp", Some("end".to_string())),
            ("killToStart", Some("End".to_string())),
        ];
        assert!(build(&ov).is_err(), "同一键的不同写法也是冲突");
    }

    /// 互换两个键：两边都生效，且**不算冲突**（这正是用户想干的事）
    #[test]
    fn swapping_two_keys_is_not_a_conflict() {
        let ov = vec![
            ("scrollUp", Some("ctrl+u".to_string())),
            ("killToStart", Some("pgup".to_string())),
        ];
        let (table, warnings) = build(&ov).expect("build");
        assert_eq!(table.swaps.get(&Key::KillToStart), Some(&Some(Key::PageUp)));
        assert_eq!(table.swaps.get(&Key::PageUp), Some(&Some(Key::KillToStart)));
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    /// 禁用：该键不再产生任何动作
    #[test]
    fn disabled_action_has_no_key() {
        let ov = vec![("toggleTool", None)];
        let (table, warnings) = build(&ov).expect("build");
        assert_eq!(table.swaps.get(&Key::ToggleToolBlock), Some(&None));
        assert_eq!(table.current.get("toggleTool"), Some(&None));
        assert!(warnings.is_empty());
        assert_eq!(apply_key_with(&table, Key::ToggleToolBlock), None);
        // 别的键不受影响
        assert_eq!(apply_key_with(&table, Key::PageUp), Some(Key::PageUp));
    }

    /// 指回默认键 = 没改（不报错、不记成覆盖）
    #[test]
    fn pointing_at_the_default_is_a_no_op() {
        let (table, warnings) = build(&one("scrollUp", "pageup")).expect("build");
        assert!(table.current.is_empty());
        assert!(table.swaps.is_empty());
        assert!(warnings.is_empty());
    }

    /// 坏配置整份不生效（静默退回默认会让用户以为「设了没效果」）
    #[test]
    fn a_bad_config_is_rejected_as_a_whole() {
        assert!(parse("不是 json").is_err());
        assert!(parse("[1,2]").is_err());
        assert!(parse(r#"{"nope":"ctrl+u"}"#).is_err());
        assert!(parse(r#"{"scrollUp":42}"#).is_err());
        assert!(parse(r#"{"scrollUp:disabled":false}"#).is_err());
        // 键名认不出 / 绑到输入命脉键，都在 build 阶段报错
        assert!(build(&one("scrollUp", "ctrl+q")).is_err());
        assert!(build(&one("scrollUp", "char:j")).is_err());
        for bad in ["enter", "tab", "backspace", "space"] {
            assert!(build(&one("scrollUp", bad)).is_err(), "{bad}");
        }
        // 合法写法都能过
        assert!(parse(r#"{"scrollUp":"ctrl+u","toggleTool:disabled":true}"#).is_ok());
    }

    /// 浮层里的键名跟着覆盖走（禁用显示成 `(禁用)`）
    ///
    /// ⚠️ 只测 `rewrite_keys_with`：全局表一旦装上就撤不掉，测试里装它会让别的用例（`input.rs` 的
    /// Ctrl+U 断言）随机失败 —— 那比没测更糟。
    #[test]
    fn help_text_reflects_the_overrides() {
        let (table, _) = build(&one("scrollUp", "ctrl+u")).expect("build");
        assert_eq!(rewrite_keys_with(&table, "PgUp / PgDn"), "Ctrl+U / PgDn");
        assert_eq!(rewrite_keys_with(&table, "Esc Esc"), "Esc Esc");

        // 禁用：那一行的键名换成 `(禁用)`
        let (table, _) = build(&[("toggleTool", None)]).expect("build");
        assert_eq!(rewrite_keys_with(&table, "Ctrl+O 展开"), "(禁用) 展开");
    }

    /// 键名解析与 `input.rs::normalize` 的可达集一致（抽查：认得出的都能解析，认不出的是错）
    #[test]
    fn key_names_match_what_the_terminal_can_produce() {
        for (name, want) in [
            ("Enter", Key::Enter),
            ("esc", Key::Esc),
            ("Ctrl+O", Key::ToggleToolBlock),
            ("ctrl+END", Key::DocEnd),
            ("pgup", Key::PageUp),
            ("f1", Key::Help),
            ("space", Key::Char(' ')),
            ("char:你", Key::Char('你')),
        ] {
            assert_eq!(parse_key_name(name), Ok(want), "{name}");
        }
        for bad in ["ctrl+q", "ctrl+shift+x", "", "char:"] {
            assert!(parse_key_name(bad).is_err(), "{bad}");
        }
    }

    /// 读真实文件走一遍（含报错文案）：用户唯一能看到的线索就是这句话
    #[test]
    fn a_file_with_a_bad_action_reports_which_action() {
        let path = std::env::temp_dir().join(format!(
            "virlen-cli-keybinds-{}.json",
            std::process::id()
        ));
        std::fs::write(&path, r#"{"scrolUp":"ctrl+u"}"#).expect("写临时配置");
        let err = load_file(&path).expect_err("拼错的动作名要报错");
        assert!(err.contains("scrolUp"), "{err}");

        std::fs::write(&path, r#"{"scrollUp":"ctrl+u"}"#).expect("写临时配置");
        let (table, warnings) = load_file(&path).expect("合法配置");
        assert_eq!(table.swaps.get(&Key::PageUp), Some(&None));
        assert_eq!(warnings.len(), 1);
        let _ = std::fs::remove_file(&path);
    }

    /// 用给定的表跑一次 `apply` 的等价逻辑（全局表只能装一次，这里直接查表）
    fn apply_key_with(table: &Table, key: Key) -> Option<Key> {
        match table.swaps.get(&key) {
            Some(v) => *v,
            None => Some(key),
        }
    }
}
