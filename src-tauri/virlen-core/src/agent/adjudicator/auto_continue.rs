//! 自动继续裁决器（`AdjudicatorKind::AutoContinue`）—— 在停止点 / 轮次边界压缩前，
//! 让同一个会话模型判断「任务还要不要继续」以及「按当前进度该用哪种压缩方式」。
//!
//! ## 输出协议（JSON）
//! `{ "action": "continue" | "done" | "need_user", "progress": "mid_task" | "stage_complete" | "task_complete",
//!    "compressMode": "ai" | "raw" | "prune", "reason": "<short reason>" }`
//!
//! 解析规则（严格，违约即 `Err` —— 调用方 fail-closed：停止自动继续，不猜）：
//! - `action` / `progress` 必填，trim + 小写后严格匹配；
//! - `action == continue` 时 `compressMode` **必填**（`CompressMode::parse`，大小写不敏感）；
//!   `done` / `need_user` 可缺省（给了非法值仍报错）；
//! - `action == continue && progress == task_complete` → 矛盾，`Err`；
//! - `reason` 可选，截到 300 字符（只用于事件 / 日志，不进埋点）。
//!
//! 没有 `abstain` 字段：拿不准用 `action = "need_user"`（「停」的语义由调用方统一处理）。
//!
//! 结束条件提示词（`{{stop_criteria}}`）来自 `input.facts.stopCriteria`（会话级配置
//! `Session.autoContinue.stopPrompt`，留空则用 [`AUTO_CONTINUE_STOP`] 默认正文）。

use super::transcript::{clip_chars, fill_template, parse_json_object, render_context};
use super::{Adjudicator, AdjudicatorKind, AdjudicationInput, AdjudicationPrompt};
use crate::agent::compress::CompressMode;
use crate::agent::prompts::{AUTO_CONTINUE, AUTO_CONTINUE_STOP};
use serde_json::Value;

/// 任务文本的字符上限（`task` 来自用户消息，防超长任务描述把提示词撑爆）
pub const TASK_MAX_CHARS: usize = 2000;
/// `reason` 字段的字符上限
pub const REASON_MAX_CHARS: usize = 300;

/// 裁决动作：继续 / 任务完成 / 需要用户
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoContinueAction {
    Continue,
    Done,
    NeedUser,
}

impl AutoContinueAction {
    /// 事件 / 埋点里的稳定短名
    pub fn as_str(self) -> &'static str {
        match self {
            AutoContinueAction::Continue => "continue",
            AutoContinueAction::Done => "done",
            AutoContinueAction::NeedUser => "need_user",
        }
    }
}

/// 任务进度（决定压缩方式的指导口径）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoContinueProgress {
    MidTask,
    StageComplete,
    TaskComplete,
}

impl AutoContinueProgress {
    pub fn as_str(self) -> &'static str {
        match self {
            AutoContinueProgress::MidTask => "mid_task",
            AutoContinueProgress::StageComplete => "stage_complete",
            AutoContinueProgress::TaskComplete => "task_complete",
        }
    }
}

/// 触发本次裁决的停点
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContinueStopReason {
    /// 模型给出了最终文本回复（某轮无 tool_calls）
    FinalAnswer,
    /// 工具轮次预算耗尽（最后一轮仍有 tool_calls）
    RoundsExhausted,
    /// 轮次边界压缩前（只用 `compressMode`）
    RoundBoundary,
}

impl ContinueStopReason {
    pub fn as_str(self) -> &'static str {
        match self {
            ContinueStopReason::FinalAnswer => "final_answer",
            ContinueStopReason::RoundsExhausted => "tool_rounds_exhausted",
            ContinueStopReason::RoundBoundary => "round_boundary",
        }
    }
}

/// 一次自动继续裁决的结论
#[derive(Debug, Clone, PartialEq)]
pub struct AutoContinueVerdict {
    pub action: AutoContinueAction,
    pub progress: AutoContinueProgress,
    /// `action == Continue` 时必填；`done` / `need_user` 可缺省
    pub compress_mode: Option<CompressMode>,
    pub reason: String,
}

/// 自动继续裁决器（无状态：事实全部来自 `input.facts`）
pub struct AutoContinueAdjudicator;

impl Adjudicator for AutoContinueAdjudicator {
    type Verdict = AutoContinueVerdict;

    fn kind(&self) -> AdjudicatorKind {
        AdjudicatorKind::AutoContinue
    }

    fn build(&self, input: &AdjudicationInput<'_>) -> Result<AdjudicationPrompt, String> {
        let facts = input.facts;
        let task = facts
            .get("task")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("(no task text)");
        let stop_reason = facts
            .get("stopReason")
            .and_then(Value::as_str)
            .unwrap_or(ContinueStopReason::FinalAnswer.as_str());
        let stop_criteria = facts
            .get("stopCriteria")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(AUTO_CONTINUE_STOP);
        let occupancy = occupancy_text(facts.get("occupancy"));
        let context = render_context(input.messages);
        // 单遍替换：用户写的 `task` / `stopCriteria` 里出现 `{{context}}` 不得被展开
        let task_text = clip_chars(task, TASK_MAX_CHARS);
        let prompt = fill_template(
            AUTO_CONTINUE,
            &[
                ("task", task_text.as_str()),
                ("stop_reason", stop_reason),
                ("occupancy", occupancy.as_str()),
                ("stop_criteria", stop_criteria),
                ("context", context.as_str()),
            ],
        );
        Ok(AdjudicationPrompt::single_user(prompt))
    }

    fn parse(&self, raw: &str, _input: &AdjudicationInput<'_>) -> Result<Self::Verdict, String> {
        let obj = parse_json_object(raw)?;
        let action = match required_word(&obj, "action")?.as_str() {
            "continue" => AutoContinueAction::Continue,
            "done" => AutoContinueAction::Done,
            "need_user" => AutoContinueAction::NeedUser,
            other => return Err(format!("action 取值非法: {}", other)),
        };
        let progress = match required_word(&obj, "progress")?.as_str() {
            "mid_task" => AutoContinueProgress::MidTask,
            "stage_complete" => AutoContinueProgress::StageComplete,
            "task_complete" => AutoContinueProgress::TaskComplete,
            other => return Err(format!("progress 取值非法: {}", other)),
        };
        if action == AutoContinueAction::Continue && progress == AutoContinueProgress::TaskComplete {
            return Err("action=continue 与 progress=task_complete 矛盾".to_string());
        }
        let compress_mode = match obj.get("compressMode") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) if s.trim().is_empty() => None,
            Some(Value::String(s)) => Some(
                CompressMode::parse(s)
                    .ok_or_else(|| format!("compressMode 取值非法: {}", s))?,
            ),
            Some(_) => return Err("compressMode 必须是字符串".to_string()),
        };
        if action == AutoContinueAction::Continue && compress_mode.is_none() {
            return Err("action=continue 必须给出 compressMode".to_string());
        }
        let reason: String = obj
            .get("reason")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .chars()
            .take(REASON_MAX_CHARS)
            .collect();
        Ok(AutoContinueVerdict {
            action,
            progress,
            compress_mode,
            reason,
        })
    }
}

/// 必填的枚举词：缺失 / 非字符串 / 空串 → `Err`
fn required_word(obj: &Value, key: &str) -> Result<String, String> {
    obj.get(key)
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("缺少 {}", key))
}

/// 占用事实 → 提示词里的可读文本
fn occupancy_text(v: Option<&Value>) -> String {
    let Some(v) = v else {
        return "(unknown)".to_string();
    };
    let used = v.get("usedTokens").and_then(Value::as_i64).unwrap_or(0);
    let window = v.get("windowTokens").and_then(Value::as_i64).unwrap_or(0);
    let percent = v.get("percent").and_then(Value::as_u64).unwrap_or(0);
    format!(
        "usedTokens={} windowTokens={} ({}%)",
        used, window, percent
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::types::{Message, Session, SessionParams};
    use serde_json::json;

    fn session() -> Session {
        Session {
            id: "s1".into(),
            title: "t".into(),
            messages: Vec::new(),
            provider_config_id: "p1".into(),
            model_id: "m1".into(),
            system_prompt: String::new(),
            params: SessionParams {
                temperature: 0.7,
                top_p: 1.0,
                max_tokens: 1000,
                stream: false,
                reasoning_effort: None,
            },
            created_at: 0,
            updated_at: 0,
            pinned: false,
            archived: false,
            tags: vec![],
            workspace: None,
            agent_id: None,
            allowed_tools: None,
            skills: None,
            system_prompt_manually_edited: None,
            auto_continue: Default::default(),
        }
    }

    fn parse(raw: &str) -> Result<AutoContinueVerdict, String> {
        let s = session();
        let facts = json!({});
        let input = AdjudicationInput {
            session: &s,
            messages: &[],
            facts: &facts,
            round: 0,
        };
        AutoContinueAdjudicator.parse(raw, &input)
    }

    #[test]
    fn parses_continue_with_compress_mode_case_insensitively() {
        let v = parse(r#"{"action":" Continue ","progress":"MID_TASK","compressMode":"PRUNE","reason":" 还在改文件 "}"#)
            .expect("应解析成功");
        assert_eq!(v.action, AutoContinueAction::Continue);
        assert_eq!(v.progress, AutoContinueProgress::MidTask);
        assert_eq!(v.compress_mode, Some(CompressMode::Prune));
        assert_eq!(v.reason, "还在改文件");
    }

    #[test]
    fn parses_done_without_compress_mode_and_fenced_json() {
        let v = parse("```json\n{\"action\":\"done\",\"progress\":\"task_complete\"}\n```").unwrap();
        assert_eq!(v.action, AutoContinueAction::Done);
        assert_eq!(v.progress, AutoContinueProgress::TaskComplete);
        assert_eq!(v.compress_mode, None);
        // need_user 也不需要 compressMode
        let v = parse(r#"{"action":"need_user","progress":"mid_task"}"#).unwrap();
        assert_eq!(v.action, AutoContinueAction::NeedUser);
    }

    #[test]
    fn continue_requires_a_valid_compress_mode() {
        assert!(parse(r#"{"action":"continue","progress":"mid_task"}"#)
            .unwrap_err()
            .contains("compressMode"));
        assert!(parse(r#"{"action":"continue","progress":"stage_complete","compressMode":"nope"}"#).is_err());
    }

    #[test]
    fn continue_with_task_complete_is_contradictory() {
        let err = parse(r#"{"action":"continue","progress":"task_complete","compressMode":"ai"}"#).unwrap_err();
        assert!(err.contains("矛盾"), "{err}");
    }

    #[test]
    fn missing_or_invalid_action_and_progress_are_errors() {
        assert!(parse(r#"{"progress":"mid_task"}"#).is_err());
        assert!(parse(r#"{"action":"maybe","progress":"mid_task"}"#).is_err());
        assert!(parse(r#"{"action":"done"}"#).is_err());
        assert!(parse("not json").is_err());
    }

    #[test]
    fn reason_is_truncated_to_limit() {
        let raw = json!({
            "action": "done",
            "progress": "task_complete",
            "reason": "x".repeat(REASON_MAX_CHARS + 50)
        })
        .to_string();
        let v = parse(&raw).unwrap();
        assert_eq!(v.reason.chars().count(), REASON_MAX_CHARS);
    }

    #[test]
    fn build_fills_all_placeholders_and_uses_default_stop_criteria() {
        let s = session();
        let facts = json!({
            "task": "把三个文件改完",
            "stopReason": "tool_rounds_exhausted",
            "occupancy": { "usedTokens": 120000, "windowTokens": 200000, "percent": 60 },
        });
        let messages = vec![
            Message {
                role: "user".into(),
                content: json!("把三个文件改完"),
                ..Default::default()
            },
            Message {
                role: "assistant".into(),
                content: json!("改完第一个"),
                ..Default::default()
            },
        ];
        let input = AdjudicationInput {
            session: &s,
            messages: &messages,
            facts: &facts,
            round: 0,
        };
        let prompt = AutoContinueAdjudicator.build(&input).unwrap();
        assert_eq!(prompt.messages.len(), 1);
        let text = prompt.messages[0].text_content();
        assert!(text.contains("把三个文件改完"), "{text}");
        assert!(text.contains("tool_rounds_exhausted"), "{text}");
        assert!(text.contains("usedTokens=120000 windowTokens=200000 (60%)"), "{text}");
        assert!(text.contains(AUTO_CONTINUE_STOP.trim()), "默认结束条件提示词必须注入: {text}");
        assert!(text.contains("[User]\n把三个文件改完"), "{text}");
        assert!(text.contains("[Assistant]\n改完第一个"), "{text}");
        assert!(!text.contains("{{"), "占位符必须全部替换: {text}");
        assert_eq!(prompt.max_tokens, 512);
        assert_eq!(prompt.tool_choice, "none");
        assert_eq!(prompt.thinking, Some(false));
    }

    #[test]
    fn build_uses_user_configured_stop_criteria() {
        let s = session();
        let facts = json!({
            "task": "t",
            "stopReason": "final_answer",
            "stopCriteria": "当测试全部通过时结束",
        });
        let input = AdjudicationInput {
            session: &s,
            messages: &[],
            facts: &facts,
            round: 0,
        };
        let text = AutoContinueAdjudicator.build(&input).unwrap().messages[0].text_content();
        assert!(text.contains("当测试全部通过时结束"), "{text}");
        assert!(!text.contains(AUTO_CONTINUE_STOP.trim()), "用户配置了就不该再注入默认正文");
    }

    /// 单遍替换：用户可控文本里写占位符不得被展开（否则等于把用户输入当模板再跑一遍）
    #[test]
    fn build_does_not_expand_placeholders_inside_user_text() {
        let s = session();
        let facts = json!({
            "task": "把 {{context}} 换成真正内容",
            "stopReason": "final_answer",
            "stopCriteria": "看到 {{occupancy}} 就够了",
        });
        let messages = vec![Message {
            role: "user".into(),
            content: json!("这是真正的转录"),
            ..Default::default()
        }];
        let input = AdjudicationInput {
            session: &s,
            messages: &messages,
            facts: &facts,
            round: 0,
        };
        let text = AutoContinueAdjudicator.build(&input).unwrap().messages[0].text_content();
        assert!(text.contains("把 {{context}} 换成真正内容"), "{text}");
        assert!(text.contains("看到 {{occupancy}} 就够了"), "{text}");
        assert!(text.contains("[User]\n这是真正的转录"), "转录仍要正常注入: {text}");
    }
}
