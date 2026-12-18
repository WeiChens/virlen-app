//! `user_choice` 工具（原生）— 让 AI 向用户提供选择（单选 / 多选）。
//!
//! 没有自身执行逻辑：只返回 [`NativeToolOutcome::Interaction`]，经 `agent:user-interaction-request`
//! 交给 UI（与前端 `UserInteractionRequired` 同一通道，故两侧行为天然一致）。
//! 交互类型与载荷字段必须与前端 `UserInteractionRequired`（`src/domain/tools/types.ts`）一致 —— 改其中
//! 一边必须同步另一边，否则弹窗拿到无法渲染的载荷。
//!
//! **校验前置**：`question` / `options` 在契约里都是必填（`definitions.json`）。缺了就下发一张
//! 渲染不出来的弹窗，而这一轮会一直等用户回应 —— 所以缺参直接按工具级失败回报（`invalid_argument`），
//! 让模型当场补齐，而不是把坏载荷交给界面。

use crate::agent::native_tools::summary::{
    ToolCallFacts, ToolDigest, clip_head, first_line, input_str, one_line,
};
use crate::agent::native_tools::{fail, NativeToolCtx, NativeToolOutcome, ToolFailure};
use serde_json::{json, Map, Value};

/// 缺 `question`
const MISSING_QUESTION_MSG: &str =
    "Missing required parameter: \"question\". Please provide the question to ask the user.";
/// 缺 `options`（空数组也算缺：没有可选项的弹窗无法作答）
const MISSING_OPTIONS_MSG: &str = "Missing required parameter: \"options\". Please provide a non-empty array of strings for the user to choose from.";

/// 工具标记（无字段）：`digest` 挂在它身上
pub(crate) struct UserChoice;

impl ToolDigest for UserChoice {
    fn digest(f: &ToolCallFacts<'_>) -> Option<String> {
        if f.failed {
            return None;
        }
        let question = input_str(f.input, "question")?;
        let q = clip_head(&one_line(question), 80);
        let answer = first_line(f.content);
        if answer.is_empty() {
            Some(format!("\"{}\"", q))
        } else {
            Some(format!("\"{}\" → \"{}\"", q, clip_head(answer, 80)))
        }
    }
}

pub(crate) async fn user_choice_tool(
    _ctx: &NativeToolCtx<'_>,
    args: &Value,
) -> Result<NativeToolOutcome, String> {
    // `question`：必须是非空字符串（非字符串 / 空白都按缺失处理）
    match args.get("question").and_then(|v| v.as_str()) {
        Some(q) if !q.trim().is_empty() => {}
        _ => {
            return Ok(fail(
                ToolFailure::new("invalid_argument", MISSING_QUESTION_MSG)
                    .with_ui(json!({ "parameter": "question" })),
            ))
        }
    }
    // `options`：非空且每一项都是字符串（弹窗按字符串直接渲染，对象/数字会渲染成 [object Object]）
    let options_ok = match args.get("options") {
        Some(Value::Array(items)) => {
            !items.is_empty()
                && items
                    .iter()
                    .all(|v| v.as_str().is_some_and(|s| !s.trim().is_empty()))
        }
        _ => false,
    };
    if !options_ok {
        return Ok(fail(
            ToolFailure::new("invalid_argument", MISSING_OPTIONS_MSG).with_ui(json!({
                "parameter": "options",
                "question": args.get("question").cloned().unwrap_or(Value::Null),
            })),
        ));
    }

    // 等价 TS `{ question, options, multi: args.multi ?? false }`：缺失 / null 字段不下发
    // （JS 的 undefined 序列化即丢弃），multi 缺省 false 但显式值原样透传。
    let mut data = Map::new();
    if let Some(q) = args.get("question") {
        if !q.is_null() {
            data.insert("question".into(), q.clone());
        }
    }
    if let Some(o) = args.get("options") {
        if !o.is_null() {
            data.insert("options".into(), o.clone());
        }
    }
    let multi = match args.get("multi") {
        None | Some(Value::Null) => Value::Bool(false),
        Some(v) => v.clone(),
    };
    data.insert("multi".into(), multi);

    Ok(NativeToolOutcome::Interaction {
        interaction_type: "user_choice".to_string(),
        interaction_data: Value::Object(data),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::bridge::AgentBridgeState;
    use crate::agent::cancellation::CancellationToken;
    use crate::agent::event_sink::TestEventSink;
    use crate::agent::native_tools::execute_native_tool;
    use crate::agent::native_tools::test_util::test_security_bare;

    async fn run(args: Value) -> NativeToolOutcome {
        let dir = std::env::temp_dir().join(format!("virlen_choice_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let sec = test_security_bare(&dir.to_string_lossy());
        let sink = TestEventSink::new();
        let bridge = AgentBridgeState::default();
        let cancel = CancellationToken::new();
        let ctx = NativeToolCtx {
            session_id: "s_choice",
            tool_call_id: "tc_choice",
            cancel: &cancel,
            sink: &sink,
            bridge: &bridge,
            security: &sec,
            repo: crate::agent::native_tools::noop_repo(),
            memory: crate::agent::native_tools::noop_memory(),
            skills: None,
            host: crate::host::default_host().as_ref(),
            settings: crate::agent::native_tools::noop_settings(),
        };
        let outcome = execute_native_tool(&ctx, "user_choice", &args)
            .await
            .expect("user_choice 不应返回 Err");
        std::fs::remove_dir_all(&dir).ok();
        outcome
    }

    fn interaction(outcome: NativeToolOutcome) -> (String, Value) {
        match outcome {
            NativeToolOutcome::Interaction {
                interaction_type,
                interaction_data,
            } => (interaction_type, interaction_data),
            other => panic!("expected Interaction, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn returns_user_choice_interaction() {
        let (type_, data) = interaction(
            run(json!({
                "question": "选哪个？",
                "options": ["A", "B"],
            }))
            .await,
        );
        assert_eq!(type_, "user_choice");
        assert_eq!(data["question"], "选哪个？");
        assert_eq!(data["options"], json!(["A", "B"]));
        // TS `args.multi ?? false`
        assert_eq!(data["multi"], json!(false));
    }

    #[tokio::test]
    async fn multi_passthrough() {
        let (type_, data) = interaction(
            run(json!({
                "question": "多选",
                "options": ["A"],
                "multi": true,
            }))
            .await,
        );
        assert_eq!(type_, "user_choice");
        assert_eq!(data["multi"], json!(true));
    }

    /// 显式传入的非布尔 `multi` 原样透传（不替模型纠正类型）
    #[tokio::test]
    async fn multi_value_is_passed_through_as_is() {
        let (_, data) = interaction(
            run(json!({ "question": "q", "options": ["A"], "multi": "yes" })).await,
        );
        assert_eq!(data["multi"], json!("yes"));
    }

    /// 缺 `question` / null → 失败（否则会弹一张没有问题的对话框，并卡住本轮）
    #[tokio::test]
    async fn missing_question_is_a_failure() {
        for args in [json!({ "options": ["A"] }), json!({ "question": null, "options": ["A"] })] {
            match run(args.clone()).await {
                NativeToolOutcome::Error { content, ui_data } => {
                    assert_eq!(content, MISSING_QUESTION_MSG);
                    let ui = ui_data.expect("失败应带 uiData");
                    assert_eq!(ui["errorKind"], json!("invalid_argument"));
                    assert_eq!(ui["parameter"], json!("question"), "args: {args}");
                }
                other => panic!("args {args} 应报失败，得到 {other:?}"),
            }
        }
    }

    /// `options` 为空 / 缺失 / 含非字符串 → 失败，且回显已拿到的问题
    #[tokio::test]
    async fn bad_options_are_a_failure() {
        for args in [
            json!({ "question": "q" }),
            json!({ "question": "q", "options": [] }),
            json!({ "question": "q", "options": [1, 2] }),
        ] {
            match run(args.clone()).await {
                NativeToolOutcome::Error { content, ui_data } => {
                    assert_eq!(content, MISSING_OPTIONS_MSG);
                    let ui = ui_data.expect("失败应带 uiData");
                    assert_eq!(ui["parameter"], json!("options"), "args: {args}");
                    assert_eq!(ui["question"], json!("q"), "args: {args}");
                }
                other => panic!("args {args} 应报失败，得到 {other:?}"),
            }
        }
    }
}
