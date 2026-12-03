//! OpenAI 兼容协议 Provider — OpenAI / DeepSeek / Moonshot / Ollama / 自定义 Base URL
//!
//! 移植自 TS `src/infrastructure/provider/openai.ts`（铁律 1：双引擎同语义）。

use super::blocks::{openai_content, process_vision_content, slice_messages, text_of_content};
use super::sse::{read_sse_lines, SseItem};
use super::Provider;
use super::{apply_extra_headers, json_body_bytes, RequestMetrics};
use super::super::cancellation::CancellationToken;
use super::super::types::{
    ChatRequest, Message, ProgressThrottle, StreamEvent, TokenUsage, ToolUseContent,
    TOOL_PROGRESS_INTERVAL_MS, VISION_IMAGE_ROLE,
};
use async_trait::async_trait;
use serde_json::{json, Value};

/// 从 OpenAI 兼容的 usage 里取出**缓存命中**的输入量（与 TS `openai.ts::cachedTokensFromUsage` 对齐）。
///
/// 不取的话账本里的缓存 token 永远是 0：OpenAI 把缓存命中算在 `prompt_tokens` 里，
/// `total - prompt - completion` 恒等于 0，缓存价永远用不上。
///
/// - OpenAI：`prompt_tokens_details.cached_tokens`
/// - DeepSeek：顶层 `prompt_cache_hit_tokens`
/// - 其它兼容实现多数不返回 → `None`（账本退回推导值）
fn openai_cached_tokens(usage: &Value) -> Option<i64> {
    let n = usage
        .get("prompt_tokens_details")
        .and_then(|d| d.get("cached_tokens"))
        .and_then(Value::as_i64)
        .or_else(|| usage.get("prompt_cache_hit_tokens").and_then(Value::as_i64))?;
    if n > 0 {
        Some(n)
    } else {
        None
    }
}

// ==================== OpenAI 兼容 Provider ====================

pub struct NativeOpenAiProvider {
    api_key: String,
    base_url: String,
    http: reqwest::Client,
    /// 最近一次请求的传输侧事实（引擎取走后清空，见 `Provider::take_request_metrics`）
    metrics: std::sync::Mutex<Option<RequestMetrics>>,
    /// 请求失败重试次数（由引擎按用户设置下发，见 `Provider::set_retry_count`）
    retry: std::sync::atomic::AtomicU32,
}

impl NativeOpenAiProvider {
    pub fn new(_name: &str, api_key: &str, base_url: &str) -> Self {
        Self {
            api_key: api_key.to_string(),
            base_url: base_url.trim_end_matches('/').to_string(),
            http: reqwest::Client::new(),
            metrics: std::sync::Mutex::new(None),
            retry: std::sync::atomic::AtomicU32::new(super::retry::DEFAULT_RETRY_COUNT),
        }
    }

    fn retry_count(&self) -> u32 {
        self.retry.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// 记录本次请求的传输侧事实（覆盖上一次的残留值）
    fn store_metrics(&self, metrics: RequestMetrics) {
        *self.metrics.lock().unwrap() = Some(metrics);
    }

    fn headers(&self, request: &ChatRequest) -> reqwest::header::HeaderMap {
        let mut h = reqwest::header::HeaderMap::new();
        h.insert(
            reqwest::header::CONTENT_TYPE,
            reqwest::header::HeaderValue::from_static("application/json"),
        );
        h.insert(
            reqwest::header::AUTHORIZATION,
            reqwest::header::HeaderValue::from_str(&format!("Bearer {}", self.api_key))
                .unwrap_or_else(|_| reqwest::header::HeaderValue::from_static("")),
        );
        // hook 插件注入的额外头（保留头会被拒绝，见 `apply_extra_headers`）
        apply_extra_headers(&mut h, &request.extra_headers);
        h
    }

    /// 构建 OpenAI 兼容请求体（移植 openai.ts buildRequest）
    pub(super) fn build_request(&self, request: &ChatRequest) -> Value {
        let mut messages: Vec<Value> = Vec::new();

        if let Some(sp) = &request.system_prompt {
            messages.push(json!({ "role": "system", "content": sp }));
        }

        let request_messages = slice_messages(&request.messages);
        for msg in request_messages {
            // `vision_image`：工具把图片交给模型（`role` 只是持久化载体，界面不渲染）。
            // OpenAI 协议的 `tool` 消息 content 只能是字符串，放不下图片 part，因此这里投影成
            // 一条独立的 user 消息（紧跟在 tool 结果之后，合法且语义正确）。
            if msg.role == VISION_IMAGE_ROLE {
                messages.push(json!({
                    "role": "user",
                    "content": openai_content(msg, &msg.content),
                }));
                continue;
            }

            // summary / feedback 角色：转为 user 消息
            if msg.role == "summary" || msg.role == "feedback" {
                messages.push(json!({
                    "role": "user",
                    "content": text_of_content(&msg.content),
                }));
                continue;
            }

            let mut formatted = serde_json::Map::new();
            formatted.insert("role".into(), Value::String(msg.role.clone()));
            // 本地图片伪视觉分析：将图片替换为分析文本（纯文本模型不支持 image 类型）
            // 两条路径都要过块降级（file / quote → 文本），否则自定义块会直接漏给 API
            let content = match process_vision_content(msg) {
                Some(processed) => openai_content(msg, &processed),
                None => openai_content(msg, &msg.content),
            };
            formatted.insert("content".into(), content);

            if let Some(tcs) = &msg.tool_calls {
                if !tcs.is_empty() {
                    let arr: Vec<Value> = tcs
                        .iter()
                        .map(|tc| {
                            json!({
                                "id": tc.id,
                                "type": "function",
                                "function": {
                                    "name": tc.name,
                                    "arguments": serde_json::to_string(&tc.input).unwrap_or_default(),
                                }
                            })
                        })
                        .collect();
                    formatted.insert("tool_calls".into(), Value::Array(arr));
                }
            }

            if msg.role == "assistant" {
                if let Some(rc) = &msg.reasoning_content {
                    formatted.insert("reasoning_content".into(), Value::String(rc.clone()));
                }
            }

            if let Some(tcid) = &msg.tool_call_id {
                formatted.insert("tool_call_id".into(), Value::String(tcid.clone()));
            }

            messages.push(Value::Object(formatted));
        }

        let mut body = json!({
            "model": request.model,
            "messages": messages,
            "temperature": request.temperature,
            "top_p": request.top_p,
            "max_tokens": request.max_tokens,
            "stream": request.stream,
        });

        if !request.tools.is_empty() {
            let tools: Vec<Value> = request
                .tools
                .iter()
                .map(|t| {
                    json!({
                        "type": "function",
                        "function": {
                            "name": t.name,
                            "description": t.description,
                            "parameters": t.parameters,
                        }
                    })
                })
                .collect();
            body["tools"] = Value::Array(tools);
        }
        if !request.tool_choice.is_empty() {
            body["tool_choice"] = Value::String(request.tool_choice.clone());
        }
        // thinking 模式控制（**优先于 reasoningEffort**）—— 与 TS `openai.ts` 逐字对齐：
        // - DeepSeek reasoner：`thinking: { type: 'disabled' }`
        // - OpenAI 兼容 / o 系列：`reasoning_effort: 'none'`
        if request.thinking == Some(false) {
            body["thinking"] = json!({ "type": "disabled" });
            body["reasoning_effort"] = Value::String("none".to_string());
        } else if let Some(re) = &request.reasoning_effort {
            body["reasoning_effort"] = Value::String(re.clone());
        }

        body
    }

    /// 解析非流式响应（移植 openai.ts parseResponse）
    fn parse_response(&self, data: &Value) -> Message {
        let choice = data
            .get("choices")
            .and_then(|c| c.as_array())
            .and_then(|arr| arr.first())
            .cloned()
            .unwrap_or_default();
        let msg = choice.get("message").or_else(|| choice.get("delta")).cloned().unwrap_or_default();

        let mut message = Message {
            id: uuid::Uuid::new_v4().to_string(),
            role: "assistant".to_string(),
            content: msg.get("content").and_then(Value::as_str).unwrap_or("").into(),
            tool_calls: None,
            reasoning_content: None,
            tool_call_id: None,
            is_error: None,
            elapsed_ms: None,
            reasoning_elapsed_ms: None,
            ui_data: None,
            timestamp: chrono::Utc::now().timestamp_millis(),
            streaming: None,
            model: None,
            usage: None,
            image_vision_analyze_optimize: None,
            image_vision_analyze_result: None,
        };

        if let Some(tcs) = msg.get("tool_calls").and_then(Value::as_array) {
            if !tcs.is_empty() {
                let parsed: Vec<ToolUseContent> = tcs
                    .iter()
                    .map(|tc| {
                        let id = tc.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                        let name = tc
                            .get("function")
                            .and_then(|f| f.get("name"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let args = tc
                            .get("function")
                            .and_then(|f| f.get("arguments"))
                            .and_then(Value::as_str)
                            .unwrap_or("{}");
                        let input = serde_json::from_str(args).unwrap_or(Value::Null);
                        ToolUseContent {
                            type_: "tool_use".into(),
                            id,
                            name,
                            input,
                        }
                    })
                    .collect();
                message.tool_calls = Some(parsed);
            }
        }

        if let Some(usage) = data.get("usage") {
            message.usage = Some(TokenUsage {
                prompt_tokens: usage.get("prompt_tokens").and_then(Value::as_i64).unwrap_or(0),
                completion_tokens: usage.get("completion_tokens").and_then(Value::as_i64).unwrap_or(0),
                total_tokens: usage.get("total_tokens").and_then(Value::as_i64).unwrap_or(0),
                cached_tokens: openai_cached_tokens(usage),
                // OpenAI 兼容协议的前缀缓存是**自动**的、不计写入费，也没有写入量可报
                cache_write_tokens: None,
            });
        }

        if let Some(rc) = msg.get("reasoning_content").and_then(Value::as_str) {
            if !rc.is_empty() {
                message.reasoning_content = Some(rc.to_string());
            }
        }

        message
    }
}

#[async_trait]
impl Provider for NativeOpenAiProvider {
    fn take_request_metrics(&self) -> Option<RequestMetrics> {
        self.metrics.lock().unwrap().take()
    }

    fn set_retry_count(&self, count: u32) {
        self.retry
            .store(count, std::sync::atomic::Ordering::Relaxed);
    }

    async fn chat(
        &self,
        request: &ChatRequest,
        cancel: &CancellationToken,
    ) -> Result<Message, String> {
        let body = self.build_request(request);
        let url = format!("{}/chat/completions", self.base_url);
        let request_bytes = json_body_bytes(&body);

        // 发请求 + 判状态码：失败按设置重试（非流式没有事件出口，故不提示重试）。
        // 余额不足不重试，错误文案已翻成「人话首行 + 原文」（见 `provider/retry.rs`）
        let out = super::retry::send_with_retry(
            || self.http.post(&url).headers(self.headers(request)).json(&body),
            cancel,
            self.retry_count(),
            &mut |_| {},
        )
        .await?;
        let response_start_ms = out.response_start_ms;
        let text = out
            .resp
            .text()
            .await
            .map_err(|e| format!("Failed to read the response: {}", e))?;
        // 非流式只能拿到「收完整个响应」的时刻，首字节无法与读取耗时分开 → 不采集
        self.store_metrics(RequestMetrics {
            request_bytes,
            response_start_ms: Some(response_start_ms),
            first_byte_ms: None,
        });
        let data: Value =
            serde_json::from_str(&text).map_err(|e| format!("Failed to parse the response: {}", e))?;
        Ok(self.parse_response(&data))
    }

    async fn chat_stream(
        &self,
        request: &ChatRequest,
        cancel: &CancellationToken,
        on_event: &mut (dyn FnMut(StreamEvent) + Send),
    ) -> Result<(), String> {
        let mut body = self.build_request(request);
        body["stream"] = Value::Bool(true);
        let url = format!("{}/chat/completions", self.base_url);
        let request_bytes = json_body_bytes(&body);

        // 发请求 + 判状态码（失败按设置重试）；重试期间把「在重试」报给引擎，别让界面只显卡死
        let out = super::retry::send_with_retry(
            || self.http.post(&url).headers(self.headers(request)).json(&body),
            cancel,
            self.retry_count(),
            &mut |n| {
                on_event(StreamEvent::Retrying {
                    attempt: n.attempt,
                    max: n.retries,
                    delay_ms: n.delay_ms,
                    error: n.error.to_string(),
                });
            },
        )
        .await?;
        let resp = out.resp;
        // 指标以「成功那一次」为起点：前面几次失败的等待不算进首字节（见 `HttpOutcome`）
        let started = out.attempt_started_ms;
        let response_start_ms = out.response_start_ms;

        let mut reasoning_content = String::new();
        let mut last_usage: Option<TokenUsage> = None;
        // index → (id, name, arguments)
        let mut tool_acc: std::collections::HashMap<usize, (String, String, String)> =
            std::collections::HashMap::new();
        let mut tool_fired = false;
        // 工具参数累积期的进度节流器（见 `StreamEvent::ToolArgsProgress`）
        let mut progress = ProgressThrottle::new(TOOL_PROGRESS_INTERVAL_MS);
        // 首个响应字节的到达时刻（ms，相对 `started`）：取第一个 SSE 行，跳过 Idle 心跳
        let mut first_byte_ms: Option<i64> = None;

        let result = read_sse_lines(resp, cancel, &mut |item: SseItem| {
            let line = match item {
                SseItem::Idle => {
                    // 静默期心跳（§27）：让引擎把节流器里扣着的正文尾部刷出去
                    on_event(StreamEvent::Idle);
                    return true;
                }
                SseItem::Line(l) => {
                    if first_byte_ms.is_none() {
                        first_byte_ms = Some((crate::telemetry::now_ms() - started).max(1));
                    }
                    l
                }
            };
            let trimmed = line.trim();
            if !trimmed.starts_with("data:") {
                return true;
            }
            let data_str = trimmed[5..].trim().to_string();
            if data_str == "[DONE]" {
                on_event(StreamEvent::MessageStop {
                    reasoning_content: if reasoning_content.is_empty() {
                        None
                    } else {
                        Some(reasoning_content.clone())
                    },
                    usage: last_usage.clone(),
                });
                return true;
            }
            let chunk: Value = match serde_json::from_str(&data_str) {
                Ok(v) => v,
                Err(_) => return true,
            };
            let delta = chunk
                .get("choices")
                .and_then(|c| c.as_array())
                .and_then(|arr| arr.first())
                .and_then(|c| c.get("delta"));

            if let Some(delta) = delta {
                if let Some(content) = delta.get("content").and_then(Value::as_str) {
                    on_event(StreamEvent::TextDelta(content.to_string()));
                }
                if let Some(rc) = delta.get("reasoning_content").and_then(Value::as_str) {
                    reasoning_content.push_str(rc);
                    on_event(StreamEvent::ReasoningContentChange(reasoning_content.clone()));
                }
                if let Some(tcs) = delta.get("tool_calls").and_then(Value::as_array) {
                    for tc in tcs {
                        let idx = tc.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                        let entry = tool_acc
                            .entry(idx)
                            .or_insert_with(|| (String::new(), String::new(), String::new()));
                        if let Some(id) = tc.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                            entry.0 = id.to_string();
                        }
                        if let Some(name) = tc
                            .get("function")
                            .and_then(|f| f.get("name"))
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                        {
                            entry.1 = name.to_string();
                        }
                        if let Some(args) = tc
                            .get("function")
                            .and_then(|f| f.get("arguments"))
                            .and_then(Value::as_str)
                        {
                            entry.2.push_str(args);
                            // 参数累积期的进度上报（节流）：工具名在首个分片里已给出
                            if progress.allow(crate::telemetry::now_ms()) {
                                let chars = entry.2.chars().count();
                                let name = entry.1.clone();
                                on_event(StreamEvent::ToolArgsProgress { index: idx, name, chars });
                            }
                        }
                    }
                }
            }

            if let Some(usage) = chunk.get("usage") {
                last_usage = Some(TokenUsage {
                    prompt_tokens: usage.get("prompt_tokens").and_then(Value::as_i64).unwrap_or(0),
                    completion_tokens: usage.get("completion_tokens").and_then(Value::as_i64).unwrap_or(0),
                    total_tokens: usage.get("total_tokens").and_then(Value::as_i64).unwrap_or(0),
                    cached_tokens: openai_cached_tokens(usage),
                    // 同上：OpenAI 兼容协议没有缓存写入量
                    cache_write_tokens: None,
                });
            }

            // finish_reason === tool_calls
            if !tool_fired {
                let finish = chunk
                    .get("choices")
                    .and_then(|c| c.as_array())
                    .and_then(|arr| arr.first())
                    .and_then(|c| c.get("finish_reason"))
                    .and_then(Value::as_str);
                if finish == Some("tool_calls") {
                    tool_fired = true;
                    let mut items: Vec<(usize, (String, String, String))> =
                        tool_acc.drain().collect();
                    items.sort_by_key(|(idx, _)| *idx);
                    for (_, (id, name, args)) in items {
                        let input = serde_json::from_str(&args).unwrap_or(Value::Null);
                        on_event(StreamEvent::ToolUse(ToolUseContent {
                            type_: "tool_use".into(),
                            id,
                            name,
                            input,
                        }));
                    }
                }
            }
            true
        })
        .await;

        self.store_metrics(RequestMetrics {
            request_bytes,
            response_start_ms: Some(response_start_ms),
            first_byte_ms,
        });
        result
    }
}
