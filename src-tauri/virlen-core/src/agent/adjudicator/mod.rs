//! 裁决器抽象 —— 「一次性、非流式模型调用 → 结构化结论」的公共骨架。
//!
//! 「裁决」指引擎内部发起的一次性问题求解：给定会话事实与任务载荷，让模型返回一个结论。
//! 比如「上下文摘要」返回摘要文本、「AI 自动回应」返回交互答案（见 [`auto_response`]）。
//! 本模块只收口各种裁决器**共有**的部分：
//! - 输入形状 [`AdjudicationInput`]（会话 / 上下文消息 / 任务事实 / 轮次）；
//! - 请求形状 [`AdjudicationPrompt`]（提示词消息 + 采样参数 + 可选工具）；
//! - 任务契约 [`Adjudicator`]（`build` 组装提示词、`parse` 解析结论）；
//! - 执行器 [`adjudicate`]（校验会话 → 组装 → `request.before` 钩子 → 非流式调用 →
//!   契约护栏 → 用量记账）。
//!
//! ## 三条纪律
//! 1. **解析失败 / 模型违约不是硬错误，而是「没有结论」**：`outcome.verdict` 为 `Err` 时，
//!    调用方必须回退（交互场景回退人工弹窗、摘要回退 `raw`）—— 坏输出绝不能被当成结论用。
//! 2. **调用发生过就记账**：只要 `provider.chat` 返回（不论解析成败）都写 `usage_ledger`，
//!    `kind` = [`AdjudicatorKind::as_str`]；否则白烧的 token 会漏账。
//! 3. **钩子与普通请求同一条通道**：`request.before`，`HookKind::Adjudicate`。这里的
//!    `blocked` **照实生效**（不像压缩 / 标题那样忽略）—— 拦截就是「别发这次请求」，调用方回退。
//!
//! 新增裁决器：实现 [`Adjudicator`] + 在 [`AdjudicatorKind`] 登记一个稳定短名（用量账本的
//! `kind`），调用方用 [`adjudicate`] 执行一次即可。

use crate::agent::cancellation::CancellationToken;
use crate::agent::provider::Provider;
use crate::agent::types::{ChatRequest, Message, Session, TokenUsage, ToolDefinition};
use crate::agent::usage;
use crate::session_db::SessionRepo;
use serde_json::Value;

pub mod auto_continue;
pub mod auto_response;
pub mod transcript;

/// 裁决器种类 —— 稳定短名：用量账本 `kind` / 埋点字段共用一处，不随 UI 文案变。
///
/// 新增裁决器时在这里加变体（`as_str` 用 snake_case，落库口径永久稳定）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdjudicatorKind {
    /// AI 自动回应用户交互（`user_choice` / 授权确认）
    AutoRespond,
    /// 自动继续（是否继续任务 / 按进度选压缩方式）
    AutoContinue,
}

impl AdjudicatorKind {
    /// 稳定短名（`usage_ledger.kind` / 埋点）
    pub fn as_str(self) -> &'static str {
        match self {
            AdjudicatorKind::AutoRespond => "auto_respond",
            AdjudicatorKind::AutoContinue => "auto_continue",
        }
    }
}

/// 一次裁决的输入事实（只读）。
pub struct AdjudicationInput<'a> {
    /// 会话配置（模型 / 采样参数）—— 用于构造请求与记账
    pub session: &'a Session,
    /// 对话上下文（窗口由调用方决定；渲染 / 截断由裁决器自己做）
    pub messages: &'a [Message],
    /// 任务载荷（形状由裁决器定义；如自动回应 = `{ "type": ..., "data": ... }`）
    pub facts: &'a Value,
    /// 当前对话轮次（透传钩子 / 埋点；非对话轮次的裁决传 0）
    pub round: i64,
}

/// 裁决提示词 —— 模型调用前的全部可变量。
#[derive(Debug, Clone)]
pub struct AdjudicationPrompt {
    /// 系统提示词（`None` = 不带）
    pub system_prompt: Option<String>,
    /// 请求消息
    pub messages: Vec<Message>,
    pub temperature: f64,
    pub max_tokens: i64,
    /// 下发的工具定义（默认空；摘要一类要吃前缀缓存的裁决可带与聊天相同的 tools）
    pub tools: Vec<ToolDefinition>,
    /// `tool_choice`（默认 `"none"`）
    pub tool_choice: String,
    /// 是否禁用思考（默认 `Some(false)`：一次性短输出不该把预算耗在推理上）
    pub thinking: Option<bool>,
}

impl Default for AdjudicationPrompt {
    fn default() -> Self {
        Self {
            system_prompt: None,
            messages: Vec::new(),
            temperature: 0.1,
            max_tokens: 512,
            tools: Vec::new(),
            tool_choice: "none".to_string(),
            thinking: Some(false),
        }
    }
}

impl AdjudicationPrompt {
    /// 单条 `user` 消息的默认形态（模板里已含全部指令的裁决用）
    pub fn single_user(content: String) -> Self {
        Self {
            messages: vec![Message {
                id: uuid::Uuid::new_v4().to_string(),
                role: "user".to_string(),
                content: Value::String(content),
                timestamp: crate::telemetry::now_ms(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }
}

/// 裁决器 —— 一种「一次性模型调用 → 结构化结论」的任务定义。
///
/// `build` 只拼提示词（不碰网络 / 存储）；`parse` 只把模型正文变成结论（`Err` = 输出不合契约，
/// 调用方回退）。
pub trait Adjudicator {
    /// 裁决结论类型
    type Verdict;

    /// 稳定种类（用量账本 / 埋点 / 钩子事实共用）
    fn kind(&self) -> AdjudicatorKind;

    /// 组装这次裁决的提示词
    fn build(&self, input: &AdjudicationInput<'_>) -> Result<AdjudicationPrompt, String>;

    /// 解析模型正文 → 结论（不可解析 / 不合契约 → `Err`）
    fn parse(&self, raw: &str, input: &AdjudicationInput<'_>) -> Result<Self::Verdict, String>;
}

/// 执行一次裁决的外部依赖（与具体裁决器无关）。
pub struct AdjudicationEnv<'a> {
    pub provider: &'a dyn Provider,
    pub cancel: &'a CancellationToken,
    /// 会话 id（用量记账归属 / 钩子事实 / 链路 trace 读取）
    pub session_id: &'a str,
    /// Provider 协议（用量账本的缓存口径）
    pub provider_type: &'a str,
    /// Provider 配置 id（用量账本）
    pub provider_config_id: &'a str,
    /// 下发给钩子插件的供应商只读事实（**不含 apiKey**）
    pub hook_provider: &'a crate::hooks::ProviderFacts,
    /// 会话仓库（用量记账）
    pub repo: &'a dyn SessionRepo,
}

/// 一次裁决的结果。
pub struct AdjudicationOutcome<V> {
    /// 模型原始正文（排障用；不落库）
    pub raw: String,
    /// 解析结论；`Err` = 模型违约或输出不可解析
    pub verdict: Result<V, String>,
    /// 本次调用用量：provider 回报优先，缺失时本地估算
    pub usage: TokenUsage,
    /// `usage` 是否来自本地估算
    pub estimated: bool,
    /// 本次请求的墙钟耗时（ms）
    pub duration_ms: i64,
}

/// 执行一次裁决。
///
/// 外层 `Err` = 请求没完成（会话没有模型 / 钩子拦截 / provider 报错 / 取消）—— 没有 usage 可记
/// （与压缩同口径：provider 取消或失败时不回 usage）。
/// `Ok(outcome)` = 请求已发生且已记账；`outcome.verdict` 仍可能是 `Err`（模型违约 / 不可解析）。
pub async fn adjudicate<A: Adjudicator>(
    adjudicator: &A,
    input: &AdjudicationInput<'_>,
    env: &AdjudicationEnv<'_>,
) -> Result<AdjudicationOutcome<A::Verdict>, String> {
    let session = input.session;
    if session.model_id.trim().is_empty() || session.provider_config_id.trim().is_empty() {
        return Err("会话没有配置模型或 Provider".to_string());
    }

    let prompt = adjudicator.build(input)?;
    let mut request = ChatRequest {
        model: session.model_id.clone(),
        messages: prompt.messages,
        system_prompt: prompt.system_prompt,
        tools: prompt.tools,
        temperature: prompt.temperature,
        top_p: session.params.top_p,
        max_tokens: prompt.max_tokens,
        stream: false,
        tool_choice: prompt.tool_choice,
        reasoning_effort: None,
        thinking: prompt.thinking,
        extra_headers: Vec::new(),
    };

    // request.before 插件钩子（kind = adjudicate）：裁决请求也是一次真实模型调用，
    // 网关 / 代理要的自定义头不能漏。
    // ⚠️ 这里的 `blocked` **照实生效**（与压缩 / 标题的「忽略拦截」相反）：调用方把 `Err`
    //    当作「没有结论」回退，既尊重插件意图，也不会发出被拦的请求。
    let meta = crate::hooks::HookMeta {
        kind: crate::hooks::HookKind::Adjudicate,
        provider: env.hook_provider.clone(),
        ..crate::hooks::HookMeta::chat(env.session_id, session.model_id.clone(), input.round)
    };
    let hook_outcome = crate::hooks::host().before_request(&mut request, &meta).await;
    if let Some(reason) = hook_outcome.blocked {
        return Err(format!("裁决请求被插件拦下：{}", reason));
    }

    let started = crate::telemetry::now_ms();
    let response = env.provider.chat(&request, env.cancel).await?;
    let duration_ms = crate::telemetry::now_ms() - started;
    let request_metrics = env.provider.take_request_metrics();

    let raw = response.text_content();
    // 用量：provider 回报优先；没有就按请求体 + 输出粗估（标 estimated）
    let (usage, estimated) = match response.usage.clone() {
        Some(u) => (u, false),
        None => {
            let prompt_tokens = crate::agent::compress::estimate_request_tokens(&request);
            let completion_tokens = crate::agent::compress::estimate_tokens(&raw);
            (
                TokenUsage {
                    prompt_tokens,
                    completion_tokens,
                    total_tokens: prompt_tokens + completion_tokens,
                    cached_tokens: None,
                    cache_write_tokens: None,
                },
                true,
            )
        }
    };
    // 记账：调用已经发生（钱已花掉）→ 无论后面解析成不成功都记。
    usage::record_usage(
        env.repo,
        env.session_id,
        session,
        env.provider_type,
        env.provider_config_id,
        adjudicator.kind().as_str(),
        None,
        None,
        Some(usage.clone()),
        estimated,
        Some(duration_ms),
        request_metrics,
    )
    .await;

    // 契约护栏（与摘要同一套）：模型发起了工具调用 / 正文为空 —— 都不是可用结论
    let verdict = if response
        .tool_calls
        .as_ref()
        .is_some_and(|calls| !calls.is_empty())
    {
        Err("模型返回了工具调用（违反裁决契约）".to_string())
    } else if raw.trim().is_empty() {
        Err("模型返回空正文".to_string())
    } else {
        adjudicator.parse(&raw, input)
    };

    Ok(AdjudicationOutcome {
        raw,
        verdict,
        usage,
        estimated,
        duration_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::types::{SessionParams, StreamEvent};
    use async_trait::async_trait;
    use serde_json::json;
    use std::sync::Mutex;

    /// 记录请求并回放固定响应的 Provider 替身
    struct ScriptedProvider {
        requests: Mutex<Vec<ChatRequest>>,
        response: Mutex<Result<Message, String>>,
    }

    impl ScriptedProvider {
        fn new(response: Message) -> Self {
            Self {
                requests: Mutex::new(Vec::new()),
                response: Mutex::new(Ok(response)),
            }
        }
    }

    #[async_trait]
    impl Provider for ScriptedProvider {
        async fn chat(
            &self,
            request: &ChatRequest,
            _cancel: &CancellationToken,
        ) -> Result<Message, String> {
            self.requests.lock().unwrap().push(request.clone());
            self.response.lock().unwrap().clone()
        }

        async fn chat_stream(
            &self,
            _request: &ChatRequest,
            _cancel: &CancellationToken,
            _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        ) -> Result<(), String> {
            panic!("裁决器不应走流式调用");
        }
    }

    fn session() -> Session {
        Session {
            id: "s1".into(),
            title: "t".into(),
            messages: Vec::new(),
            provider_config_id: "p1".into(),
            model_id: "m-adjudicate".into(),
            system_prompt: "SYS".into(),
            params: SessionParams {
                temperature: 0.7,
                top_p: 0.8,
                max_tokens: 2000,
                stream: true,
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

    /// 测试用裁决器：回显解析出的正文字符串，便于断言契约护栏
    struct EchoAdjudicator;

    impl Adjudicator for EchoAdjudicator {
        type Verdict = String;

        fn kind(&self) -> AdjudicatorKind {
            AdjudicatorKind::AutoRespond
        }

        fn build(&self, input: &AdjudicationInput<'_>) -> Result<AdjudicationPrompt, String> {
            let prompt = input
                .facts
                .get("prompt")
                .and_then(Value::as_str)
                .unwrap_or("echo");
            Ok(AdjudicationPrompt::single_user(prompt.to_string()))
        }

        fn parse(&self, raw: &str, _input: &AdjudicationInput<'_>) -> Result<String, String> {
            Ok(raw.trim().to_string())
        }
    }

    fn reply(content: Value, usage: Option<TokenUsage>) -> Message {
        Message {
            role: "assistant".into(),
            content,
            usage,
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn builds_a_non_streaming_request_and_returns_the_verdict() {
        let provider = ScriptedProvider::new(reply(
            json!(" 42 "),
            Some(TokenUsage {
                prompt_tokens: 30,
                completion_tokens: 2,
                total_tokens: 32,
                cached_tokens: None,
                cache_write_tokens: None,
            }),
        ));
        let facts = json!({ "prompt": "answer me" });
        let session = session();
        let messages = vec![Message {
            role: "user".into(),
            content: json!("hi"),
            ..Default::default()
        }];
        let input = AdjudicationInput {
            session: &session,
            messages: &messages,
            facts: &facts,
            round: 3,
        };
        let cancel = CancellationToken::new();
        let env = AdjudicationEnv {
            provider: &provider,
            cancel: &cancel,
            session_id: "s1",
            provider_type: "openai",
            provider_config_id: "p1",
            hook_provider: &Default::default(),
            repo: &crate::session_db::NoopSessionRepo,
        };
        let outcome = adjudicate(&EchoAdjudicator, &input, &env)
            .await
            .expect("请求应成功");
        assert_eq!(outcome.verdict.expect("应解析成功"), "42");
        assert_eq!(outcome.raw, " 42 ");
        assert!(!outcome.estimated);
        assert_eq!(outcome.usage.total_tokens, 32);

        let requests = provider.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        let req = &requests[0];
        assert_eq!(req.model, "m-adjudicate");
        assert_eq!(req.model, session.model_id);
        assert_eq!(req.system_prompt, None);
        assert!(req.tools.is_empty());
        assert_eq!(req.tool_choice, "none");
        assert!(!req.stream, "裁决必须非流式");
        assert_eq!(req.temperature, 0.1);
        assert_eq!(req.max_tokens, 512);
        assert_eq!(req.thinking, Some(false));
        assert_eq!(req.messages.len(), 1);
        assert_eq!(req.messages[0].text_content(), "answer me");
    }

    #[tokio::test]
    async fn missing_usage_falls_back_to_a_local_estimate() {
        let provider = ScriptedProvider::new(reply(json!("ok"), None));
        let facts = json!({ "prompt": "say ok" });
        let session = session();
        let input = AdjudicationInput {
            session: &session,
            messages: &[],
            facts: &facts,
            round: 0,
        };
        let cancel = CancellationToken::new();
        let env = AdjudicationEnv {
            provider: &provider,
            cancel: &cancel,
            session_id: "s1",
            provider_type: "openai",
            provider_config_id: "p1",
            hook_provider: &Default::default(),
            repo: &crate::session_db::NoopSessionRepo,
        };
        let outcome = adjudicate(&EchoAdjudicator, &input, &env).await.unwrap();
        assert!(outcome.estimated);
        assert!(outcome.usage.prompt_tokens > 0);
        assert_eq!(outcome.usage.completion_tokens, 1);
        assert_eq!(
            outcome.usage.total_tokens,
            outcome.usage.prompt_tokens + outcome.usage.completion_tokens
        );
    }

    #[tokio::test]
    async fn tool_call_output_is_a_contract_violation_not_a_verdict() {
        let mut msg = reply(json!(""), None);
        msg.tool_calls = Some(vec![crate::agent::types::ToolUseContent {
            type_: "tool_use".into(),
            id: "tc1".into(),
            name: "read_file".into(),
            input: json!({}),
        }]);
        let provider = ScriptedProvider::new(msg);
        let facts = json!({ "prompt": "x" });
        let session = session();
        let input = AdjudicationInput {
            session: &session,
            messages: &[],
            facts: &facts,
            round: 0,
        };
        let cancel = CancellationToken::new();
        let env = AdjudicationEnv {
            provider: &provider,
            cancel: &cancel,
            session_id: "s1",
            provider_type: "openai",
            provider_config_id: "p1",
            hook_provider: &Default::default(),
            repo: &crate::session_db::NoopSessionRepo,
        };
        let outcome = adjudicate(&EchoAdjudicator, &input, &env).await.unwrap();
        let err = match outcome.verdict {
            Ok(_) => panic!("工具调用必须判为违约"),
            Err(e) => e,
        };
        assert!(err.contains("工具调用"), "{err}");
    }

    #[tokio::test]
    async fn empty_content_is_a_contract_violation() {
        let provider = ScriptedProvider::new(reply(json!("   "), None));
        let facts = json!({ "prompt": "x" });
        let session = session();
        let input = AdjudicationInput {
            session: &session,
            messages: &[],
            facts: &facts,
            round: 0,
        };
        let cancel = CancellationToken::new();
        let env = AdjudicationEnv {
            provider: &provider,
            cancel: &cancel,
            session_id: "s1",
            provider_type: "openai",
            provider_config_id: "p1",
            hook_provider: &Default::default(),
            repo: &crate::session_db::NoopSessionRepo,
        };
        let outcome = adjudicate(&EchoAdjudicator, &input, &env).await.unwrap();
        assert!(outcome.verdict.is_err());
    }

    #[tokio::test]
    async fn missing_model_or_provider_is_a_hard_error_without_a_call() {
        let provider = ScriptedProvider::new(reply(json!("x"), None));
        let mut session = session();
        session.model_id = " ".into();
        let facts = json!({ "prompt": "x" });
        let input = AdjudicationInput {
            session: &session,
            messages: &[],
            facts: &facts,
            round: 0,
        };
        let cancel = CancellationToken::new();
        let env = AdjudicationEnv {
            provider: &provider,
            cancel: &cancel,
            session_id: "s1",
            provider_type: "openai",
            provider_config_id: "p1",
            hook_provider: &Default::default(),
            repo: &crate::session_db::NoopSessionRepo,
        };
        let err = match adjudicate(&EchoAdjudicator, &input, &env).await {
            Ok(_) => panic!("缺模型必须报错"),
            Err(e) => e,
        };
        assert!(err.contains("没有配置模型"), "{err}");
        assert!(provider.requests.lock().unwrap().is_empty());
    }

    #[test]
    fn kind_strings_are_stable() {
        // 用量账本的 kind 是长期落库口径，改名会让历史统计断档 —— 钉死它
        assert_eq!(AdjudicatorKind::AutoRespond.as_str(), "auto_respond");
        assert_eq!(AdjudicatorKind::AutoContinue.as_str(), "auto_continue");
    }
}
