//! 引擎事件名的分类表（T4b）：`HANDLED` / `IGNORED` / `FALLBACK` 三张表 + `KNOWN` 全集。
//!
//! 为什么单独一张表：`sink.rs` 的那个 `match` 是**靠人记得加分支**的 —— 引擎新增一个事件，
//! TUI 侧静默丢掉，界面上什么都不会显示（`reasoningDelta` 就是这样丢了很久）。
//! 现在把「哪些事件有归宿」写在表里，`classify` 认不出的类型会**记一条日志**（每进程每种一次），
//! `tui/tests.rs::every_sink_branch_is_classified` 再把「分支没登记」变成 CI 报红。
//!
//! ⚠️ 这张表是跨 crate 契约的**手抄本**，权威源是 `virlen-core` 的
//! [`AGENT_EVENT_TYPES`]（`agent/event_types.rs`，由源码扫描自检）。两个方向都有断言：
//! 「`sink.rs` 有分支 → 这里登记」与「引擎会发 → 这里登记」（`tui/tests.rs`）。

/// 有专门分支、会变成 `UiEvent` 的事件
pub(crate) const HANDLED: &[&str] = &[
    "assistant_message_updated",
    "error",
    "iteration_max_exceeded",
    "iteration_start",
    "iteration_verify_fail",
    "iteration_verify_pass",
    "iteration_verify_start",
    // 项目 A / B：引擎一直在发，TUI 以前把它们当未知事件丢了（界面静默）
    "retrying",
    "tool_call",
    "tool_progress",
    "tool_result_created",
    // 自动继续：裁决结果 / 压缩提示 / 注入的「继续」消息（均进消息区一行提示）
    "auto_continue",
    "context_compressed",
    "user_message_created",
];

/// 故意不画的事件（**每一条都要写理由**，否则后人分不清「故意」与「忘了」）
///
/// 理由必须回答「**这个事件里的字段为什么与界面无关**」——说「走别的通道」不算
/// （`tool_progress` 当初就这么写错：它是「模型正在累积工具参数」，不是运行时输出）。
pub(crate) const IGNORED: &[(&str, &str)] = &[
    (
        "stream_event",
        "正文 delta 与 assistant_message_updated 重复（后者还带 messageId）",
    ),
    (
        "assistant_message_created",
        "正文与思考都由 updated 帧带下来，创建帧没有额外信息",
    ),
    (
        "update_message_id",
        "占位 id 换成真 id：已画的块按内容而非 id 定位，不需要跟着改",
    ),
    (
        "stream_end",
        "回合收尾由 `RunFinished` 表达（含用时与错误），这一帧没有额外信息",
    ),
    (
        "iteration_end",
        "界面只关心「第几轮开始」（见 iteration_start），end 帧没有额外信息",
    ),
    (
        "iteration_verify_end",
        "验证结果由 pass / fail 两帧表达，end 帧没有额外信息",
    ),
    (
        "vision_image_created",
        "注入的图片消息角色是 `vision_image`：历史与界面一律跳过（没有可见字段）",
    ),
];

/// 老形态 / 兜底事件：不认识也要留一条日志（不能静默丢）
pub(crate) const FALLBACK: &[&str] = &["tool_result"];

/// 一张事件名的归宿
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    /// 有专门分支
    Handled,
    /// 故意忽略（`IGNORED` 里有理由）
    Ignored,
    /// 兜底：记日志，不画
    Fallback,
    /// 表里没有 —— 引擎新增了事件而 TUI 没跟上
    Unknown,
}

/// 查一个事件名的归宿
pub(crate) fn classify(name: &str) -> Class {
    if HANDLED.contains(&name) {
        Class::Handled
    } else if IGNORED.iter().any(|(n, _)| *n == name) {
        Class::Ignored
    } else if FALLBACK.contains(&name) {
        Class::Fallback
    } else {
        Class::Unknown
    }
}

/// 记一条「不认识的事件」（每种类型每进程一次：流式事件会把日志刷满）
pub(crate) fn note_unknown(name: &str) {
    use std::sync::Mutex;
    use std::sync::OnceLock;
    static SEEN: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
    let seen = SEEN.get_or_init(|| Mutex::new(Vec::new()));
    let mut seen = match seen.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    if seen.iter().any(|n| n == name) {
        return;
    }
    seen.push(name.to_string());
    // 先放下锁再写日志（`term::log` 会开文件，别把锁带进去）
    drop(seen);
    crate::tui::term::log(&format!(
        "未登记的事件类型: {name}（界面不会显示它；补进 tui/sink/map.rs 的表里）"
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// 三张表不能有交集：同一个事件有两个归宿时，行为取决于判断顺序（无人能一眼看出）
    #[test]
    fn tables_are_disjoint() {
        let mut seen = HashSet::new();
        for name in HANDLED {
            assert!(seen.insert(*name), "{name} 重复登记");
        }
        for (name, _) in IGNORED {
            assert!(seen.insert(*name), "{name} 重复登记");
        }
        for name in FALLBACK {
            assert!(seen.insert(*name), "{name} 重复登记");
        }
    }

    /// 忽略的理由必须有内容，且**点名理由类别**（「与界面无关」要比「走别的通道」强）
    #[test]
    fn ignored_entries_have_reasons() {
        // 弱约束（真正的把关是评审）：理由必须归入某一类，而不是一句「不影响」
        const REASON_KINDS: &[&str] = &["重复", "没有额外信息", "无信息量", "不需要", "字段"];
        for (name, reason) in IGNORED {
            assert!(!name.is_empty());
            assert!(
                reason.chars().count() >= 12,
                "{name} 的忽略理由太短：{reason:?}"
            );
            assert!(
                REASON_KINDS.iter().any(|k| reason.contains(k)),
                "{name} 的理由没说清「字段为什么与界面无关」（{REASON_KINDS:?} 之一）：{reason:?}"
            );
        }
    }

    #[test]
    fn classify_routes_each_table() {
        for name in HANDLED {
            assert_eq!(classify(name), Class::Handled, "{name}");
        }
        for (name, _) in IGNORED {
            assert_eq!(classify(name), Class::Ignored, "{name}");
        }
        for name in FALLBACK {
            assert_eq!(classify(name), Class::Fallback, "{name}");
        }
        assert_eq!(classify("brand_new_event"), Class::Unknown);
    }
}
