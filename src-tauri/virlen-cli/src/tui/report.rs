//! `Report` 类斜杠命令的**文本产出**（`/help` `/status` `/usage` / 未知命令）。
//!
//! 为什么单独一层：这些命令在 TUI 与 `--no-tui` 里各写一遍，是「同一件事两个答案」的老来源 ——
//! `/usage` 的时间窗、`/status` 的字段都曾各写一份（改一处忘一处）。现在文本只在这里生成一次，
//! TUI 把它折成消息区的一行（多行提示按 `\n` 拆），plain 直接打到 stdout / stderr。
//!
//! ⚠️ 这里**只产出文本**：不打印、不碰终端、不改状态（两种模式各自决定往哪儿写）。

use crate::session_rt::SessionRuntime;
use crate::tui::commands::{self, Slash, SlashRoute, UsageArg};
use crate::usage;

/// 生成好的一段报告
pub(crate) struct Report {
    pub(crate) text: String,
    /// 是不是「错误性质的报告」（plain 打到 stderr，TUI 用红色错误行）
    pub(crate) error: bool,
}

impl Report {
    fn ok(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            error: false,
        }
    }

    fn err(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            error: true,
        }
    }
}

/// `/usage all` 的时间窗（14 天）：整个账本按天铺开会把消息区刷满
const USAGE_ALL_WINDOW_MS: i64 = 14 * 24 * 3_600_000;

/// 一条命令的文本报告 —— **非 `Report` 类返回 `None`**（调用方据此走 Ui / Act 分支）
///
/// `ctx` = 当前上下文占用（两种模式各自已经取到，避免这里再异步读库；`None` = 还没有数据）。
pub(crate) async fn report_text(
    rt: &SessionRuntime,
    ctx: Option<i64>,
    cmd: &Slash,
) -> Option<Report> {
    if let Some(r) = report_static(cmd) {
        return Some(r);
    }
    if cmd.route() != SlashRoute::Report {
        return None;
    }
    Some(match cmd {
        Slash::Status => Report::ok(super::plain::status_text(rt, ctx)),
        Slash::Usage(arg) => usage_report(rt, arg).await,
        // `report_static` 与 `route()` 已经把其余变体排除；这里只是穷尽性
        _ => return None,
    })
}

/// 不需要运行时的报告（`/help` / 未知命令）—— 单独拆出来是为了能在单测里直接钉住文案
fn report_static(cmd: &Slash) -> Option<Report> {
    match cmd {
        Slash::Help => Some(Report::ok(commands::help_text())),
        Slash::Unknown(c) => Some(Report::err(format!(
            "未知命令: /{}（/help 查看）",
            c
        ))),
        _ => None,
    }
}

/// `/usage`：本会话（按类型分桶）/ 全部会话（**最近 14 天**按天分桶）
///
/// 为什么「全部」要带窗口：真账本按天铺开是几十行（实测 35+ 行 / 几百条流水），
/// 会把消息区整个刷满 —— 看趋势 14 天已经够了，要看全部请用 `virlen-cli usage`。
async fn usage_report(rt: &SessionRuntime, arg: &UsageArg) -> Report {
    let opts = match arg {
        UsageArg::Session => usage::UsageOptions {
            session: Some(rt.session.id.clone()),
            group_by: "kind".to_string(),
            ..Default::default()
        },
        UsageArg::All => usage::UsageOptions {
            from: Some(virlen_core::telemetry::now_ms() - USAGE_ALL_WINDOW_MS),
            ..Default::default()
        },
        // 不静默退回默认范围：「本会话」与「全部会话」差得远，猜错会让用户拿错数
        UsageArg::Invalid(name) => {
            return Report::err(format!(
                "未知统计范围: {}（不带参数 = 本会话；all = 全部会话）",
                name
            ))
        }
    };
    match usage::report_for(&rt.db, &opts).await {
        Ok(text) => Report::ok(text),
        Err(e) => Report::err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::commands::{CompressArg, EffortArg, ModelArg};
    use virlen_core::agent::compress::CompressMode;

    /// `/help` 与「未知命令」的文案只在这里生成（两种模式共用）—— 内容与归类都对得上
    #[test]
    fn static_reports_cover_help_and_unknown() {
        let help = report_static(&Slash::Help).expect("/help 必须有文本");
        assert!(!help.error);
        assert!(help.text.contains("/queue"), "帮助里要有新命令");

        let unknown = report_static(&Slash::Unknown("nope".into())).expect("未知命令要说一句");
        assert!(unknown.error, "未知命令属于错误性质");
        assert!(unknown.text.contains("nope"), "{}", unknown.text);

        // 非 Report 类不产出静态文本（它们要走 Ui / Act）
        for cmd in [
            Slash::Compress(CompressArg::Ask),
            Slash::Compress(CompressArg::Mode(CompressMode::Ai)),
            Slash::Effort(EffortArg::List),
            Slash::Model(ModelArg::List),
            Slash::Queue,
            Slash::Retry,
            Slash::Edit,
            Slash::Status,
            Slash::Usage(UsageArg::Session),
        ] {
            assert!(
                report_static(&cmd).is_none(),
                "{cmd:?} 不该有静态文本（要运行时的那几条走 report_text）"
            );
        }
    }
}
