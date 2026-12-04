//! Tool 执行器 — 逐步骤执行 tool calls（Rust 原生 / MCP）、处理用户交互、管理 result 消息
//!
//! ⚠️ **没有 JS 桥路径**：39 个工具全部在 `native_tools` 里原生执行，前端不再有执行器
//! （`agent:tool-request` 通道已于 2026-10 删除）。`exec_path` 只剩 `native` / `mcp` 两种，
//! `security` 缺失时 fail-closed（回一条明确的工具级失败，绝不静默假成功）。

use super::bridge::{AgentBridgeState, BridgeInteractionResult};
use super::cancellation::CancellationToken;
use super::event_sink::EventSink;
use super::host::HostEnv;
use super::llm_round::now_ms;
use super::native_tools;
use super::native_tools::NativeToolCtx;
use super::run_state::{find_next_step, run_to_snapshot};
use super::storm_breaker::check_tool_call_storm;
use super::types::{
    AgentEvent, Message, NativeToolSecurity, Run, ToolCallContext, ToolStep, ToolStepStatus,
};
use crate::session_db::SessionRepo;
use serde_json::{json, Value};

/// 从 tool call 上下文创建 Run
pub fn create_run(session_id: &str, ctx: &ToolCallContext, round: i64) -> Run {
    Run {
        id: format!("run_{}", ctx.assistant_message.id),
        session_id: session_id.to_string(),
        assistant_message_id: ctx.assistant_message.id.clone(),
        steps: ctx
            .tool_uses
            .iter()
            .map(|tc| ToolStep {
                tool_call_id: tc.id.clone(),
                tool_name: tc.name.clone(),
                input: tc.input.clone(),
                status: ToolStepStatus::Pending,
                result: None,
                error: None,
                started_at: None,
                ui_data: None,
            })
            .collect(),
        created_at: now_ms(),
        paused: false,
        round,
    }
}

/// 逐步骤执行 run 中的工具调用。
/// 从第一个非 completed 的 step 开始，遇到暂停时保存进度并返回 false。
///
/// `#[allow(too_many_arguments)]`：run / 取消 / 事件出口 / 桥 / 技能 / 安全策略 / 快照回调 /
/// 会话库 / 宿主 / 配置库，全部是装配链上的独立依赖，收结构体不增约束力。
#[allow(clippy::too_many_arguments)]
pub async fn execute_tool_steps(
    run: &mut Run,
    cancel: &CancellationToken,
    sink: &dyn EventSink,
    bridge: &AgentBridgeState,
    skills: Option<Vec<String>>,
    security: Option<NativeToolSecurity>,
    persist_snapshot: Option<&(dyn Fn(&Run) + Sync + Send)>,
    repo: &dyn SessionRepo,
    // 宿主环境：原生工具（vision）需要「资源 / 数据目录在哪」
    host: &dyn HostEnv,
    // 应用配置仓储（`app_settings`）：`web_search` 需要读搜索源配置
    settings: &dyn crate::session_db::SettingsRepo,
    // 长期记忆仓储（`memories` 表）：`memory_search` / `memory_recall` / `memory_write` 直读它
    memory: &dyn crate::session_db::MemoryRepo,
    // hook 上下文：`tool.before` / `tool.after` 需要会话 id / 轮次 / 供应商事实
    hook_meta: &crate::hooks::HookMeta,
) -> (bool, Vec<Message>) {
    let session_id = run.session_id.clone();
    let trace_id = crate::telemetry::get_session_trace(&session_id);
    let round = run.round;
    let start_index = find_next_step(run);
    let mut tool_result_messages: Vec<Message> = Vec::new();

    for i in start_index..run.steps.len() {
        if cancel.is_cancelled() {
            flush_image_messages(&session_id, repo, sink, host, &mut tool_result_messages).await;
            return (false, tool_result_messages);
        }

        let tool_result;
        {
            let step = &mut run.steps[i];
            step.status = ToolStepStatus::Running;
            step.started_at = Some(now_ms());

            notify_step_start(step, sink, &session_id);
            // exec_path：mcp=MCP 工具（Rust 侧直调外部服务器）；native=Rust 原生工具。
            // ⚠️ mcp 判定**不看 security**：MCP 的授权来自它自己的 per-server 审批配置，
            //    不是本机权限模型。工具名已不带前缀 → 归属只能问 MCP 路由表（`owns`）。
            let exec_path = if crate::mcp::owns(&step.tool_name) {
                "mcp"
            } else {
                "native"
            };
            emit_tool_call_start(step, round, &session_id, &trace_id, exec_path);
            tool_result = execute_single_step(
                &session_id,
                step,
                cancel,
                sink,
                bridge,
                skills.clone(),
                security.clone(),
                repo,
                host,
                settings,
                memory,
                hook_meta,
            )
            .await;
        }

        // 检查是否被暂停
        if tool_result == "__SHELVED__" {
            run.paused = true;
            // 暂停时补发 tool.call.end（status=pause），保证 start/end span 成对
            emit_tool_call_end(&run.steps[i], &session_id, &trace_id, Some("pause"));
            if let Some(p) = persist_snapshot {
                p(run);
            }
            sink.emit_agent_event(
                &session_id,
                &AgentEvent::new(
                    "stream_end",
                    json!({
                        "paused": true,
                        "snapshot": run_to_snapshot(run),
                    }),
                ),
            );
            flush_image_messages(&session_id, repo, sink, host, &mut tool_result_messages).await;
            return (false, tool_result_messages);
        }

        let tool_result_msg = handle_tool_result(&mut run.steps[i], &tool_result, sink, &session_id);
        emit_tool_call_end(&run.steps[i], &session_id, &trace_id, None);
        // 关键：单个 tool 完成即落库（而非等整轮结束再批量写），
        // 即使中途崩溃/卡死，已完成步骤的「工具响应」也已持久化。
        if let Err(e) = repo
            .append_messages_if_alive(&session_id, std::slice::from_ref(&tool_result_msg))
            .await
        {
            eprintln!("[session_db] 写入工具结果消息失败: {}", e);
        }
        tool_result_messages.push(tool_result_msg);

        if cancel.is_cancelled() {
            flush_image_messages(&session_id, repo, sink, host, &mut tool_result_messages).await;
            return (false, tool_result_messages);
        }
        if let Some(p) = persist_snapshot {
            p(run);
        }
    }

    flush_image_messages(&session_id, repo, sink, host, &mut tool_result_messages).await;
    (true, tool_result_messages)
}

/// 本轮工具结束后：把工具排队等注入的「图片消息」追加到结果列表并落库。
///
/// 时机很关键：必须等**本轮所有 tool 消息都已在列**才能追加 —— `tool` 消息之间不能被别的
/// 角色隔断，否则 OpenAI 以「tool_call 没有紧跟响应」报错。取消 / 暂停路径也要排空：否则这条
/// 消息会漂到用户下一次提问才注入，和它服务于的那次回答彻底脱节。
///
/// 除落库外还要**通知界面**（`vision_image_created`）：下一次发送的 `options.messages` 是前端
/// 内存里那份列表，界面若没有这条消息，图就只在数据库里 —— 用户下次提问时模型就看不到它了。
/// 事件里发的是**外置后的副本**（`attachment://` 引用）：界面不渲染它，没必要把几 MB base64
/// 再搬一趟 IPC；组装请求时 `resolve_messages` 会还原成 data URL。
async fn flush_image_messages(
    session_id: &str,
    repo: &dyn SessionRepo,
    sink: &dyn EventSink,
    host: &dyn HostEnv,
    tool_result_messages: &mut Vec<Message>,
) {
    let images = native_tools::drain_image_messages(session_id);
    if images.is_empty() {
        return;
    }
    // 与轮次边界注入同一纪律：落库失败只降级为「只进本轮上下文」，绝不影响本轮执行
    if let Err(e) = repo.append_messages_if_alive(session_id, &images).await {
        eprintln!("[session_db] 写入图片消息失败: {}", e);
    }
    let store = crate::attachment::AttachmentStore::new(&host.data_dir());
    for message in &images {
        let mut wire = message.clone();
        store.externalize_message(&mut wire);
        sink.emit_agent_event(
            session_id,
            &AgentEvent::new("vision_image_created", json!({ "message": wire })),
        );
    }
    tool_result_messages.extend(images);
}

/// 工具输出写入埋点前的截断上限（与前端 truncateText 默认值一致）
const TOOL_RESULT_EMIT_MAX_CHARS: usize = 16384;

/// 按字符截断过长文本（附截断标记）
fn truncate_for_telemetry(input: &str, max: usize) -> String {
    let total = input.chars().count();
    if total <= max {
        return input.to_string();
    }
    let head: String = input.chars().take(max).collect();
    format!("{}\n…[truncated {} chars]", head, total - max)
}

/// 工具名 → 分类 ID（与 JS `src/domain/tools/category.ts` 保持一致，未知回退 `system`）。
///
/// `mcp` 是**唯一不在静态分类表里**的返回值：MCP 工具是运行期动态定义（不在 `definitions.json`），
/// 前端也按「动态分组」呈现它们（方案 §8.6：`TOOL_CATEGORIES` 不加静态项，那是契约测试的断言）。
fn tool_category(tool_name: &str) -> &'static str {
    if crate::mcp::owns(tool_name) {
        return "mcp";
    }
    match tool_name {
        "read_file" | "write_file" | "edit_file" | "delete_file" | "copy_move_file"
        | "list_files" | "file_info" | "mkdir" => "file",
        "search_files_by_name" | "search_text_in_files" => "search",
        "execute_command" | "execute_script" => "execute",
        "search_knowledge_base" | "list_knowledge_bases" | "list_knowledge_base_documents"
        | "get_knowledge_base_document" | "write_to_knowledge_base"
        | "delete_knowledge_base_document" => "knowledge_base",
        "web_search" | "web_fetch" => "web",
        "vision_analyze" => "vision",
        "list_skills" | "read_skill_source" => "skill",
        "todo_write" => "plan",
        "list_messages" | "read_messages" => "chat",
        "get_current_time" | "user_choice" => "system",
        _ => "system",
    }
}

/// 埋点：tool.call.start
///
/// 与 JS 引擎（`src/domain/engine/tool-executor.ts`）保持同一 schema，
/// 使分析器无需区分 rust/js 引擎。
fn emit_tool_call_start(
    step: &ToolStep,
    round: i64,
    session_id: &str,
    trace_id: &Option<String>,
    exec_path: &str,
) {
    let input_keys: Vec<String> = match &step.input {
        Value::Object(map) => map.keys().cloned().collect(),
        _ => Vec::new(),
    };
    let mut props = serde_json::Map::new();
    if let Some(t) = trace_id {
        props.insert("trace_id".into(), json!(t));
    }
    props.insert(
        "session_id".into(),
        json!(crate::telemetry::hash_id(session_id)),
    );
    props.insert("span_id".into(), json!(step.tool_call_id));
    props.insert("tool_name".into(), json!(step.tool_name));
    props.insert("category".into(), json!(tool_category(&step.tool_name)));
    props.insert("exec_path".into(), json!(exec_path));
    props.insert("round".into(), json!(round));
    props.insert("input_keys".into(), json!(input_keys));
    props.insert(
        "input_size".into(),
        json!(serde_json::to_string(&step.input)
            .map(|s| s.len())
            .unwrap_or(0)),
    );
    props.insert("input".into(), step.input.clone());
    crate::telemetry::track("tool.call.start", Value::Object(props));
}

/// 埋点：tool.call.end（schema 与 JS 引擎一致）
fn emit_tool_call_end(
    step: &ToolStep,
    session_id: &str,
    trace_id: &Option<String>,
    status_override: Option<&str>,
) {
    let mut props = serde_json::Map::new();
    if let Some(t) = trace_id {
        props.insert("trace_id".into(), json!(t));
    }
    props.insert(
        "session_id".into(),
        json!(crate::telemetry::hash_id(session_id)),
    );
    props.insert("span_id".into(), json!(step.tool_call_id));
    props.insert("tool_name".into(), json!(step.tool_name));
    props.insert(
        "status".into(),
        json!(status_override.unwrap_or(if step.status == ToolStepStatus::Completed {
            "success"
        } else {
            "fail"
        })),
    );
    if let Some(started) = step.started_at {
        props.insert("duration_ms".into(), json!(now_ms() - started));
    }
    props.insert(
        "is_error".into(),
        json!(step.status == ToolStepStatus::Failed),
    );
    match &step.result {
        Some(r) => {
            props.insert(
                "result".into(),
                json!(truncate_for_telemetry(r, TOOL_RESULT_EMIT_MAX_CHARS)),
            );
            props.insert("result_size".into(), json!(r.chars().count()));
        }
        None => {
            props.insert("result_size".into(), json!(0));
        }
    }
    if let Some(e) = &step.error {
        props.insert("error".into(), json!(e));
    }
    if let Some(t) = step
        .ui_data
        .as_ref()
        .and_then(|d| d.get("type"))
        .and_then(Value::as_str)
    {
        props.insert("ui_data_type".into(), json!(t));
    }
    crate::telemetry::track("tool.call.end", Value::Object(props));
}

/// 通知 UI 当前步骤开始执行
fn notify_step_start(step: &ToolStep, sink: &dyn EventSink, session_id: &str) {
    sink.emit_agent_event(
        session_id,
        &AgentEvent::new(
            "tool_call",
            json!({
                "type": "tool_use",
                "id": step.tool_call_id,
                "name": step.tool_name,
                "input": step.input,
            }),
        ),
    );
}

/// 执行单个 tool step（**带 hook**）：返回结果字符串或特殊标记 `__SHELVED__`。
///
/// 实际执行在 [`execute_step_core`]；这里只包两层壳，因为「钩子必须在所有 return 之前 / 之后
/// 各撞一次」—— 而 core 里有 MCP / 原生 / fail-closed 三条返回路径（还有交互挂起），
/// 在每个 return 前面各插一段是必漏的写法。
#[allow(clippy::too_many_arguments)]
async fn execute_single_step(
    session_id: &str,
    step: &mut ToolStep,
    cancel: &CancellationToken,
    sink: &dyn EventSink,
    bridge: &AgentBridgeState,
    skills: Option<Vec<String>>,
    security: Option<NativeToolSecurity>,
    repo: &dyn SessionRepo,
    host: &dyn HostEnv,
    settings: &dyn crate::session_db::SettingsRepo,
    memory: &dyn crate::session_db::MemoryRepo,
    hook_meta: &crate::hooks::HookMeta,
) -> String {
    // ── tool.before ──
    // 放在 StormBreaker **之前**：被插件拦下的调用不该计入「重复调用」的统计，
    // 否则一个被拦三次的工具会被当成死循环。
    if let Some(reason) = crate::hooks::host().before_tool(step, hook_meta).await {
        step.status = ToolStepStatus::Failed;
        step.error = Some(reason.clone());
        return format!("error: {reason}");
    }

    let mut result = execute_step_core(
        session_id, step, cancel, sink, bridge, skills, security, repo, host, settings, memory,
    )
    .await;

    // ── tool.after ──
    // `__SHELVED__` 是「暂停」标记（工具根本没执行完），不能当结果改写。
    if result != "__SHELVED__" {
        crate::hooks::host()
            .after_tool(step, &mut result, hook_meta)
            .await;
    }
    result
}

/// 真正的工具执行逻辑（不含 hook）
/// 工具**全部**原生 Rust 执行（`is_native_tool` 已是全集 —— 没有桥接工具）。
///
/// `#[allow(too_many_arguments)]`：同上，参数为装配链上的独立依赖，收结构体无收益。
#[allow(clippy::too_many_arguments)]
async fn execute_step_core(
    session_id: &str,
    step: &mut ToolStep,
    cancel: &CancellationToken,
    sink: &dyn EventSink,
    bridge: &AgentBridgeState,
    skills: Option<Vec<String>>,
    security: Option<NativeToolSecurity>,
    // 会话持久化后端：原生工具（消息查询）直读 SQLite，不经 JS 桥
    repo: &dyn SessionRepo,
    // 宿主环境：原生工具（vision）需要「资源 / 数据目录在哪」
    host: &dyn HostEnv,
    // 应用配置仓储：`web_search` 直读 `searchProviders` / `defaultSearchProviderId`
    settings: &dyn crate::session_db::SettingsRepo,
    // 长期记忆仓储：三个记忆工具直读（与会话库同一把连接锁）
    memory: &dyn crate::session_db::MemoryRepo,
) -> String {
    // StormBreaker: 检测工具调用循环
    if check_tool_call_storm(session_id, &step.tool_name, &step.input) {
        step.status = ToolStepStatus::Failed;
        step.error = Some("Tool-call loop detected and blocked automatically".to_string());
        crate::telemetry::track(
            "engine.storm_break",
            json!({
                "trace_id": crate::telemetry::get_session_trace(session_id).unwrap_or_default(),
                "session_id": crate::telemetry::hash_id(session_id),
                "repeated_tool": step.tool_name,
                "repeat_count": 3,
                "window": 6,
            }),
        );
        return "[StormBreaker] Tool \"".to_string()
            + &step.tool_name
            + "\" was repeated across the last few calls and has been blocked automatically. Rethink your strategy: try a different approach, or give the final answer directly.";
    }

    // ===== MCP 工具优先（契约外的动态定义，由 Rust 直调外部服务器） =====
    // 不看 security：见上面 exec_path 的注释。未装配 McpHost 时 Noop 会回一条明确错误，
    // 绝不静默转给 JS 桥（那里永远没有 MCP 工具的执行器）。
    if crate::mcp::owns(&step.tool_name) {
        let mcp_started = crate::telemetry::now_ms();
        // 审批在 `mcp::bridge` 里（ask 档弹 `confirm_mcp_call`）：拒绝 = `[User cancelled]`，
        // 暂存 = 把 run 标成暂停（下面把它翻译成既有的 `__SHELVED__`）。
        let approval_ctx = crate::mcp::McpApprovalCtx {
            session_id,
            tool_call_id: &step.tool_call_id,
            sink,
            bridge,
            cancel,
        };
        let gated =
            crate::mcp::call_with_approval(&step.tool_name, step.input.clone(), &approval_ctx).await;
        let outcome = match gated {
            crate::mcp::McpGatedCall::Done(outcome) => outcome,
            crate::mcp::McpGatedCall::Shelved => {
                crate::telemetry::track(
                    "rust.tool.mcp",
                    json!({
                        "tool_name": step.tool_name,
                        "server": crate::mcp::route(&step.tool_name).map(|route| route.server),
                        "duration_ms": crate::telemetry::now_ms() - mcp_started,
                        "status": "shelved",
                    }),
                );
                return "__SHELVED__".to_string();
            }
        };
        crate::telemetry::track(
            "rust.tool.mcp",
            json!({
                "tool_name": step.tool_name,
                // 只记服务器与耗时，**不记参数与结果正文**（方案 §7.1 第 6 条）
                "server": crate::mcp::route(&step.tool_name).map(|route| route.server),
                "duration_ms": crate::telemetry::now_ms() - mcp_started,
                "status": if outcome.is_error { "fail" } else { "success" },
            }),
        );
        return if outcome.is_error {
            step.status = ToolStepStatus::Failed;
            step.error = Some(outcome.content.clone());
            step.ui_data = outcome.ui_data;
            outcome.content
        } else {
            step.status = ToolStepStatus::Completed;
            step.result = Some(outcome.content.clone());
            step.ui_data = outcome.ui_data;
            outcome.content
        };
    }

    // ===== 原生工具优先（P2：命令 / 文件 / 搜索 / 知识库；Step 2：任务清单 / 用户选择） =====
    if let Some(sec) = &security {
        if native_tools::is_native_tool(&step.tool_name) {
            let ctx = NativeToolCtx {
                session_id,
                tool_call_id: &step.tool_call_id,
                cancel,
                sink,
                bridge,
                security: sec,
                repo,
                skills: skills.as_deref(),
                host,
                settings,
                memory,
            };
            let args = step.input.clone();
            let tool_name = step.tool_name.clone();
            let native_started = crate::telemetry::now_ms();
            let outcome = native_tools::execute_native_tool(&ctx, &tool_name, &args).await;
            {
                let (status, error) = match &outcome {
                    Ok(native_tools::NativeToolOutcome::Value { .. }) => ("success", None),
                    Ok(native_tools::NativeToolOutcome::Interaction { .. }) => ("success", None),
                    Ok(native_tools::NativeToolOutcome::Shelved) => ("shelved", None),
                    Ok(native_tools::NativeToolOutcome::Error { content, .. }) => ("fail", Some(content.clone())),
                    Err(e) => ("fail", Some(e.clone())),
                };
                let mut props = json!({
                    "tool_name": tool_name,
                    "duration_ms": crate::telemetry::now_ms() - native_started,
                    "status": status,
                });
                if let Some(err) = error {
                    if let Some(map) = props.as_object_mut() {
                        map.insert("error".into(), json!(err));
                    }
                }
                crate::telemetry::track("rust.tool.native", props);
            }
            return match outcome {
                Ok(native_tools::NativeToolOutcome::Value { content, ui_data }) => {
                    step.status = ToolStepStatus::Completed;
                    step.result = Some(content.clone());
                    step.ui_data = ui_data;
                    content
                }
                Ok(native_tools::NativeToolOutcome::Error { content, ui_data }) => {
                    step.status = ToolStepStatus::Failed;
                    step.error = Some(content.clone());
                    // 失败同样下发结构化 uiData（D2 的失败侧）：UI 能按界面语言重建，
                    // 而不是把模型侧英文报告直接贴给用户（遗留项 L6）
                    step.ui_data = ui_data;
                    content
                }
                Ok(native_tools::NativeToolOutcome::Shelved) => "__SHELVED__".to_string(),
                Ok(native_tools::NativeToolOutcome::Interaction {
                    interaction_type,
                    interaction_data,
                }) => {
                    handle_user_interaction(
                        session_id,
                        step,
                        &interaction_type,
                        interaction_data,
                        sink,
                        bridge,
                        cancel,
                    )
                    .await
                }
                Err(e) => {
                    step.status = ToolStepStatus::Failed;
                    step.error = Some(e.clone());
                    format!("error: {}", e)
                }
            };
        }
    }

    // ===== 走到这里只可能是「原生工具但 security 缺失」（或不在原生表里的名字）=====
    // 以前这里会回退到 JS 桥执行器；执行器已随 39 个原生实现一起删除（2026-10）。
    // fail-closed 并且**如实告诉模型**：静默假成功比报错糟得多 —— 模型会以为工具跑过了。
    step.status = ToolStepStatus::Failed;
    let msg = format!(
        "error: tool \"{}\" could not run — the security context is missing \
         (the desktop shell failed to resolve the workspace / permissions). \
         Do not retry this call; tell the user to restart the app.",
        step.tool_name
    );
    step.error = Some(msg.clone());
    msg
}

/// 处理用户交互（等待 / 暂存 / 取消）— 通过 JS 桥弹窗
///
/// `cancel`：本次运行的取消令牌 —— 用户点「停止」时交互等待要能结束（否则 run 永久挂在这一步，
/// 见 `bridge::request_user_interaction`）。
async fn handle_user_interaction(
    session_id: &str,
    step: &mut ToolStep,
    interaction_type: &str,
    interaction_data: Value,
    sink: &dyn EventSink,
    bridge: &AgentBridgeState,
    cancel: &CancellationToken,
) -> String {
    let mut data = interaction_data.clone();
    if let Value::Object(map) = &mut data {
        map.insert("toolCallId".into(), Value::String(step.tool_call_id.clone()));
    }

    match bridge
        .request_user_interaction(sink, session_id, interaction_type, data, cancel)
        .await
    {
        Ok(payload) => match BridgeInteractionResult::parse(&payload) {
            BridgeInteractionResult::Value { content, ui_data } => {
                step.status = ToolStepStatus::Completed;
                step.result = Some(content.clone());
                step.ui_data = ui_data;
                content
            }
            BridgeInteractionResult::Error { content, ui_data } => {
                step.status = ToolStepStatus::Failed;
                step.error = Some(content.clone());
                step.ui_data = ui_data;
                content
            }
            BridgeInteractionResult::Shelved => "__SHELVED__".to_string(),
            BridgeInteractionResult::Cancelled => {
                let result = "[User cancelled]".to_string();
                step.status = ToolStepStatus::Failed;
                step.result = Some(result.clone());
                result
            }
        },
        Err(e) => {
            step.status = ToolStepStatus::Failed;
            step.error = Some(e.clone());
            format!("error: {}", e)
        }
    }
}

/// tool step 完成后推送最终输出并插入 tool_result 消息
fn handle_tool_result(
    step: &mut ToolStep,
    tool_result: &str,
    sink: &dyn EventSink,
    session_id: &str,
) -> Message {
    let elapsed_ms = step.started_at.map(|s| now_ms() - s);

    let tool_result_message = Message {
        id: uuid::Uuid::new_v4().to_string(),
        role: "tool".to_string(),
        content: Value::String(tool_result.to_string()),
        tool_call_id: Some(step.tool_call_id.clone()),
        is_error: Some(step.status == ToolStepStatus::Failed),
        elapsed_ms,
        ui_data: step.ui_data.clone(),
        timestamp: now_ms(),
        ..Default::default()
    };

    sink.emit_agent_event(
        session_id,
        &AgentEvent::new(
            "tool_result_created",
            json!({ "message": tool_result_message }),
        ),
    );

    sink.emit_agent_event(
        session_id,
        &AgentEvent::new(
            "tool_call",
            json!({
                "type": "tool_use",
                "id": step.tool_call_id,
                "name": step.tool_name,
                "input": step.input,
                "result": tool_result,
            }),
        ),
    );

    tool_result_message
}

// ==================== 测试 ====================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::types::VISION_IMAGE_ROLE;
    use std::path::PathBuf;

    /// 只回一个临时数据目录的宿主：外置时写入这里，绝不碰真实 `DSH_HOME`
    struct TempHost {
        root: PathBuf,
    }
    impl crate::agent::host::HostEnv for TempHost {
        fn resource_candidates(&self) -> Vec<PathBuf> {
            vec![self.root.clone()]
        }
        fn data_dir(&self) -> PathBuf {
            self.root.clone()
        }
    }

    fn temp_host(tag: &str) -> TempHost {
        let dir = std::env::temp_dir()
            .join(format!("virlen_tool_flush_{}_{}", tag, uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        TempHost { root: dir }
    }

    fn tool_message(id: &str) -> Message {
        Message {
            id: id.into(),
            role: "tool".into(),
            content: json!("🖼️ /w/shot.png"),
            tool_call_id: Some("call_1".into()),
            timestamp: 1,
            ..Default::default()
        }
    }

    fn image_message(id: &str) -> Message {
        Message {
            id: id.into(),
            role: VISION_IMAGE_ROLE.into(),
            content: json!([
                { "type": "text", "text": "Image \"shot.png\" (/w/shot.png)" },
                {
                    "type": "image_url",
                    "image_url": { "url": "data:image/png;base64,AQID", "detail": "auto" }
                }
            ]),
            timestamp: 2,
            ..Default::default()
        }
    }

    /// 图片消息必须排在**本轮所有 tool 结果之后**（否则 tool 消息会被别的角色隔断），
    /// 且排空后不得重复注入。
    #[tokio::test]
    async fn flush_appends_queued_images_after_tool_results() {
        let sid = "s_tool_flush_images";
        let sink = crate::agent::event_sink::TestEventSink::new();
        let host = temp_host("order");
        let mut results: Vec<Message> = vec![tool_message("t1"), tool_message("t2")];
        native_tools::queue_image_message(sid, image_message("img1"));

        flush_image_messages(sid, native_tools::noop_repo(), &sink, &host, &mut results).await;
        assert_eq!(results.len(), 3);
        assert_eq!(results[0].role, "tool");
        assert_eq!(results[1].role, "tool");
        assert_eq!(results[2].role, VISION_IMAGE_ROLE, "图片消息必须排在所有 tool 结果之后");

        // 界面也要收到这条消息（下一次发送的消息列表来自界面内存）；事件里发的是**外置后的引用**，
        // 不把几 MB base64 再搬一趟 IPC
        {
            let events = sink.events.lock().unwrap();
            let image_event = events
                .iter()
                .find(|(_, event)| event["type"] == "vision_image_created")
                .expect("应发出 vision_image_created");
            assert_eq!(image_event.1["data"]["message"]["id"], "img1");
            let url = image_event.1["data"]["message"]["content"][1]["image_url"]["url"]
                .as_str()
                .unwrap();
            assert!(
                url.starts_with("attachment://") && url.ends_with(".png"),
                "事件里应是外置引用，实得 {url}"
            );
        }

        // 幂等：队列已空，再排一次什么也不发生
        flush_image_messages(sid, native_tools::noop_repo(), &sink, &host, &mut results).await;
        assert_eq!(results.len(), 3);
        std::fs::remove_dir_all(&host.root).ok();
    }

    /// 没有待注入图片时是空操作（不能凭空多出一条消息）
    #[tokio::test]
    async fn flush_is_a_noop_without_queued_images() {
        let sid = "s_tool_flush_empty";
        let sink = crate::agent::event_sink::TestEventSink::new();
        let host = temp_host("noop");
        let mut results: Vec<Message> = vec![tool_message("t1")];
        flush_image_messages(sid, native_tools::noop_repo(), &sink, &host, &mut results).await;
        assert_eq!(results.len(), 1);
        assert!(
            {
                let events = sink.events.lock().unwrap();
                events.is_empty()
            },
            "没有图片时不应发事件"
        );
        std::fs::remove_dir_all(&host.root).ok();
    }
}
