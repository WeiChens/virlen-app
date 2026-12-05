//! 输入历史的落盘 —— 让 ↑ 能在**下次启动**时还翻得到上次问过的话。
//!
//! 为什么值得单独一层：`UiState.history` 只活在本次进程里（退出即失），而「昨天那句长 prompt 想再来一遍」
//! 是日常动作。opencode 的做法是同款 JSONL（`prompt-history.jsonl`，50 条）；这里只存**纯文本**，
//! 不存附件 / 引用等结构化数据 —— CLI 的输入就是文本，多存一层反而要维护迁移。
//!
//! 三条约定（都是为了「历史坏了也不能拦住用户开工」）：
//! 1. 读：文件不存在 / 有坏行 → 静默跳过（不是错误，更不是致命错误）；
//! 2. 写：只保留最近 [`MAX_ENTRIES`] 条，超限整体重写（几十 KB，重写比增量维护更不容易错）；
//! 3. 相邻重复不入栈（连按回车不会把历史刷满）。

use std::path::{Path, PathBuf};

/// 最多保留多少条（与 opencode 的 `MAX_HISTORY_ENTRIES` 同口径）
pub(crate) const MAX_ENTRIES: usize = 50;
/// 单条最长字符数：超长粘贴不该把文件撑爆，只留前缀（回看时仍能认出是哪一句）
const MAX_CHARS: usize = 2000;

/// 历史文件路径 —— 与会话库同目录（`HostEnv::data_dir()`），文件名带 `cli-` 前缀以免与桌面端将来
/// 可能添加的同名文件撞车。
pub(crate) fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("cli-prompt-history.jsonl")
}

/// 读历史（旧 → 新）；坏行 / 缺文件都按「没有这一条」处理
pub(crate) fn load(path: &Path) -> Vec<String> {
    let Ok(body) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut items: Vec<String> = body
        .lines()
        .filter(|l| !l.trim().is_empty())
        // 一行一条 JSON 字符串：多行 prompt 里的 `\n` 被转义，不会串行
        .filter_map(|l| serde_json::from_str::<String>(l).ok())
        .map(|s| truncate(&s))
        .filter(|s| !s.is_empty())
        .collect();
    if items.len() > MAX_ENTRIES {
        items.drain(..items.len() - MAX_ENTRIES);
    }
    items
}

/// 追加一条（相邻重复不入栈）；返回 Err 只用于调用方记日志，**不影响界面**
pub(crate) fn append(path: &Path, text: &str) -> std::io::Result<()> {
    let item = truncate(text);
    if item.is_empty() {
        return Ok(());
    }
    let mut items = load(path);
    if items.last().map(String::as_str) == Some(item.as_str()) {
        return Ok(());
    }
    items.push(item);
    if items.len() > MAX_ENTRIES {
        items.drain(..items.len() - MAX_ENTRIES);
    }
    write(path, &items)
}

/// 整体重写（唯一写入口：条数上限与去重都在 [`append`] 里定下）
fn write(path: &Path, items: &[String]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut body = String::new();
    for item in items {
        // `serde_json::to_string` 对 String 不会失败（没有可选转义以外的东西）
        body.push_str(&serde_json::to_string(item).unwrap_or_else(|_| "\"\"".to_string()));
        body.push('\n');
    }
    std::fs::write(path, body)
}

/// 去掉首尾空白并截断到 [`MAX_CHARS`]（按**字符**截，别劈开汉字）
fn truncate(s: &str) -> String {
    let t = s.trim();
    if t.chars().count() <= MAX_CHARS {
        t.to_string()
    } else {
        t.chars().take(MAX_CHARS).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("virlen_hist_{}_{}", name, uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("cli-prompt-history.jsonl")
    }

    #[test]
    fn missing_file_is_empty_not_an_error() {
        let p = temp_file("missing");
        assert!(load(&p).is_empty());
        // 目录存在但没有文件 → 同样空
        assert!(p.parent().unwrap().exists());
        std::fs::remove_dir_all(p.parent().unwrap()).ok();
    }

    #[test]
    fn round_trips_multiline_prompts() {
        let p = temp_file("roundtrip");
        append(&p, "第一行\n第二行").unwrap();
        append(&p, "下一句").unwrap();
        assert_eq!(load(&p), vec!["第一行\n第二行", "下一句"]);
        // 文件里一行一条（多行 prompt 不串行）
        let raw = std::fs::read_to_string(&p).unwrap();
        assert_eq!(raw.lines().count(), 2, "{raw:?}");
        std::fs::remove_dir_all(p.parent().unwrap()).ok();
    }

    /// 相邻重复不入栈；中间隔了一条则照常记（用户确实又问了一次）
    #[test]
    fn adjacent_duplicates_are_skipped() {
        let p = temp_file("dedupe");
        append(&p, "a").unwrap();
        append(&p, "a").unwrap();
        append(&p, "b").unwrap();
        append(&p, "a").unwrap();
        assert_eq!(load(&p), vec!["a", "b", "a"]);
        std::fs::remove_dir_all(p.parent().unwrap()).ok();
    }

    /// 只保留最近 MAX_ENTRIES 条（老的从头部丢）
    #[test]
    fn keeps_only_the_newest_entries() {
        let p = temp_file("trim");
        for i in 0..(MAX_ENTRIES + 5) {
            append(&p, &format!("q{i}")).unwrap();
        }
        let got = load(&p);
        assert_eq!(got.len(), MAX_ENTRIES);
        assert_eq!(got.last().unwrap(), &format!("q{}", MAX_ENTRIES + 4));
        assert_eq!(got[0], format!("q{}", 5));
        std::fs::remove_dir_all(p.parent().unwrap()).ok();
    }

    /// 坏行 / 空行跳过，不影响其它条
    #[test]
    fn corrupt_lines_are_skipped() {
        let p = temp_file("corrupt");
        std::fs::write(&p, "{\"oops\":1}\nnot json\n\"ok\"\n\n").unwrap();
        assert_eq!(load(&p), vec!["ok"]);
        std::fs::remove_dir_all(p.parent().unwrap()).ok();
    }

    /// 超长条目截断到上限（按字符，不劈汉字）
    #[test]
    fn long_entries_are_truncated() {
        let p = temp_file("long");
        let long = "汉".repeat(MAX_CHARS + 10);
        append(&p, &long).unwrap();
        let got = load(&p);
        assert_eq!(got[0].chars().count(), MAX_CHARS);
        assert!(got[0].chars().all(|c| c == '汉'));
        std::fs::remove_dir_all(p.parent().unwrap()).ok();
    }
}
