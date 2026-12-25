//! Agent 引擎核心类 — 编排 Provider、Tool、Session 的交互
//!
//! 移植自 `src/domain/engine/engine.ts`。
//! - Provider 由前端传入连接信息，Rust 侧构造（原生 OpenAI/Anthropic 或 JS 桥）
//! - 工具执行通过 JS 桥（工具本体仍在 JS）
//! - 事件通过 EventSink 发往前端
//! - 快照保存在内存 Map（页面刷新后不可恢复，与 TS 行为一致）

use super::auto_continue::{
    continue_message, should_auto_compress, AutoContinueRun, MAX_NO_TOOL_CONTINUE_STREAK,
};
use super::adjudicator::auto_continue::{AutoContinueAction, ContinueStopReason};
use super::bridge::AgentBridgeState;
use super::cancellation::CancellationToken;
use super::compress;
use super::event_sink::EventSink;
use super::host::HostEnv;
use super::iteration::{run_iteration, RunIterationParams};
use super::llm_loop::{execute_llm_round, ExecuteLlmRoundParams};
use super::provider::{
    DefaultProviderFactory, Provider, ProviderFactory,
};
use super::run_state::{run_to_snapshot, snapshot_to_run};
use super::storm_breaker::{clear_all_tool_call_histories, clear_tool_call_history};
use super::tool_executor::execute_tool_steps;
use super::types::{
    AgentEvent, Message, NativeToolSecurity, Run, RunSnapshot, SendMessageOptions, Session,
    ToolDefinition,
};
use crate::session_db::{
    MemoryRepo, NoopSessionRepo, NoopSettingsRepo, NoopMemoryRepo, SessionRepo, SettingsRepo,
    TailRepair,
};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

/// 同一会话已有一次压缩在跑（权威兜底：桌面 token 环与手机接口层都先各拦一次）。
/// 手机端 `bridge/host-source.ts` 用的是同一句话（`E_BUSY`），文案刻意一致。
pub const MSG_COMPRESS_BUSY: &str = "该会话正在压缩中";

/// 同一会话已有一个 run 在跑（并发闸的拒绍文案）。
///
/// ⚠️ 与前端 `services/chat/busy.ts::MSG_SESSION_BUSY` **逐字一致**：前端只能靠文案把它归类成
/// 「瞬时拒绍」而不是本轮失败（见铁律 7 / busy.ts）。
pub const MSG_SESSION_BUSY: &str = "该会话正在回复中，请等待完成或先取消";

/// 一次工具循环的结束方式（`execute_tool_loop` 的返回值）。
///
/// 自动继续的停止点判定需要区分「模型自然给出最终回复」与「工具轮次预算耗尽」
/// （旧返回值 `bool` 只能表达「跑完 / 被中断」）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolLoopEnd {
    /// 某轮 LLM 无 tool_calls → 模型自然给出最终回复
    FinalAnswer,
    /// 工具轮次预算耗尽（最后一轮仍有 tool_calls）
    RoundsExhausted,
    /// 用户暂停 / 取消
    Interrupted,
}

/// 一次工具循环的返回：结束方式 + 本次 loop 内是否执行过工具。
///
/// ⚠️ 自动继续的「连续无工具调用保护」（`no_tool_streak`）必须看 `used_tools`，不能只看
/// `FinalAnswer`：一轮「调工具 → 最终答复」同样以 `FinalAnswer` 结束（见 `execute_tool_loop`），
/// 只看结束方式会把正常干活的继续轮次全算成空转（默认上限 10 实际只能续 2 次）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolLoopOutcome {
    pub end: ToolLoopEnd,
    /// 本次 loop 内至少有一轮 LLM 返回了 tool calls 并执行了工具（`ctx.is_some()`）
    pub used_tools: bool,
}

pub struct AgentEngine {
    pub bridge: Arc<AgentBridgeState>,
    pub sink: Arc<dyn EventSink>,
    pub repo: Arc<dyn SessionRepo>,
    /// 宿主环境（资源 / 数据目录）：原生工具（`vision_analyze`）需要
    /// 「模型文件在哪」，而那是宿主才知道的信息（详见 `agent/host.rs`）
    pub host: Arc<dyn HostEnv>,
    /// 应用配置仓储（`app_settings` 表，与会话库**同一把连接**）。
    ///
    /// 显式注入（与 `repo` / `host` 同风格）：原生工具 `web_search` 需要读
    /// `searchProviders` / `defaultSearchProviderId` —— 不必让前端下发，CLI 也自然可用。
    pub settings: Arc<dyn SettingsRepo>,
    /// 长期记忆仓储（`memories` 表，同样与会话库**同一把连接**）。
    ///
    /// 显式注入（同风格）：原生工具 `memory_search` / `memory_recall` / `memory_write` 用它
    /// 读写长期记忆 —— 库打不开时注入 `NoopMemoryRepo`（工具会如实回「本地存储不可用」）。
    pub memory: Arc<dyn MemoryRepo>,
    provider_factory: Arc<dyn ProviderFactory>,
    run_snapshots: Mutex<HashMap<String, RunSnapshot>>,
    active_cancels: Mutex<HashMap<String, CancellationToken>>,
    /// 进行中的上下文压缩（session_id → 取消令牌）。**与 `active_cancels` 分开两张表**：
    /// 那张是 agent run 的并发闸，压缩占住同一个 key 会让会话在压缩期间发不出消息（见 [`CompressSlot`]）。
    compress_cancels: Mutex<HashMap<String, CancellationToken>>,
    /// 「上一轮正常停在停止点」的会话 —— `retry_from_stop_point` 的准入闸。
    ///
    /// ⚠️ 内存态（进程重启即失效）：重启后改设置不会自动续跑 —— 宁可安静不动，也不在
    /// 不知道上一轮怎么结束的情况下自己花一次裁决调用 / 擅自续跑。取消 / 报错 / 迭代模式都不记。
    stop_points: Mutex<HashSet<String>>,
}

/// 并发闸的占位令牌 —— **Drop 时释放**。
///
/// 为什么不能用「`send_message` 末尾手写 remove」：那行 remove 写在 `send_message_inner().await`
/// **之后**，而 panic / future 被丢弃（窗口重载、IPC 中途断开、上层超时）都会跳过它 —— token
/// 于是永久留在 `active_cancels` 里，该会话此后**每次**发送都报「该会话正在回复中」，
/// 只能重启进程（前端 `working` 是 false，所以界面上还看不出漏锁，只会莫名其妙地发不出去）。
/// Drop 不管是正常返回、`?` 早退还是 panic 展开，都会把位置放掉。
struct RunSlot<'a> {
    cancels: &'a Mutex<HashMap<String, CancellationToken>>,
    session_id: String,
}

impl Drop for RunSlot<'_> {
    fn drop(&mut self) {
        // 锁中毒（另一个线程刚 panic）也要放：`unwrap()` 在这条路上会再把会话永久锁死
        let mut map = match self.cancels.lock() {
            Ok(guard) => guard,
            Err(poisoned) => {
                self.cancels.clear_poison();
                poisoned.into_inner()
            }
        };
        map.remove(&self.session_id);
    }
}

/// 进行中压缩的占位令牌 —— **Drop 时从表里摘掉**（理由同 [`RunSlot`]：`?` 早退 / panic
/// 都不该把会话永久锁在「正在压缩中」）。
///
/// ⚠️ 不复用 `active_cancels`：那是 agent run 的并发闸，压缩占住同一个 key 会让该会话在
/// 压缩期间发不出消息（引擎报「该会话正在回复中」）。压缩是旁路能力，闸与取消令牌都自己一份。
pub struct CompressSlot<'a> {
    cancels: &'a Mutex<HashMap<String, CancellationToken>>,
    session_id: String,
    token: CancellationToken,
}

impl CompressSlot<'_> {
    /// 本次压缩的取消令牌（交给 `compress::compress`；用户取消时由它提前返回）
    pub fn token(&self) -> CancellationToken {
        self.token.clone()
    }
}

impl Drop for CompressSlot<'_> {
    fn drop(&mut self) {
        let mut map = match self.cancels.lock() {
            Ok(guard) => guard,
            Err(poisoned) => {
                self.cancels.clear_poison();
                poisoned.into_inner()
            }
        };
        map.remove(&self.session_id);
    }
}

impl AgentEngine {
    /// 仅测试使用（生产走 with_deps）
    #[allow(dead_code)]
    pub fn new(bridge: Arc<AgentBridgeState>, sink: Arc<dyn EventSink>) -> Self {
        Self::with_deps(
            bridge.clone(),
            sink.clone(),
            Arc::new(NoopSessionRepo),
            Arc::new(DefaultProviderFactory {
                bridge,
                sink,
            }),
            crate::host::default_host().clone(),
            Arc::new(NoopSettingsRepo),
            Arc::new(NoopMemoryRepo),
        )
    }

    /// 注入自定义 Provider 工厂（测试 / 定制用）
    #[allow(dead_code)]
    pub fn with_provider_factory(
        bridge: Arc<AgentBridgeState>,
        sink: Arc<dyn EventSink>,
        provider_factory: Arc<dyn ProviderFactory>,
    ) -> Self {
        Self::with_deps(
            bridge,
            sink,
            Arc::new(NoopSessionRepo),
            provider_factory,
            crate::host::default_host().clone(),
            Arc::new(NoopSettingsRepo),
            Arc::new(NoopMemoryRepo),
        )
    }

    /// 注入完整依赖（生产：SQLite repo + 默认 Provider 工厂 + GUI 宿主）
    pub fn with_deps(
        bridge: Arc<AgentBridgeState>,
        sink: Arc<dyn EventSink>,
        repo: Arc<dyn SessionRepo>,
        provider_factory: Arc<dyn ProviderFactory>,
        host: Arc<dyn HostEnv>,
        // 应用配置仓储：与会话库共用同一把连接，原生工具（web_search）直读它
        settings: Arc<dyn SettingsRepo>,
        // 长期记忆仓储：同上（`open_session_db` 用它换到同一把连接上的 `SqliteMemoryRepo`）
        memory: Arc<dyn MemoryRepo>,
    ) -> Self {
        Self {
            bridge,
            sink,
            repo,
            host,
            settings,
            memory,
            provider_factory,
            run_snapshots: Mutex::new(HashMap::new()),
            active_cancels: Mutex::new(HashMap::new()),
            compress_cancels: Mutex::new(HashMap::new()),
            stop_points: Mutex::new(HashSet::new()),
        }
    }

    /// 发送消息并获取回复
    pub async fn send_message(&self, options: SendMessageOptions) -> Result<(), String> {
        let session_id = options.session_id.clone();
        let trace_id = options.trace_id.clone();
        if let Some(t) = &trace_id {
            crate::telemetry::set_session_trace(&session_id, t);
        }
        let cancel = CancellationToken::new();
        // 新 run 开始 → 上一轮的「停在停止点」标记作废（见 `retry_from_stop_point`；
        // 续跑入口自己已经先判过标记，这里清掉不影响它）
        self.clear_stop_point(&session_id);
        // 同一会话同时只允许一个 run（权威闸，不变量见 `acquire_run_slot`）
        let slot = self.acquire_run_slot(&session_id, &cancel)?;
        // 「AI 正在工作」的权威标记（后台服务结束通知的时机判据）：在跑时结束的服务存队列，
        // 到下一次请求前注入；空闲时结束的立刻上屏（见 `native_tools::service::notice`）。
        // 与并发闸同一处下笔：CLI / 手机 / 托盘都经这里，前端那份 `working` 不是权威。
        crate::agent::native_tools::mark_session_active(&session_id);

        let started = crate::telemetry::now_ms();
        crate::telemetry::track(
            "rust.engine.start",
            json!({
                "session_id": crate::telemetry::hash_id(&session_id),
                "trace_id": trace_id.clone().unwrap_or_default(),
            }),
        );

        let result = self.send_message_inner(options, &cancel).await;

        // 正常路径立刻释放（与旧的手写 remove 同一时机）；异常路径（panic / future 丢弃）由 Drop 兜底
        drop(slot);
        clear_tool_call_history(&session_id);
        // 本轮结束 → 回到空闲：把这一轮里攒下的「服务结束」通知交给宿主（界面立刻上屏）；
        // 没接管（CLI / headless）的留回队列，下一次请求前注入。
        crate::agent::native_tools::mark_session_idle(&session_id);

        let mut finish = json!({
            "session_id": crate::telemetry::hash_id(&session_id),
            "trace_id": trace_id.clone().unwrap_or_default(),
            "duration_ms": crate::telemetry::now_ms() - started,
            "status": if result.is_ok() { "success" } else { "fail" },
        });
        if let Some(e) = result.as_ref().err() {
            if let Some(map) = finish.as_object_mut() {
                map.insert("error".into(), json!(e));
            }
        }
        crate::telemetry::track("rust.engine.finish", finish);
        crate::telemetry::clear_session_trace(&session_id);

        result
    }

    /// 标记「该会话上一轮正常停在了停止点」（`stop_points` 字段口径：内存态，重启即失效）
    fn mark_stop_point(&self, session_id: &str) {
        if let Ok(mut set) = self.stop_points.lock() {
            set.insert(session_id.to_string());
        }
    }

    /// 清掉停止点标记（新一轮 run 开始前）：只有**最近一轮**停在停止点才算
    fn clear_stop_point(&self, session_id: &str) {
        if let Ok(mut set) = self.stop_points.lock() {
            set.remove(session_id);
        }
    }

    /// 停点重判（自动继续设置改动后的自动续跑）：会话上一轮正常停在停止点时，
    /// 按**当前**设置重新裁决一次 —— 裁决 continue 就注入「继续」接着跑，仍非 continue 就安静地再停下。
    ///
    /// 准入（任一不满足 → `Ok(false)`，不发模型请求、不写消息、不报错）：
    /// - 该会话上一轮**正常停在停止点**（取消 / 报错 / 迭代模式 / 进程重启后都不算）；
    /// - 该会话的自动继续开关 `session.autoContinue.enabled === true`（**会话级**：现读会话行；
    ///   读库失败按关，会话行不存在时退回 `options.session` 快照）；
    /// - 会话当前没有在跑的 run（先判一次；权威闸仍是 `acquire_run_slot` —— 预检与占位之间
    ///   跨线程仍有窗口，那时按忙归类：`MSG_SESSION_BUSY` → 同样 `Ok(false)`、不报错）。
    ///
    /// 返回 `Ok(true)` = 真的重判了一轮（续跑或再次停下），前端据此才走正常收尾（否则安静摆下）。
    pub async fn retry_from_stop_point(
        &self,
        mut options: SendMessageOptions,
    ) -> Result<bool, String> {
        let session_id = options.session_id.clone();
        if !self
            .stop_points
            .lock()
            .map(|set| set.contains(&session_id))
            .unwrap_or(false)
        {
            return Ok(false);
        }
        let enabled = match self.repo.get_session(&session_id).await {
            Ok(Some(session)) => session.auto_continue.enabled,
            Ok(None) => options.session.auto_continue.enabled,
            Err(e) => {
                eprintln!("[auto_continue] 读取会话自动继续配置失败（按关闭处理）: {}", e);
                false
            }
        };
        if !enabled {
            return Ok(false);
        }
        // 忙（另一端刚起了一个 run）不是错误：安静跳过
        if self
            .active_cancels
            .lock()
            .map(|m| m.contains_key(&session_id))
            .unwrap_or(false)
        {
            return Ok(false);
        }
        options.retry_from_stop_point = true;
        // 预检与 `acquire_run_slot` 的占位之间有跨线程窗口：真遇上忙时同样安静摆下
        //（文案逐字一致，故按文案归类；其余错误照旧上报）
        match self.send_message(options).await {
            Ok(()) => Ok(true),
            Err(e) if e == MSG_SESSION_BUSY => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// 占并发闸（同一会话同时只允许一个 run）—— **原子 check-and-set**。
    ///
    /// 为什么必须在引擎侧也拦：前端 `resumePausedRun` 的忙判据（`isSessionActivelyWorking`）
    /// 与随后的 `await getEngine().getRunSnapshot()` 之间存在 await 窗口（非原子），桌面 + 手机
    ///（或重复触发）可能**都**通过检查、各拿同一份快照恢复一次 → 同一 `tool_call_id` 产出两条
    /// tool 结果 → 服务端 400（`Messages with role 'tool' must be a response to a preceding
    /// message with 'tool_calls'`）。前端那把锁只是第一道防线，引擎侧必须有权威闸
    ///（手机 / 托盘 / CLI 都经这里）。
    ///
    /// 返回的 [`RunSlot`] 保管着取消令牌的占位，**Drop 即释放**：正常返回、`?` 早退、
    /// panic 展开三条路都不会漏。
    fn acquire_run_slot(
        &self,
        session_id: &str,
        cancel: &CancellationToken,
    ) -> Result<RunSlot<'_>, String> {
        let mut cancels = self.active_cancels.lock().unwrap();
        if cancels.contains_key(session_id) {
            // 文案与前端 `MSG_SESSION_BUSY` 一致，保证两端提示同一句话（铁律 7）；
            // 前端靠这句文案把它归类成「瞬时拒绝」而不是本轮失败（见 `services/chat/busy.ts`）
            return Err(MSG_SESSION_BUSY.to_string());
        }
        cancels.insert(session_id.to_string(), cancel.clone());
        drop(cancels);
        Ok(RunSlot {
            cancels: &self.active_cancels,
            session_id: session_id.to_string(),
        })
    }

    async fn send_message_inner(
        &self,
        options: SendMessageOptions,
        cancel: &CancellationToken,
    ) -> Result<(), String> {
        let session_id = options.session_id.clone();
        // `mut`：`session.before` 钩子可以往系统提示词末尾追加一段（**只作用于本轮**）
        let mut session = options.session.clone();
        // 停止点重判（只由 `retry_from_stop_point` 置位，见 `SendMessageOptions` 同名字段）：
        // 不写用户消息、不跑首轮 tool loop、不重放 `session.before`
        let retry_from_stop_point = options.retry_from_stop_point;

        // 0. **崩溃修复**（必须在写入新用户消息之前）：上一轮若崩在中途，库里会留下未定稿占位
        //    （`ui_data.pending`）与悬空 tool_calls；补出来的工具结果必须紧跟在它所属的
        //    assistant 之后，晚一步就会排到用户消息后面（上游直接 400）。
        //    幂等：正常会话每次只是多一次「读尾部 20 行」的查询，零写入。
        //    ⚠️ 暂停恢复（resume）**不修复**：那条 run 还活着（快照只在内存里，进程必然没死），“缺少 tool
        //    结果”是**待执行**而不是崩溃残留；补「程序中断」会把待办当成已完成。
        let repaired: TailRepair = if options.resume_from_snapshot.is_some() {
            TailRepair::default()
        } else {
            match self.repo.repair_tail(&session_id).await {
                Ok(report) => {
                    if report.changed() {
                        eprintln!(
                            "[session_db] 已修复上一轮的中断残留：定稿 {} 条 / 丢弃空回复 {} 条 / 补工具结果 {} 条",
                            report.finalized, report.dropped, report.tool_results
                        );
                    }
                    report
                }
                Err(e) => {
                    eprintln!("[session_db] 尾部修复失败（继续本次请求）: {}", e);
                    TailRepair::default()
                }
            }
        };

        // 0. 持久化（先落库再开始循环）：会话元数据 + 用户消息。JS 卡住 / 崩溃不影响落库；写入失败不中断
        //    聊天（尽力而为）。
        //    ⚠️ 会话时间（updated_at）由前端在用户点发送时随 session 一起 upsert；这里的消息写入刻意不刷新
        //    它（AI 回复 / 工具结果同理，见 `SessionRepo::append_messages`）
        if let Err(e) = self.repo.upsert_session(&session).await {
            eprintln!("[session_db] upsert session 失败: {}", e);
        }

        // 0′. **session.before 插件钩子** —— 一轮对话真正开始前（GUI / CLI / 手机都经这里）。
        //
        // ⚠️ 必须在 upsert **之后**：插件追加的系统提示词只作用于本轮请求，不能写进库。
        //    （`session` 是局部拷贝，改它不影响下一次发送，也不影响库里的那一行。）
        // ⚠️ 也必须在写用户消息**之前**：拦在这里，库里不会留下“用户说了话但永远没回复”的记录。
        // ⚠️ 停止点重判（`retry_from_stop_point`）**不重放**：那是上一轮同一句话的续判，
        //    再触发一次 `session.before` 等于让插件对一个会话级时机做两次副作用。
        let hook_provider = match &options.provider {
            Some(conn) => crate::hooks::ProviderFacts::safe(conn),
            None => crate::hooks::ProviderFacts::default(),
        };
        if !retry_from_stop_point {
            let session_facts = crate::hooks::SessionFacts {
                // 没有历史 + 不是断点恢复 = 这个会话的第一轮
                is_new: options.resume_from_snapshot.is_none() && options.messages.is_empty(),
                message_count: options.messages.len(),
            };
            // meta 先算：下面要把 `session` 可变借出去，再读它的字段就晚了
            let session_hook_meta = crate::hooks::HookMeta {
                kind: crate::hooks::HookKind::Session,
                provider: hook_provider.clone(),
                ..crate::hooks::HookMeta::chat(&session_id, session.model_id.clone(), 0)
            };
            let session_blocked = crate::hooks::host()
                .before_session(&mut session, &session_facts, &session_hook_meta)
                .await;
            if let Some(reason) = session_blocked {
                return Err(reason);
            }
        }

        // 0b. 落库用户消息（上一步的后半段）。
        //    断点恢复（resume）时**不重复整表回写**：此时 `options.messages` 是全量历史，
        //    而它们在这之前就由引擎增量直落过（assistant / tool 结果各自落库，见
        //    `execute_llm_round` / `execute_tool_steps`）。整表 upsert 一遍纯属浪费，
        //    且随历史线性变慢 —— 正是「暂停恢复时交互弹窗要等好几秒」的根因之一
        //    （恢复跳过 LLM，这段耗时不再被 LLM 等待掩盖）。
        //    正常发送才需要「先落库再开始循环」（把新用户消息落库）。
        //    停止点重判（`retry_from_stop_point`）没有新用户消息：写进去就是一条假的「继续」。
        if options.resume_from_snapshot.is_none() && !retry_from_stop_point {
            if let Err(e) = self
                .repo
                .append_messages_if_alive(&session_id, &options.messages)
                .await
            {
                eprintln!("[session_db] 写入用户消息失败: {}", e);
            }
        }

        // 1. 获取 provider
        // `Arc` 而非 `Box`：同一个实例还要挂进自动回应运行时（见下方 `AutoRespondRuntime`），
        // 让裁决与主对话共用同一把 apiKey / 连接配置。
        let provider: Arc<dyn Provider> = match &options.provider {
            Some(conn) => Arc::from(self.provider_factory.create(conn)),
            None => return Err("Provider is not configured".to_string()),
        };
        // 请求失败重试次数（用户设置 `modelRequestRetryCount`，默认 3）——
        // 与连接信息无关，所以创建后补一句，不去改工厂 / `create_native_provider` 的签名。
        // 读一次 `app_settings`（单条 SQL），相对一次模型请求可忽略。
        super::provider::retry::apply_retry_count(provider.as_ref(), self.settings.as_ref()).await;
        // 上下文硬阈值（`app_settings.contextThresholdPercent`，默认 250% × 上下文窗口）：
        // 开局拍一份快照，`execute_llm_round` 每轮 LLM 请求发出前判一次 —— 超线就不再发起下一轮
        // （口径与报错文案见 `context_limit`）
        let context_limit =
            super::context_limit::ContextLimit::from_settings(self.settings.as_ref()).await;
        // 用量记账需要知道「钱花在哪个 provider 上」（连接信息已随 options 传入，见 ProviderConnection）
        let (provider_type, provider_config_id) = match &options.provider {
            Some(conn) => (conn.provider_type.clone(), conn.provider_id.clone()),
            None => (String::new(), String::new()),
        };
        // AI 自动回应运行时：挂到桥上，供 `request_user_interaction` 收口取用（默认关，
        // 开关在 `auto_respond_enabled` 里每次交互现读 `app_settings`）。
        // ⚠️ 守卫必须绑定到具名变量并活到函数末尾 —— 写成 `let _ = ...` 会当场 Drop，
        //    运行时空槽，自动回应永远不生效（同 `RunSlot` 纪律）。
        let _auto_respond_slot = self.bridge.register_auto_responder(
            &session_id,
            Arc::new(super::adjudicator::auto_response::AutoRespondRuntime {
                provider: provider.clone(),
                session: session.clone(),
                repo: self.repo.clone(),
                settings: self.settings.clone(),
                hook_provider: hook_provider.clone(),
                provider_type: provider_type.clone(),
                provider_config_id: provider_config_id.clone(),
            }),
        );
        // 下发给 hook 插件的供应商只读事实（地址 / 协议 / 名字 / 配置 id，**不含 apiKey**）。
        // ⚠️ 它已经在上面（`session.before` 之前）算过一次：`ProviderFacts::safe` 是唯一的下发口。

        // 2. 解析可用工具列表
        let tool_defs: Vec<ToolDefinition> = if options.enable_tools {
            options.tool_defs.clone()
        } else {
            Vec::new()
        };

        // 3. 维护内存中的消息列表，随 tool 循环增长
        //
        //    断点恢复（resume）时以本地库为权威读回消息，而不用前端经 IPC 传来的整份历史：暂停时全部消息
        //    均已落库（见 `execute_llm_round` / `execute_tool_steps` 的增量直落），引擎直接读库可省掉
        //    「前端序列化整份历史 → IPC → Rust 反序列化」这段 O(历史) 开销 —— 恢复跳过 LLM，这段开销不再
        //    被 LLM 等待掩盖，正是大历史下「继续时弹窗要等好几秒」的主因。
        //    ⚠️ 读的是 `get_context_messages` 而非 `get_messages`：请求组装只会用到最后一个 `summary` 及其
        //    之后的消息，已被压缩的旧历史不必读进内存。
        //    读库失败 / 库不可用（Noop）/ 读到空时回退到前端传来的 `messages`（前端恢复时传空数组）。
        let base_messages = if options.resume_from_snapshot.is_some() || repaired.changed() {
            match self.repo.get_context_messages(&session_id).await {
                Ok(msgs) if !msgs.is_empty() => msgs,
                _ => options.messages.clone(),
            }
        } else {
            options.messages.clone()
        };
        // 图片引用还原（库里只存 `attachment://`，见 `crate::attachment`）+ 压缩遮罩重建，
        // 与自动继续重载同一份实现（`load_model_context`）。
        // 停止点重判（`retry_from_stop_point`）没有前端传来的历史可退：以库为权威读回
        // （与自动继续重载同一份实现），读库失败 / 空 → 报错而不拿空上下文顶替
        // （那会让下一次请求只剩 system prompt）。
        let mut current_messages = if retry_from_stop_point {
            self.reload_model_context(&session_id).await?
        } else {
            self.load_model_context(&session_id, base_messages).await
        };
        let mut remaining_rounds = options.max_tool_rounds;

        let skills = session.skills.clone();

        // 4. 断点恢复：直接跳到执行未完成的 tool steps
        if let Some(snapshot) = &options.resume_from_snapshot {
            // 恢复时同样要跑 `tool.before` / `tool.after`：快照里的待办步骤与正常执行同一个收口点
            let resume_hook_meta = crate::hooks::HookMeta {
                kind: crate::hooks::HookKind::Tool,
                provider: hook_provider.clone(),
                ..crate::hooks::HookMeta::chat(
                    &session_id,
                    session.model_id.clone(),
                    snapshot.round,
                )
            };
            let resumed = self
                .resume_run(
                    snapshot,
                    &session_id,
                    cancel,
                    &session,
                    skills.clone(),
                    options.security.clone(),
                    &current_messages,
                    options.max_tool_rounds,
                    &resume_hook_meta,
                )
                .await;
            match resumed {
                None => return Ok(()), // 恢复未完成（再次暂停）
                Some((messages, rounds)) => {
                    current_messages = messages;
                    remaining_rounds = rounds;
                }
            }
        }

        // 5. tool call 主循环（迭代模式或普通模式）
        let completed: bool;
        if let Some(goal) = &options.iteration_goal {
            let persist_closure = |sid: &str, run: &Run| self.persist_snapshot(sid, run);
            let clear_closure = |sid: &str| self.clear_snapshot(sid);
            let result = run_iteration(RunIterationParams {
                goal: &super::types::Goal {
                    description: goal.clone(),
                },
                session: &session,
                provider: provider.as_ref(),
                tool_defs: &tool_defs,
                current_messages: &current_messages,
                session_id: &session_id,
                cancel,
                sink: self.sink.as_ref(),
                bridge: self.bridge.as_ref(),
                skills: skills.clone(),
                security: options.security.clone(),
                effective_max_tokens: options.max_tokens.unwrap_or(session.params.max_tokens),
                reasoning_effort: options.reasoning_effort.clone(),
                max_iterations: options.max_iterations,
                repo: self.repo.as_ref(),
                host: self.host.as_ref(),
                settings: self.settings.as_ref(),
                memory: self.memory.as_ref(),
                provider_type: &provider_type,
                provider_config_id: &provider_config_id,
                hook_provider: &hook_provider,
                persist_snapshot: Some(&persist_closure),
                clear_snapshot: Some(&clear_closure),
                context_limit,
            })
            .await?;
            completed = result.0;
        } else {
            let persist_closure = |sid: &str, run: &Run| self.persist_snapshot(sid, run);
            let clear_closure = |sid: &str| self.clear_snapshot(sid);
            let auto_run = AutoContinueRun {
                session: &session,
                provider: provider.as_ref(),
                tool_defs: &tool_defs,
                session_id: &session_id,
                cancel,
                context_limit,
                hook_provider: &hook_provider,
                provider_type: &provider_type,
                provider_config_id: &provider_config_id,
            };
            // 自动继续外循环：每次 `execute_tool_loop` 在停止点（最终回复 / 工具轮次耗尽）返回；
            // 开启时由裁决器决定是否注入「继续」再跑一轮，直到 done / need_user / 失败 / 上限。
            let mut continue_rounds: i64 = 0;
            let mut no_tool_streak: i64 = 0;
            let mut interrupted = false;
            let mut finished = false;
            // 停止点重判（`retry_from_stop_point`）：上一轮已经停在停止点，**不跑首轮 tool loop**，
            // 直接从下面的停止点门禁 / 裁决开始 —— 与「裁决 done 之后再来一次」同一入口。
            // 这一次 `no_tools_this_loop` 为真但 `no_tool_streak` 是 0，不会被空转保护误拦。
            let mut skip_first_loop = retry_from_stop_point;
            loop {
                let outcome = if skip_first_loop {
                    skip_first_loop = false;
                    ToolLoopOutcome {
                        end: ToolLoopEnd::FinalAnswer,
                        used_tools: false,
                    }
                } else {
                    self.execute_tool_loop(
                        &session,
                        provider.as_ref(),
                        &tool_defs,
                        &mut current_messages,
                        remaining_rounds,
                        &session_id,
                        cancel,
                        skills.clone(),
                        options.security.clone(),
                        options.max_tokens.unwrap_or(session.params.max_tokens),
                        options.reasoning_effort.clone(),
                        &provider_type,
                        &provider_config_id,
                        &hook_provider,
                        &persist_closure,
                        &clear_closure,
                        context_limit,
                        continue_rounds,
                    )
                    .await?
                };
                let end = outcome.end;
                if end == ToolLoopEnd::Interrupted || cancel.is_cancelled() {
                    interrupted = true;
                    break;
                }
                // 「本次 loop 没用过工具、并且以最终回复停下」才计入连续空转（见 `ToolLoopOutcome`）
                let no_tools_this_loop = end == ToolLoopEnd::FinalAnswer && !outcome.used_tools;
                // 每个停止点现读配置（会话级：现读会话行）：会话中途在 UI 开关「自动继续」即时生效
                let cfg = self.auto_continue_config(&session_id, &session, context_limit).await;
                if !cfg.enabled {
                    finished = true;
                    break;
                }
                if continue_rounds >= cfg.max_rounds {
                    self.emit_auto_continue_status(&session_id, "max_reached", continue_rounds);
                    finished = true;
                    break;
                }
                // 连续无工具调用保护：前几个「继续」轮次都没用工具 → 不再空转（检查在写「继续」之前）
                if no_tools_this_loop && no_tool_streak >= MAX_NO_TOOL_CONTINUE_STREAK {
                    self.emit_auto_continue_status(&session_id, "no_progress", continue_rounds);
                    finished = true;
                    break;
                }
                // 重载模型上下文（含刚落库的最终回复 / 工具结果），算占用；
                // 读库失败不得拿空列表顶替（那会让下一轮请求只剩 system prompt）
                let messages = self.reload_model_context(&session_id).await?;
                let used = compress::context_tokens(&messages).unwrap_or(0);
                let stop_reason = if end == ToolLoopEnd::FinalAnswer {
                    ContinueStopReason::FinalAnswer
                } else {
                    ContinueStopReason::RoundsExhausted
                };
                let verdict = match self
                    .adjudicate_auto_continue(
                        &auto_run,
                        &cfg,
                        &messages,
                        stop_reason,
                        continue_rounds,
                        used,
                    )
                    .await
                {
                    Ok(v) => v,
                    Err("cancelled") => {
                        interrupted = true;
                        break;
                    }
                    // 裁决失败 / 非法 / 超时 → 停止自动继续（fail-closed，不猜）
                    Err(_) => {
                        finished = true;
                        break;
                    }
                };
                if verdict.action != AutoContinueAction::Continue {
                    finished = true;
                    break;
                }
                // 停止点（agent 结束循环）：确定性规则：占用到触发线才压缩（裁决只决定方式；
                // 60% 强制规则在压缩内部）；不过「压了也白压」闸（同 TS no_gain）→ 本次不压，继续对话。
                // 执行循环（工具轮次之间）不按触发线压，见 `execute_tool_loop` 的轮次边界注释。
                if should_auto_compress(&cfg, used, &messages, "stop_point") {
                    let Some(requested) = verdict.compress_mode else {
                        finished = true;
                        break;
                    };
                    if let Err(e) = self
                        .compress_for_auto_continue(&auto_run, &cfg, requested, used)
                        .await
                    {
                        if cancel.is_cancelled() {
                            interrupted = true;
                            break;
                        }
                        // 压缩失败 / 压缩后仍超硬阈值 → 结束 run（可见错误，不发下一轮）
                        return Err(e);
                    }
                }
                // 追加「继续」用户消息（落库 + 事件）；会话已删 / 写入失败 → 停止
                let msg = continue_message(continue_rounds + 1);
                match self
                    .repo
                    .append_messages_if_alive(&session_id, std::slice::from_ref(&msg))
                    .await
                {
                    Ok(true) => {}
                    Ok(false) => {
                        finished = true;
                        break;
                    }
                    Err(e) => {
                        eprintln!("[session_db] 写入「继续」消息失败: {}", e);
                        finished = true;
                        break;
                    }
                }
                self.sink.emit_agent_event(
                    &session_id,
                    &AgentEvent::new("user_message_created", json!({ "message": &msg })),
                );
                // 与库对齐：重载含刚压缩的 summary / 刚写入的「继续」消息
                //（下一次 `execute_tool_loop` 的请求上下文就是这一份）
                current_messages = self.reload_model_context(&session_id).await?;
                continue_rounds += 1;
                if no_tools_this_loop {
                    no_tool_streak += 1;
                } else {
                    no_tool_streak = 0;
                }
                // 每个「继续」轮次重置工具轮次预算
                remaining_rounds = options.max_tool_rounds;
            }
            // 正常停在停止点（非取消 / 非报错）→ 记标记：`retry_from_stop_point` 只对这类会话
            // 按新设置重判（取消 / 报错的会话不算 —— 那是用户叫停或失败，不该被设置改动推着续跑）
            if finished && !interrupted {
                self.mark_stop_point(&session_id);
            }
            completed = finished && !interrupted;
        }

        if completed {
            self.sink.emit_agent_event(
                &session_id,
                &AgentEvent::new("stream_end", json!({})),
            );
        }
        Ok(())
    }

    /// 断点恢复：从 snapshot 重建 run，执行未完成的 tool steps
    ///
    /// `#[allow(too_many_arguments)]`：快照恢复要把整条装配链的原样上下文（会话 / 取消 /
    /// 技能 / 安全策略 / 当前消息 / 轮次上限）一起带进去，逐项都是独立事实，无内聚可压。
    #[allow(clippy::too_many_arguments)]
    async fn resume_run(
        &self,
        snapshot: &RunSnapshot,
        session_id: &str,
        cancel: &CancellationToken,
        _session: &Session,
        skills: Option<Vec<String>>,
        security: Option<NativeToolSecurity>,
        current_messages: &[Message],
        max_tool_rounds: i64,
        hook_meta: &crate::hooks::HookMeta,
    ) -> Option<(Vec<Message>, i64)> {
        let mut run = snapshot_to_run(snapshot, session_id);
        let (completed, tool_result_messages) = execute_tool_steps(
            &mut run,
            cancel,
            self.sink.as_ref(),
            self.bridge.as_ref(),
            skills,
            security,
            Some(&|r: &Run| {
                let snap = run_to_snapshot(r);
                if let Ok(mut map) = self.run_snapshots.lock() {
                    map.insert(session_id.to_string(), snap);
                }
            }),
            self.repo.as_ref(),
            self.host.as_ref(),
            self.settings.as_ref(),
            self.memory.as_ref(),
            hook_meta,
        )
        .await;

        // 恢复执行产生的 tool 结果已由 execute_tool_steps 在执行途中增量直落，无需重复写
        let mut messages = current_messages.to_vec();
        messages.extend(tool_result_messages);

        if !completed {
            return None;
        }

        // 恢复后所有待办步骤都已执行完（快照里的 pending / running 变为 completed / failed），
        // 这份快照**必须清掉**：否则 `send_message` 收尾时 `finishWorking` 会读到一个「残留快照」，
        // 把会话误标成「已暂停，是否继续？」；更糟的是下次「继续」会按残留快照把这些步骤
        // **再跑一遍** → 同一 tool_call_id 产出第二条 tool 结果 → 服务端 400
        //（`Messages with role 'tool' must be a response to a preceding message with 'tool_calls'`）。
        // 恢复后的这一轮 LLM 若又产生 tool_calls，会由 `execute_llm_round` 重新落一份新快照。
        self.clear_snapshot(session_id);

        let remaining = max_tool_rounds - snapshot.round.max(1);
        Some((messages, remaining))
    }

    /// 模型上下文还原：图片引用还原（`attachment://` → data URL）+ 压缩遮罩重建。
    ///
    /// 启动路径与自动继续重载（压缩 / 写「继续」之后）**同一份实现**（铁律 3）：
    /// 压缩遮罩按 `compactions` 记录重建上下文（区间被移走、summary 放到原位）；
    /// 没有记录 → 不动，provider 继续走「最后一条 summary」位置切片，老会话行为不变。
    async fn load_model_context(&self, session_id: &str, mut messages: Vec<Message>) -> Vec<Message> {
        crate::attachment::AttachmentStore::new(&self.host.data_dir())
            .resolve_messages(&mut messages);
        match self.repo.list_compactions(session_id).await {
            Ok(masks) if !masks.is_empty() => {
                crate::agent::context::apply_compaction_masks(&messages, &masks)
            }
            Ok(_) => messages,
            Err(e) => {
                eprintln!("[session_db] 读取压缩记录失败（按旧规则切片）: {}", e);
                messages
            }
        }
    }

    /// 从库里重载模型上下文（自动继续：压缩 / 写「继续」后与库对齐）。
    ///
    /// 读库失败 / 读到空 → `Err`：**不得**拿空列表顶替（那会让下一轮请求只剩 system prompt）。
    /// 启动路径 `send_message_inner` 的兜底是回退前端 `options.messages`，这里没有第二份可退。
    async fn reload_model_context(&self, session_id: &str) -> Result<Vec<Message>, String> {
        let base = self
            .repo
            .get_context_messages(session_id)
            .await
            .map_err(|e| format!("读取会话上下文失败: {}", e))?;
        if base.is_empty() {
            return Err("读取会话上下文失败：上下文为空".to_string());
        }
        Ok(self.load_model_context(session_id, base).await)
    }

    /// Tool call 主循环：LLM 调用 → 工具执行 → 结果合并
    #[allow(clippy::too_many_arguments)]
    async fn execute_tool_loop(
        &self,
        session: &Session,
        provider: &dyn Provider,
        tool_defs: &[ToolDefinition],
        current_messages: &mut Vec<Message>,
        remaining_rounds: i64,
        session_id: &str,
        cancel: &CancellationToken,
        skills: Option<Vec<String>>,
        security: Option<NativeToolSecurity>,
        effective_max_tokens: i64,
        reasoning_effort: Option<String>,
        provider_type: &str,
        provider_config_id: &str,
        hook_provider: &crate::hooks::ProviderFacts,
        persist_closure: &(dyn Fn(&str, &Run) + Sync + Send),
        clear_closure: &(dyn Fn(&str) + Sync + Send),
        // 上下文硬阈值快照（超过即不再发起下一轮 LLM 请求，见 `context_limit`）
        context_limit: super::context_limit::ContextLimit,
        // 自动继续已注入的「继续」轮次（只用于裁决事件 / 埋点的 round 字段）
        continue_rounds: i64,
    ) -> Result<ToolLoopOutcome, String> {
        let mut rounds = remaining_rounds;
        let mut round_index: i64 = 0;
        // 本次 loop 内是否执行过工具（`no_tool_streak` 判据，见 `ToolLoopOutcome`）
        let mut used_tools = false;
        // 上一次轮次边界压缩前的实测占用（无效压缩循环闸，见 `auto_continue_round_boundary`）：
        // 中间只要有一轮没压（真的降下去了）就清零
        let mut last_boundary_compress_used: Option<i64> = None;
        // 自动继续上下文：轮次边界压缩（每轮注入边界消息之后、LLM 请求之前）共用
        let auto_run = AutoContinueRun {
            session,
            provider,
            tool_defs,
            session_id,
            cancel,
            context_limit,
            hook_provider,
            provider_type,
            provider_config_id,
        };

        while rounds > 0 {
            rounds -= 1;
            round_index += 1;

            // 轮次边界：上一批工具的 tool_result 已合并、下一次 LLM 请求尚未发出。
            // 把「AI 回复期间用户已应用的任务清单变更」注入消息列表，让紧接着的这次
            // 请求就能看到（与 TS 引擎 `onRoundBoundary` 同一时机，铁律 1）。
            super::bridge::inject_round_boundary_messages(
                self.bridge.as_ref(),
                self.sink.as_ref(),
                self.repo.as_ref(),
                session_id,
                current_messages,
            )
            .await;

            // 自动继续：轮次边界只在**超硬阈值**（`execute_llm_round` 入口本会报错终止本轮）
            // 时压缩 → 重载；agent 执行循环中**不按触发线压缩**（触发线压缩只在结束循环的停止点做）。
            // 顺序在注入边界消息**之后**：注入的消息也计入占用并进入压缩切片。
            match self
                .auto_continue_round_boundary(
                    &auto_run,
                    current_messages,
                    continue_rounds,
                    last_boundary_compress_used,
                )
                .await
            {
                Ok(true) => {
                    // 记下「压前占用」：下一轮若实测仍 ≥ 它（压了没降），就不再压第二次
                    last_boundary_compress_used = compress::context_tokens(current_messages);
                    // 读库失败按错误结束（不拿空上下文顶替）
                    *current_messages = self.reload_model_context(session_id).await?;
                }
                Ok(false) => {
                    last_boundary_compress_used = None;
                }
                Err(e) => {
                    if cancel.is_cancelled() {
                        return Ok(ToolLoopOutcome {
                            end: ToolLoopEnd::Interrupted,
                            used_tools,
                        });
                    }
                    return Err(e);
                }
            }

            let result = match execute_llm_round(ExecuteLlmRoundParams {
                session,
                provider,
                tool_defs,
                messages: current_messages,
                session_id,
                cancel,
                sink: self.sink.as_ref(),
                bridge: self.bridge.as_ref(),
                skills: skills.clone(),
                security: security.clone(),
                effective_max_tokens,
                reasoning_effort: reasoning_effort.clone(),
                repo: self.repo.as_ref(),
                host: self.host.as_ref(),
                settings: self.settings.as_ref(),
                memory: self.memory.as_ref(),
                provider_type,
                provider_config_id,
                hook_provider,
                round: round_index,
                persist_snapshot: Some(persist_closure),
                clear_snapshot: Some(clear_closure),
                context_limit,
            })
            .await
            {
                Ok(r) => r,
                Err(e) => {
                    // 兜底：用户取消不应当作错误传播（do_llm_round 已处理大部分取消）
                    if cancel.is_cancelled() {
                        return Ok(ToolLoopOutcome {
                            end: ToolLoopEnd::Interrupted,
                            used_tools,
                        });
                    }
                    return Err(e);
                }
            };

            if result.ctx.is_none() {
                // 最终纯文本回复 / 用户取消的部分回复：先落库再结束循环
                if let Err(e) = self
                    .repo
                    .append_messages_if_alive(session_id, &[result.assistant_message])
                    .await
                {
                    eprintln!("[session_db] 写入最终回复失败: {}", e);
                }
                return Ok(ToolLoopOutcome {
                    end: ToolLoopEnd::FinalAnswer,
                    used_tools,
                });
            }

            // 本轮有 tool calls 且工具已执行（见 `execute_llm_round`）→ 计入「用过工具」
            used_tools = true;

            // 本轮消息已由 execute_llm_round / tool_executor 在执行途中增量直落，无需重复写
            current_messages.push(result.assistant_message);
            current_messages.extend(result.tool_result_messages);

            if result.paused {
                return Ok(ToolLoopOutcome {
                    end: ToolLoopEnd::Interrupted,
                    used_tools,
                }); // 被暂停
            }
        }

        Ok(ToolLoopOutcome {
            end: ToolLoopEnd::RoundsExhausted,
            used_tools,
        })
    }

    // ==================== Snapshot 管理 ====================

    pub fn get_run_snapshot(&self, session_id: &str) -> Option<RunSnapshot> {
        self.run_snapshots.lock().unwrap().get(session_id).cloned()
    }

    pub fn clear_run_snapshot(&self, session_id: &str) {
        self.run_snapshots.lock().unwrap().remove(session_id);
    }

    /// 将 run 快照保存到内存 Map
    pub fn persist_snapshot(&self, session_id: &str, run: &Run) {
        let snap = run_to_snapshot(run);
        if let Ok(mut map) = self.run_snapshots.lock() {
            map.insert(session_id.to_string(), snap);
        }
    }

    /// 清除 run 快照
    pub fn clear_snapshot(&self, session_id: &str) {
        self.run_snapshots.lock().unwrap().remove(session_id);
    }

    // ==================== 生命周期 ====================

    /// 取消当前请求
    pub fn cancel(&self, session_id: &str) {
        self.run_snapshots.lock().unwrap().remove(session_id);
        clear_tool_call_history(session_id);
        if let Some(token) = self.active_cancels.lock().unwrap().get(session_id) {
            token.cancel();
        }
    }

    // ==================== 上下文压缩（旁路能力）====================

    /// 占一次压缩（同一会话同时只跑一次）。
    ///
    /// 并发两次压缩的后果不是白跑：两份 summary 会各自落库，历史互相踩 —— 第二次的
    /// `compress_slice` 已经看不到第一次的替换结果。桌面 token 环与手机接口层都先各拦一次，
    /// 这里是权威兜底。
    ///
    /// 返回的 [`CompressSlot`] Drop 时释放占位；`token()` 交给 `compress::compress`，
    /// 用户取消时由 [`Self::cancel_compress`] 置位 —— provider 的 `select!` 会立即返回。
    pub fn begin_compress(&self, session_id: &str) -> Result<CompressSlot<'_>, String> {
        let mut cancels = self.compress_cancels.lock().unwrap();
        if cancels.contains_key(session_id) {
            return Err(MSG_COMPRESS_BUSY.to_string());
        }
        let token = CancellationToken::new();
        cancels.insert(session_id.to_string(), token.clone());
        Ok(CompressSlot {
            cancels: &self.compress_cancels,
            session_id: session_id.to_string(),
            token,
        })
    }

    /// 取消正在跑的压缩；没有则 no-op。返回是否命中（前端据此决定要不要提示「已取消」）。
    ///
    /// 只置位、不摘表：摘表交给 [`CompressSlot`] 的 Drop —— 否则「取消后才到达的压缩」
    /// 会看到一个已被清掉的表项，自己重新占位成功。
    pub fn cancel_compress(&self, session_id: &str) -> bool {
        let cancels = self.compress_cancels.lock().unwrap();
        match cancels.get(session_id) {
            Some(token) => {
                token.cancel();
                true
            }
            None => false,
        }
    }

    /// 销毁引擎
    pub fn dispose(&self) {
        for token in self.active_cancels.lock().unwrap().values() {
            token.cancel();
        }
        self.active_cancels.lock().unwrap().clear();
        // 压缩同理：**先置位再清表**（顺序反了就再也拿不到 token，压缩会带着孤儿令牌跑完）
        for token in self.compress_cancels.lock().unwrap().values() {
            token.cancel();
        }
        self.compress_cancels.lock().unwrap().clear();
        // 停止点标记也不跨生命周期：销毁后没有「上一轮」可言
        if let Ok(mut set) = self.stop_points.lock() {
            set.clear();
        }
        clear_all_tool_call_histories();
        // 后台服务不跨生命周期存活：引擎销毁即收掉（GUI 退出另有 `RunEvent::Exit` 兜底，CLI 另有收尾）。
        crate::agent::native_tools::kill_all_services();
        // 用户终端同理（它们属于界面会话，引擎销毁 = 这一侧的生命周期结束）。
        crate::agent::native_tools::kill_all_shells();
    }
}

#[cfg(test)]
mod tests;
