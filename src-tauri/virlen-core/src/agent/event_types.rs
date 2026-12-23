//! 引擎会 emit 的全部事件类型名 —— `AgentEvent::new("…")` / `AgentEvent::error(…)` 的字面量全集。
//!
//! 为什么要有这份清单：消费方（CLI TUI 的 `tui/sink/map.rs`）那张分类表是**手抄**的，
//! 靠人记得补行 —— `retrying` / `tool_progress` 就是这样被漏掉的（引擎发了，界面静默）。
//! 清单放在引擎侧，消费方就能用一条断言把「引擎会发 → 我必须登记」变成可执行检查
//! （CLI 侧：`tui/tests.rs::every_engine_event_is_classified`）。
//!
//! ⚠️ 与 TS 侧 `AgentEventType` 是同一条契约的两份镜像：改名 / 新增必须两处同步（铁律 1 / 2）。

/// 引擎 emit 的全部事件类型名（按字母序）。
///
/// 由 `event_types_match_emit_sites` 用源码扫描对账：改引擎的 emit 点而忘了补这里 → core 自己红。
pub const AGENT_EVENT_TYPES: &[&str] = &[
    "assistant_message_created",
    "assistant_message_updated",
    // 自动继续：裁决结果 / 停止原因（`agent/auto_continue.rs`）
    "auto_continue",
    // 自动继续（停止点 / 轮次边界）压缩成功后的 summary 通知
    //（手动压缩走 `cmd_compress_context` 的回值，不发事件 —— 别以为两个入口都广播）
    "context_compressed",
    "error",
    "iteration_end",
    "iteration_max_exceeded",
    "iteration_start",
    "iteration_verify_end",
    "iteration_verify_fail",
    "iteration_verify_pass",
    "iteration_verify_start",
    "retrying",
    "stream_end",
    "stream_event",
    "tool_call",
    "tool_progress",
    "tool_result_created",
    // 引擎注入用户消息（自动继续的「继续」）后
    "user_message_created",
    "vision_image_created",
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    /// `src/agent` 下所有 `.rs` 文件
    fn agent_sources() -> Vec<PathBuf> {
        fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
            let Ok(rd) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|e| e == "rs") {
                    out.push(p);
                }
            }
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("agent");
        let mut out = Vec::new();
        walk(&root, &mut out);
        assert!(!out.is_empty(), "源码扫描没找到文件（目录变了就同步改这个用例）");
        out
    }

    /// 去掉 `#[cfg(test)]` 之后的部分：测试里的 emit 不算「引擎会发」
    fn production_head(src: &str) -> &str {
        let cut = src.find("#[cfg(test)]").unwrap_or(src.len());
        &src[..cut]
    }

    /// 扫出 `AgentEvent::new("<字面量>",…)` 的第一个字符串参数
    fn scan_new(src: &str, out: &mut BTreeSet<String>) {
        let mut rest = src;
        while let Some(i) = rest.find("AgentEvent::new(") {
            let after = &rest[i + "AgentEvent::new(".len()..];
            let t = after.trim_start();
            if let Some(body) = t.strip_prefix('"') {
                if let Some(end) = body.find('"') {
                    let name = &body[..end];
                    // 只认 `snake_case` 类型名（注释 / 文档里出现的示例不是 emit 点）
                    if !name.is_empty()
                        && name
                            .chars()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
                    {
                        out.insert(name.to_string());
                    }
                }
            }
            rest = after;
        }
    }

    /// 引擎 emit 点 ↔ 清单常量必须逐项相等（漏补清单 → 这里先红，而不是等消费方静默）
    #[test]
    fn event_types_match_emit_sites() {
        let mut found = BTreeSet::new();
        for path in agent_sources() {
            // 本文件是清单本体（文档注释里就有示例），不是 emit 点
            if path.file_name().is_some_and(|n| n == "event_types.rs") {
                continue;
            }
            let src = std::fs::read_to_string(&path).expect("读不到 agent 源码");
            let head = production_head(&src);
            scan_new(head, &mut found);
            // `AgentEvent::error(..)` 的类型名写在构造函数里（`types.rs`），扫描侧只需记名字
            if head.contains("AgentEvent::error(") {
                found.insert("error".to_string());
            }
        }
        assert!(
            found.len() >= 10,
            "没扫到事件（写法变了就同步改这个用例）: {found:?}"
        );
        let listed: BTreeSet<String> = AGENT_EVENT_TYPES.iter().map(|s| s.to_string()).collect();
        let missing: Vec<_> = found.difference(&listed).collect();
        let stale: Vec<_> = listed.difference(&found).collect();
        assert!(
            missing.is_empty(),
            "引擎会 emit 这些事件但清单里没有（补 AGENT_EVENT_TYPES）: {missing:?}"
        );
        assert!(
            stale.is_empty(),
            "清单里有引擎不再 emit 的事件（删掉或改回 emit 点）: {stale:?}"
        );
    }

    /// 常量本身：无重复、已排序（方便人工 diff）
    #[test]
    fn manifest_is_sorted_and_unique() {
        let mut sorted = AGENT_EVENT_TYPES.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted, AGENT_EVENT_TYPES);
    }
}
