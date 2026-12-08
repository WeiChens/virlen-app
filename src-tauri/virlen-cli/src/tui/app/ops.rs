//! 业务执行：一次「命令 / 面板选择」真正要干的活（压缩 / 切会话 / 切模型 / 改设置 / 读清单）。
//!
//! 为什么与 `mod.rs` 分开：`mod.rs` 是**线程编排**（主循环、通道、回合生死），这里的每个方法
//! 都是「收到一个已定型的选择 → 改运行时状态 → 把结果回推给状态机」。产品侧加命令（`/rename`
//! `/export` `/delete`）时只往这里加方法，不必碰主循环。
//!
//! ⚠️ 本文件不画界面、也不碰状态机：只经 `self.evt` 下发 `UiEvent`。分层由
//! `tui/tests.rs::app_layers_do_not_leak` 的源码扫描钉死（出现渲染库路径或状态机类型名即失败）。

use super::*;
use crate::session_rt::{delete_session, export_session, rename_session, ExportFormat};
use crate::tui::commands::ExportArg;
use virlen_core::agent::workspace::{normalize_workspace, switch_session_workspace};

impl Chat {
    /// 切换配色主题（`/theme <名称>` 与主题面板里的选中同一条）
    ///
    /// 主题是**进程级**开关（不落库）：`theme.rs` 是唯一源，这里只负责换、回显、重推候选。
    /// 切换后必须让状态机重推一次（`UiEvent::Themes` 会置 dirty）—— 否则要等到下一次
    /// 内容变化才会重画，用户会以为「没换」。
    pub(super) fn set_theme_to(&self, name: &str) {
        match theme::set_theme(name) {
            Ok(canonical) => {
                self.push_themes();
                self.note(format!("→ 主题: {}", canonical));
            }
            Err(e) => self.error(e),
        }
    }

    /// `/agent` 不带参数：把 Agent 候选推给状态机（面板由它开）
    ///
    /// 候选直接来自 `app_settings.agents`（与 `virlen-cli agent list`、桌面端编辑器同一份）——
    /// 不另存一份注册表，否则「命令行能切到的」与「界面上能切到的」会分叉。
    pub(super) fn agent_choices(&self) {
        let current = self.rt.session.agent_id.clone();
        let choices: Vec<AgentChoice> = agents_from_settings(&self.rt.settings)
            .into_iter()
            .map(|a| {
                let is_current = current.as_deref() == Some(a.id.as_str());
                let summary = a.summary();
                AgentChoice {
                    id: a.id,
                    label: if is_current {
                        format!("{}（当前）", summary)
                    } else {
                        summary
                    },
                    current: is_current,
                }
            })
            .collect();
        let _ = self.evt.send(UiEvent::AgentChoices(choices));
    }

    /// 切 Agent（`/agent <id>` 与面板选中同一条链）
    ///
    /// 忙闸与切模型 / 切会话同一个理由：工具表与系统提示词在回合中途换掉，模型看到的
    /// 两个半场不一致（前半场有那个工具、后半场没了）。
    pub(super) async fn switch_agent_to(&mut self, id: &str) {
        if self.running || self.compressing {
            self.error("忙时不能切 Agent（等当前操作结束）");
            return;
        }
        match switch_agent(&mut self.rt, id).await {
            Ok(msg) => {
                self.note(msg);
                // `/status` 里的 Agent / 工具数都变了（头部的模型与目录没变）
                self.push_session(self.rt.messages_total);
            }
            Err(e) => self.error(e),
        }
    }

    /// 工作目录：`/cd`（查看）/ `/cd <目录>`（改当前会话）/ `/cd -n <目录>`（只给下一条新建会话）
    ///
    /// 「改当前会话」在 core 里落库（`agent::workspace`），这里只负责**重建运行时装配**：
    /// 安全策略的可写根、系统提示词的环境段与项目规则、`@` 文件索引 —— 少做任何一项都是静默错误
    /// （模型按旧项目约定 / 旧目录读文件）。
    pub(super) async fn set_workspace(&mut self, raw: &str, next_session: bool) {
        // 相对路径按**当前会话的目录**解析（`/cd ..` 是上一级，不是进程 cwd 的上一级）
        let base = std::path::PathBuf::from(&self.rt.resources.workspace);

        if next_session {
            if raw.trim().is_empty() {
                self.error("用法: /cd -n <目录>（只给下一条 /new 用）");
                return;
            }
            match normalize_workspace(raw, &base) {
                Ok(dir) => {
                    self.rt.pending_workspace = Some(dir.clone());
                    self.note(format!("下一条新建会话将使用目录: {}", dir));
                }
                Err(e) => self.error(e),
            }
            return;
        }

        if raw.trim().is_empty() {
            let mut msg = format!("当前工作目录: {}", self.rt.resources.workspace);
            if let Some(p) = self.rt.pending_workspace.as_deref() {
                msg.push_str(&format!("\n下一条新建会话: {}", p));
            }
            self.note(msg);
            return;
        }

        if self.running || self.compressing {
            self.error("忙时不能切工作目录（等当前操作结束）");
            return;
        }
        let agent = current_agent(&self.rt);
        // 还没落过库的新会话（首次提交前）：只改内存 —— 往库里插一行空会话，
        // 用户会在侧栏看到一条「未命名」；它会在首次提交时随引擎的 upsert 一起写进去。
        let persisted = match self.rt.db.repo.get_session(&self.rt.session.id).await {
            Ok(s) => s.is_some(),
            Err(e) => {
                self.error(format!("读取会话失败: {}", e));
                return;
            }
        };
        let repo: &dyn virlen_core::session_db::SessionRepo = if persisted {
            self.rt.db.repo.as_ref()
        } else {
            &virlen_core::session_db::NoopSessionRepo
        };
        let outcome = switch_session_workspace(repo, &mut self.rt.session, raw, &base).await;
        match outcome {
            Ok(sw) if !sw.changed() => self.note(format!("已在该目录: {}", sw.to)),
            Ok(sw) => {
                // 三处内存装配必须一起换（工作目录同时决定工具 cwd / 沙盒写根 / 提示词 / 文件索引）
                self.rt.resources.workspace = sw.to.clone();
                self.rt.resources.security.workspace = sw.to.clone();
                // 记录里现在有真目录了（启动时「目录是推出来的」那条提示不该再出现）
                self.rt.workspace_inferred = false;
                // 提示词整份重建：环境段 + 新目录的项目规则（只改那一行会按旧项目约定干活）
                self.rt.resources.rebuild_system_prompt(agent.as_ref());
                self.push_session(self.rt.messages_total);
                self.rescan_files();
                self.note(format!(
                    "工作目录已切换: {}（安全策略与系统提示词已重建，文件索引重扫中）",
                    sw.to
                ));
            }
            Err(e) => self.error(e),
        }
    }

    /// 刷新「当前上下文占用」（读数尾窗；口径在 core `compress::context_tokens`）
    ///
    /// 为什么读库而不是用事件里的 usage：引擎是「先落库再 emit」，所以回合结束时库里
    /// 已经有带 `usage` 的助手消息 —— 与桌面端 token 环是同一个口径。
    pub(super) async fn refresh_context(&mut self) {
        let tokens = current_context_tokens(&self.rt).await;
        self.context_tokens = tokens;
        let _ = self.evt.send(UiEvent::ContextUsage { tokens });
    }

    /// 压缩上下文（方式已选定）。
    ///
    /// 为什么直接 `await`（不 spawn）：压缩是「一次性、无中间事件」的操作，
    /// 主循环等它即可 —— TUI 线程是独立的，照样在画 spinner 与「正在压缩」提示；
    /// 期间的按键会排在通道里，压缩结束后按原语义处理（输入已被状态机拦住）。
    ///
    /// ⚠️ 但「停止」不能也等：主循环此时收不到 `act_rx`，所以取消走的是**共用令牌**
    /// （[`CompressCancel`]，TUI 线程直接置位）—— 与桌面端可取消压缩同语义（§11.84），
    /// 取消就**什么都不写库**（core 在落库之前返回，上下文一字未改）。
    pub(super) async fn compress(&mut self, mode: CompressMode) {
        if self.running || self.compressing {
            self.error("正在运行或压缩中，请稍候");
            return;
        }
        self.compressing = true;
        // 每轮换新令牌：上一轮取消过，不能把这一轮也预先判成已取消
        self.compress_cancel.reset();
        let token = self.compress_cancel.token();
        let _ = self.evt.send(UiEvent::Compressing(true));
        self.note(format!(
            "正在压缩上下文（{}）…（AI 摘要需一次模型调用，请稍候；Esc / Ctrl+C 可取消）",
            mode.label()
        ));
        let result = compress_session(&mut self.rt, mode, &token).await;
        let cancelled = token.is_cancelled();
        self.compressing = false;
        let _ = self.evt.send(UiEvent::Compressing(false));
        match result {
            // 取消：**不是失败**（上下文一字未改），不弹错误条
            _ if cancelled => {
                self.note("（已取消压缩：上下文没有改动）");
                self.refresh_context().await;
            }
            Ok(report) => {
                // 消息条数变了（多了一条 summary）→ 同步状态行
                self.rt.messages_total = report.message_count;
                self.push_session(report.message_count);
                self.context_tokens = Some(report.after);
                let _ = self.evt.send(UiEvent::ContextUsage {
                    tokens: Some(report.after),
                });
                let window = agent_compress::window_tokens_from_settings(&self.rt.settings);
                self.note(report_line(&report, window));
            }
            // 被闸拦下（上下文充裕 / 没有用量数据）：**提示**而不是报错
            Err(CompressError::Skipped(m)) => {
                self.note(m);
                self.refresh_context().await;
            }
            Err(e @ CompressError::Failed(_)) => {
                self.error(format!("压缩失败: {}", e.message()));
                self.refresh_context().await;
            }
        }
    }

    /// 把 `app_settings` 的当前快照推给 UI（状态机据此开设置面板）
    ///
    /// 为什么**读库**而不是用 `rt.settings`：桌面端可能刚改过配置 —— 面板要显示的是「现在库里是什么」
    /// （用户正是在排查「为什么桌面端改了 CLI 没变」）。读失败才退回内存快照。
    pub(super) async fn push_settings(&mut self, focus: Option<&str>) {
        match self.rt.db.settings.get_all().await {
            Ok(values) => {
                // 内存快照同步：状态行 / 压缩闸 / `/status` 都读它
                self.rt.settings = values.clone();
                let _ = self.evt.send(UiEvent::Settings {
                    values,
                    focus: focus.map(str::to_string),
                });
            }
            Err(e) => self.error(format!("读取配置失败: {}（用的是本次启动时的快照）", e)),
        }
    }

    /// 设置写完后让 UI 侧读的那几份派生值跟上
    ///
    /// 只有两项需要：上下文窗口（状态行百分比 + 压缩闸）与默认压缩方式（`/compress` 面板的预选）。
    /// 其余项要么在 `save_setting` 里直接改了 `resources`，要么消费方每回合现读 `rt.settings`。
    pub(super) fn announce_setting(&self, key: &str) {
        match key {
            "contextWindowTokens" => {
                let window = agent_compress::window_tokens_from_settings(&self.rt.settings);
                let _ = self.evt.send(UiEvent::ContextWindowTokens(window));
            }
            "contextCompressMode" => {
                let mode = default_compress_mode(&self.rt.settings);
                if let Some(m) = mode {
                    let _ = self.evt.send(UiEvent::DefaultCompressMode(m));
                }
            }
            _ => {}
        }
    }

    /// 设置面板里选中了一个值：写库 → 回显 → 用新快照重开面板（停在刚改的那一项）
    ///
    /// 失败也要重开：否则面板关了、错误一闪而过，用户以为改成功了。
    pub(super) async fn set_setting_from_panel(&mut self, key: &str, value: serde_json::Value) {
        let Some(def) = setting_by_key(key) else {
            self.error(format!("未知设置项: {}", key));
            return;
        };
        match save_setting(&mut self.rt, def, value).await {
            Ok(msg) => {
                self.note(msg);
                self.announce_setting(def.key);
            }
            Err(e) => self.error(e),
        }
        self.push_settings(Some(def.key)).await;
    }

    /// 切模型（`/model <id>` 与面板选中共用）—— 校验 → 改内存 → 落库都在 `session_rt`
    pub(super) async fn switch_model_to(&mut self, provider_id: &str, model: &str) {
        // 与切会话同一道忙闸：本回合的 `send_options` 已经拍下旧模型，此时改会让人以为
        // 「这句是用新模型跑的」（实际不是）——不如直接拦住。
        if self.running || self.compressing {
            self.error("忙时不能切模型（等当前回合结束）");
            return;
        }
        // 先把结果取出来（而不是在 match 的 scrutinee 里 await）：
        // scrutinee 里的临时变量活到整个 match 结束，会让下面的 `self.*` 借不到。
        let outcome = switch_model(&mut self.rt, provider_id, model).await;
        match outcome {
            Ok(msg) => {
                // 模型换了 → 状态行要立刻跟上（`SessionChanged` 带回 model 字段）；
                // 跨越 Provider 时档位表也变了 → 输入块元信息行的强度跟着重发
                self.push_session(self.rt.messages_total);
                self.push_effort();
                self.note(msg);
            }
            // 校验不过（模型不在 Provider 的 models 里）→ 给出可选清单，不静默换
            Err(e) => self.error(e),
        }
    }

    /// 设置推理强度（输入块元信息行里点「强度」→ 面板选中）
    pub(super) async fn set_effort(&mut self, value: Option<String>) {
        if self.running || self.compressing {
            self.error("忙时不能切推理强度（等当前回合结束）");
            return;
        }
        let outcome = set_effort(&mut self.rt, value).await;
        match outcome {
            Ok(msg) => {
                self.push_effort();
                self.note(msg);
            }
            Err(e) => self.error(e),
        }
    }

    /// 把会话的推理强度（会话覆盖 / Provider 默认 / 档位）推给 UI
    ///
    /// 三份一起发：输入块显示生效值、面板要列出全部档位并标出当前那一档。
    pub(super) fn push_effort(&self) {
        let _ = self.evt.send(UiEvent::ReasoningEffort {
            current: self.rt.session.params.reasoning_effort.clone(),
            default: self.rt.resources.reasoning_effort.clone(),
            levels: self.rt.resources.reasoning_effort_levels.clone(),
        });
    }

    /// 侧边栏的会话清单（读库 → 下发）
    ///
    /// 与 `/sessions` 的面板**同一条**取数逻辑（[`Self::load_session_choices`]），
    /// 只是这里不弹面板：侧边栏是常驻的，弹面板反而打扰。
    ///
    /// **不截断**：侧边栏能滚（`view/sidebar.rs` 逐帧钳起点），库里有几百条就列几百条 ——
    /// 从前截到 60 条时，第 61 条以后的会话在界面上根本不存在（只能靠 `/sessions <id>` 猜）。
    pub(super) async fn refresh_sessions(&self) {
        match self.load_session_choices(None).await {
            Ok(choices) => {
                let _ = self.evt.send(UiEvent::SessionList(choices));
            }
            // 侧边栏是辅助区：读不到就保持上一份，不往消息区丢错误
            Err(e) => crate::tui::term::log(&format!("读取会话清单失败（侧边栏）: {e}")),
        }
    }

    /// 会话清单（面板与侧边栏共用一份取数与排序；`max = None` = 全部）
    async fn load_session_choices(&self, max: Option<usize>) -> Result<Vec<SessionChoice>, String> {
        let all = self
            .rt
            .db
            .repo
            .list_sessions()
            .await
            .map_err(|e| format!("读取会话失败: {}", e))?;
        let now = virlen_core::telemetry::now_ms();
        let take = max.unwrap_or(all.len()).min(all.len());
        Ok(all
            .iter()
            .take(take)
            .map(|s| SessionChoice {
                id: s.id.clone(),
                label: session_summary(
                    session_title(s),
                    &s.model_id,
                    s.updated_at,
                    now,
                    s.id == self.rt.session.id,
                ),
                title: session_title(s).to_string(),
                current: s.id == self.rt.session.id,
            })
            .collect())
    }

    /// 把「最近使用的会话」推给 UI（`/sessions` 不带参数）—— 面板由状态机开，这里只负责读库
    ///
    /// 读失败不静默：用户敲了命令却什么也没发生是最难排查的一类体验。
    ///
    /// **不截断**（与侧边栏同一口径）：面板能滚、能搜 —— 砍成 10 条的结果是「搜也搜不到库里
    /// 明明存在的那个会话」（搜索只搜已下发的候选）。
    pub(super) async fn session_choices(&self) {
        // 顺序 = 库给的 `updated_at` 降序（最近用过的在上）：面板初始高亮只认「当前」，
        // 但不改顺序 —— 用户扫的还是「最近用过的那几个」
        match self.load_session_choices(None).await {
            Ok(choices) => {
                let _ = self.evt.send(UiEvent::SessionChoices(choices));
            }
            Err(e) => self.error(e),
        }
    }

    /// 切到另一个会话：与 `/new` 同一条入口（`SessionRuntime::activate`），只是多了历史窗口。
    ///
    /// transcript **整块换成**新会话的历史窗口 —— 旧的属于上一个会话，留在屏幕上会读串。
    pub(super) async fn switch_session(&mut self, id: &str) {
        if self.running || self.compressing {
            self.error("忙时不能切会话（等当前操作结束）");
            return;
        }
        if id == self.rt.session.id {
            self.note("已经在这个会话里");
            return;
        }
        let outcome = self.rt.activate(Some(id)).await;
        match outcome {
            Ok(()) => {
                let history = history_lines(&self.rt.messages);
                let has_more = self.rt.history_more;
                let _ = self.evt.send(UiEvent::SessionOpened { history, has_more });
                self.push_session(self.rt.messages_total);
                let total = self.rt.messages_total;
                self.note(if has_more {
                    format!(
                        "已切换到会话: {}（共 {} 条消息，已加载最新一批；上滚加载更早的）",
                        session_title(&self.rt.session),
                        total
                    )
                } else {
                    format!(
                        "已切换到会话: {}（{} 条消息）",
                        session_title(&self.rt.session),
                        total
                    )
                });
                self.refresh_context().await;
                self.push_effort();
                self.refresh_sessions().await;
                // 工作目录变了 → 文件索引跟着重扫（`@` 补全不能还指向上一个工程）
                self.rescan_files();
            }
            Err(e) => self.error(format!("切换会话失败: {}", e)),
        }
    }

    /// 向上回补一页更早的历史（`Action::LoadOlderHistory`）
    ///
    /// 失败也要回一条 `HistoryPrepended`（空行 + `more = false`）：否则状态机永远停在
    /// 「加载中」，之后再滑到顶也不会再请求 —— 而用户看到的只是「上滚没反应」。
    pub(super) async fn load_older_history(&mut self) {
        match self.rt.load_older_history().await {
            Ok(msgs) => {
                let lines = history_lines(&msgs);
                let _ = self.evt.send(UiEvent::HistoryPrepended {
                    lines,
                    more: self.rt.history_more,
                });
            }
            Err(e) => {
                let _ = self.evt.send(UiEvent::HistoryPrepended {
                    lines: Vec::new(),
                    more: false,
                });
                self.error(e);
            }
        }
    }

    // ==================== 会话管理（产品 PK） ====================

    /// 会话改名（`/rename <新标题>`）：写库 → header / 侧边栏跟上
    ///
    /// 忙闸：标题会在新会话首回合时由 `/status` / AI 标题链读到，中途改容易让人以为改的不是当前会话。
    pub(super) async fn rename_current_session(&mut self, title: &str) {
        if self.running || self.compressing {
            self.error("忙时不能改会话标题（等当前回合结束）");
            return;
        }
        match rename_session(&mut self.rt, title).await {
            Ok(msg) => {
                self.push_session(self.rt.messages_total);
                self.refresh_sessions().await;
                self.note(msg);
            }
            Err(e) => self.error(e),
        }
    }

    /// 导出当前会话（`/export [md|json] [路径]`）
    ///
    /// **不走忙闸**：只读库与写文件，不改变任何运行状态（回合中导出一份当前进度是正当需求）。
    pub(super) async fn export_current_session(&mut self, arg: ExportArg) {
        let (format, path) = match arg {
            ExportArg::Default => (ExportFormat::Markdown, None),
            ExportArg::Format(f) => (f, None),
            ExportArg::Path { format, path } => (format, Some(path)),
        };
        match export_session(&self.rt, format, path.as_deref()).await {
            Ok(msg) => self.note(msg),
            Err(e) => self.error(e),
        }
    }

    /// 删除当前会话（`/delete` 确认后）→ 回首页
    ///
    /// 删除成功但新建失败时不回滚（消息已经删了），只把错误说清楚——让用户自己 `/new`。
    pub(super) async fn delete_current_session(&mut self) {
        if self.running || self.compressing {
            self.error("忙时不能删除会话（等当前回合结束）");
            return;
        }
        if let Err(e) = delete_session(&self.rt, &self.rt.session.id).await {
            self.error(e);
            return;
        }
        match self.rt.activate(None).await {
            Ok(()) => {
                let _ = self.evt.send(UiEvent::SessionOpened {
                    history: Vec::new(),
                    has_more: false,
                });
                self.announce("会话已删除");
                self.refresh_context().await;
                self.push_effort();
                self.refresh_sessions().await;
            }
            Err(e) => self.error(format!("会话已删除，但新建会话失败: {}", e)),
        }
    }
}
