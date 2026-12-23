//! 引擎事件 → UI 状态的唯一解释点（`impl UiState` 的事件处理段）：事件语义只在这里解释一次
//! （如「同一次工具调用两帧开始事件按 id 去重」「助手正文先增量、最后整体替换」
//! 「工具结束时**原地**把那一行从『运行中』翻成『成功 / 失败』」）。

use super::*;

impl UiState {
    // ==================== 事件 ====================

    pub(crate) fn apply(&mut self, ev: UiEvent) {
        self.dirty = true;
        // ⚠️ 「行缓存失效」与「选区作废」是**两件事**：
        // * 失效由**各内容写入点**自己推进版本号（`TranscriptState::{push,insert_at,prepend,clear}`
        //   与下面几个原地改写处）—— 按键路径（提交 / `/copy` 回显 / `/find` 高亮）不走本函数，
        //   以前靠本函数兜底，结果那些行永远不上屏；
        // * 选区只在**渲染内容真的变了**时作废。`Usage` / 上下文占用这类纯计数事件每帧都来，
        //   一律清选区会让「回合进行中拖选复制」永远失败（拖选是 TUI 里唯一能选中正文的手段）。
        let rev = self.transcript.rev;
        // 项目 A：只有 `Retrying` 点亮横幅 —— **任何其它**事件都说明这次重试已经过去了（对齐桌面端
        // `event-handler.ts`：连 `Usage` 这种纯计数帧也算「过了」）。放在入口而不是各分支：
        // 清空口径只写一次，新事件不需要记得清它。
        if !matches!(ev, UiEvent::Retrying { .. }) {
            self.retrying = None;
        }
        match ev {
            UiEvent::TextDelta { message_id, delta } => self.append_assistant(&message_id, &delta),
            UiEvent::AssistantContent {
                message_id,
                content,
            } => self.set_assistant(&message_id, &content),
            // 思考过程：与正文**各记各的账**（按 `messageId`），W1 只攒不画
            UiEvent::ReasoningDelta {
                message_id,
                delta,
            } => self.append_thinking(&message_id, &delta),
            UiEvent::ReasoningContent {
                message_id,
                content,
            } => self.set_thinking(&message_id, &content),
            UiEvent::ToolStart { id, name, detail } => {
                // 参数已经生成完、工具真的开跑 —— 「正在写入」该收了
                self.tool_progress = None;
                // 同一次调用的第二帧：只去重，不写任何内容
                if id.is_empty() || self.transcript.started_tools.insert(id) {
                    self.transcript.tool_tail.clear();
                    self.push(OutLine::with_detail(LineKind::Tool, name, detail));
                }
            }
            // 模型正在累积参数（还没有内容，只有字数）：footer 一行提示
            UiEvent::ToolProgress { name, chars } => {
                self.tool_progress = Some(ToolProgress { name, chars });
            }
            // 重试（不是失败）：不写 `Status`、不推 Error 行，只留一个横幅
            UiEvent::Retrying {
                attempt,
                max,
                delay_ms,
                error,
            } => {
                let now = virlen_core::telemetry::now_ms();
                self.retrying = Some(RetryState {
                    attempt,
                    max,
                    deadline_ms: now.saturating_add(i64::try_from(delay_ms).unwrap_or(i64::MAX)),
                    error,
                });
            }
            UiEvent::ToolOutput { chunk } => {
                let tail = &mut self.transcript.tool_tail;
                tail.push_str(&sanitize(&chunk));
                let len = tail.chars().count();
                if len > TOOL_TAIL_MAX {
                    // 超限只裁头部，且**不重建整串**（旧实现 `chars().rev().take().collect::<Vec<_>>()`
                    // 每个 chunk 都分配两份新串：流式高频输出下是持续的分配抖动）。
                    // `char_indices` 找切点 → `drain` 原地移位，中文字符边界安全。
                    if let Some((byte, _)) = tail.char_indices().nth(len - TOOL_TAIL_MAX) {
                        tail.drain(..byte);
                    }
                }
                // 实时输出尾巴是渲染内容的一部分（`tool_block::tail`）：不推进版本号，
                // 新输出就得等下一个内容事件才看得到
                self.transcript.touch();
            }
            UiEvent::ToolDone {
                ok,
                chars,
                preview,
                body,
                ui,
                ms,
            } => {
                self.transcript.tool_tail.clear();
                self.tool_progress = None;
                // 差异块只在这里解一次（`edit_file` 的 `uiData.edits`）；统计写回**工具行**的
                // `detail`（也就是 `✓ edit_file  src/foo.rs  3 处 · +18/-6` 那一段）
                let blocks = crate::diff::parse_edit_ui_data(ui.as_ref());
                let suffix = crate::diff::summary_suffix(ui.as_ref(), &blocks);
                self.finish_tool_row(ok, &suffix);
                // 结果摘要行：`⎿ 预览 · ok · 1.2k 字符 · 4.2s`（渲染层按 `⎿` 前缀 + 暗色处理）
                let line = OutLine::with_detail(
                    LineKind::ToolOutput,
                    preview,
                    {
                        let mut d = format!(
                            "{} · {} 字符",
                            if ok { "ok" } else { "failed" },
                            count(chars as u64)
                        );
                        // 耗时只记「结束那一次」：运行中每帧改 detail 会 `touch()` 整段行缓存，
                        // 把 T9 的「纯滚动帧 0.49ms」打回去
                        if let Some(ms) = ms {
                            d.push_str(" · ");
                            d.push_str(&elapsed_text(ms));
                        }
                        d
                    },
                );
                // 全文与差异块都挂在同一行上（摘要行不变）；`with_body` 自己清洗 + 截断
                self.push(line.with_body(body).with_blocks(blocks));
            }
            UiEvent::Usage { total } => {
                self.status.tokens = Some(total);
            }
            UiEvent::ContextUsage { tokens } => {
                self.status.context_tokens = tokens;
            }
            UiEvent::Compressing(on) => {
                self.compressing = on;
                if on {
                    // 压缩会换掉整段上下文，那之后的参数累积已经没有意义
                    self.tool_progress = None;
                }
            }
            UiEvent::DefaultCompressMode(m) => {
                self.overlays.default_compress_mode = Some(m);
            }
            UiEvent::ContextWindowTokens(w) => {
                self.status.context_window_tokens = w;
            }
            UiEvent::Interaction {
                request_id,
                kind,
                data,
            } => {
                let it = Interaction::new(request_id, kind, data);
                // 注意力提示（PJ）：标题 + 铃声。授权是安全闸门，比普通选择多响一声
                let confirm = it.is_confirm();
                match self.overlays.interaction {
                    None => self.overlays.interaction = Some(it),
                    Some(_) => self.overlays.queue.push_back(it),
                };
                self.show_title(if confirm {
                    "⚠ virlen · 等待授权"
                } else {
                    "⚠ virlen · 等待回答"
                });
                self.ring(if confirm { 2 } else { 1 });
            }
            UiEvent::InteractionAutoAnswered { request_id } => {
                // AI 自动回应（倒计时到点，引擎已自行结算）：收掉对应的待答面板，
                // 否则它会一直占着输入位（用户的回答已无处可送）。
                // 当前面板被收掉时把队列下一个顶上来（与手动应答同一条路径）。
                if self
                    .overlays
                    .interaction
                    .as_ref()
                    .is_some_and(|i| i.request_id == request_id)
                {
                    self.overlays.interaction = self.overlays.queue.pop_front();
                } else {
                    self.overlays.queue.retain(|i| i.request_id != request_id);
                }
                self.push(OutLine::new(
                    LineKind::Notice,
                    "AI 已自动应答（倒计时到点）".to_string(),
                ));
            }
            UiEvent::Notice(t) => self.push(OutLine::new(LineKind::Notice, t)),
            UiEvent::Error(t) => self.push(OutLine::new(LineKind::Error, t)),
            UiEvent::RunFinished {
                ok,
                error,
                elapsed_ms,
            } => {
                self.running = false;
                self.turn_started_ms = None;
                self.tool_progress = None;
                // 回合已结束，没有「待确认取消」这回事了（否则下一回合的第一次 Esc 会被当成第二次）
                self.interrupt_armed_ms = None;
                self.transcript.tool_tail.clear();
                if let Some(e) = error {
                    self.push(OutLine::new(LineKind::Error, e));
                }
                self.push(OutLine::new(
                    LineKind::Notice,
                    format!(
                        "{} · 用时 {:.1}s",
                        if ok { "✓ 完成" } else { "✗ 失败" },
                        elapsed_ms as f64 / 1000.0
                    ),
                ));
                // 注意力提示（PJ）：标题写结果 + 响一声（“切到别的窗口也知道跑完了”）
                self.ring(1);
                self.show_title(format!(
                    "{} virlen · {} ({:.1}s)",
                    if ok { "✔" } else { "✗" },
                    if ok { "完成" } else { "失败" },
                    elapsed_ms as f64 / 1000.0
                ));
            }
            UiEvent::SessionChanged {
                session_id,
                title,
                model,
                workspace,
                messages,
            } => {
                self.status.session_id = session_id;
                self.status.title = title;
                self.status.model = model;
                self.status.workspace = workspace;
                self.status.messages = messages;
                // 标题底座（PJ）：没有更具体的状态标题时才覆盖 —— 否则会把刚写的「✓ 完成」顶掉
                if self.pending_title.is_none() {
                    let base = self.base_title();
                    self.show_title(base);
                }
            }
            UiEvent::SessionChoices(choices) => {
                if choices.is_empty() {
                    // 空清单不能弹一个空白面板（用户只能 Esc）：直接说清楚为什么
                    self.push(OutLine::new(
                        LineKind::Notice,
                        "库里还没有其它会话（发一句话就会创建；/new 可直接新建）",
                    ));
                } else {
                    self.open_session_picker(choices);
                }
            }
            // 切会话：transcript 整块换新会话的历史窗口（行已经是真消息的 kind，不再压暗）
            UiEvent::SessionOpened { history, has_more } => {
                self.reset_transcript(history);
                self.viewport.history_more = has_more;
                self.viewport.history_loading = false;
                self.viewport.history_wanted = false;
            }
            // 上滑回补的一页更早历史：插到**顶部**（`scroll` 是距底部的行数 → 视口自然不动）
            UiEvent::HistoryPrepended { lines, more } => {
                self.viewport.history_loading = false;
                // 空一页（到底了 / 读失败）：把开关关掉，不能变成「一直请求、一直空页」
                self.viewport.history_more = more && !lines.is_empty();
                self.prepend_transcript(lines);
            }
            // `/model` 的候选：空清单不弹空面板（用户只能 Esc），直接说清楚为什么
            UiEvent::ModelChoices { groups, current } => {
                self.open_model_picker(groups, &current);
            }
            // Agent 候选（`/agent` 不带参数）：面板由状态机开，候选由 `app` 读配置下发
            UiEvent::AgentChoices(choices) => {
                self.open_agent_picker(choices);
            }
            // 推理强度：三个值一起进（输入块显示生效值，面板列出档位）
            UiEvent::ReasoningEffort {
                current,
                default,
                levels,
            } => {
                self.overlays.effort = Effort::new(current, default, levels);
            }
            // 侧边栏的会话清单（与 `/sessions` 的面板是两条路：那个会弹面板，这个不弹）
            UiEvent::SessionList(choices) => {
                self.overlays.sessions = choices;
            }
            // 文件索引：`@` 补全的候选集（扫描失败时是空表 → `@` 不弹浮层，不影响其他功能）
            UiEvent::FileIndex(files) => {
                self.editor.files = files;
            }
            // `/settings` 的配置快照：面板由状态机开（读库是 I/O，`app` 负责）
            UiEvent::Settings { values, focus } => {
                self.open_settings_picker(values, focus.as_deref());
            }
            // 主题表（内置 + 外置 palette）：只存名字，开面板时再用。
            // 刚切完主题时 `app` 会重推一次：面板开着就关掉（候选里的「（当前）」已经是旧的了）
            UiEvent::Themes { names, current } => {
                self.overlays.theme_names = names;
                self.overlays.theme_current = current;
                if self
                    .overlays
                    .picker
                    .as_ref()
                    .is_some_and(|p| p.purpose == PickerPurpose::Theme)
                {
                    self.overlays.picker = None;
                }
                // 行里带着颜色（`rows::build` 取 `theme()`），换主题就是「已画好的行全过期」
                self.transcript.touch();
            }
            // 复制结果（IO 完成方回灌）：显式在 footer 还是在消息区，由排队时的 `CopyReport` 决定
            UiEvent::CopyResult {
                chars,
                total,
                outcome,
                report,
            } => self.apply_copy_result(chars, total, outcome, report),
            UiEvent::Shutdown => {
                self.should_quit = true;
            }
        }
        // 渲染内容真的变了 → 屏幕坐标上的选区就指错地方了
        if self.transcript.rev != rev {
            self.viewport.sel = None;
        }
        // 搜索开着时 Agent 还在输出：命中位置**按内容重算**（不按屏幕坐标缓存）
        if self.transcript.find.active() {
            self.find_refresh();
        }
    }

    /// 正文增量：接着**这条消息**的块写；该消息还没有块就新起一块
    fn append_assistant(&mut self, msg_id: &str, delta: &str) {
        if delta.is_empty() {
            return;
        }
        let Some(idx) = self.assistant_idx(msg_id, true) else {
            return;
        };
        // 用 take/放回避免每次增量都 clone 一整块正文（长回复下是 O(n²)）
        let mut text = std::mem::take(&mut self.transcript.lines[idx].text);
        text.push_str(delta);
        self.transcript.lines[idx].text = sanitize(&text);
        self.transcript.touch();
    }

    /// 全量内容：**整块替换这条消息的块**（收尾帧用它纠正增量偏差）
    fn set_assistant(&mut self, msg_id: &str, content: &str) {
        let clean = sanitize(content);
        if let Some(idx) = self.assistant_idx(msg_id, false) {
            self.transcript.lines[idx].text = clean;
            self.transcript.touch();
            return;
        }
        if clean.is_empty() {
            return;
        }
        // 该消息还没有块（只有收尾帧、没收到过增量）→ 新起一块并记账
        self.push(OutLine::new(LineKind::Assistant, clean));
        if !msg_id.is_empty() {
            self.transcript.assistant_blocks
                .insert(msg_id.to_string(), self.transcript.lines.len() - 1);
        }
    }

    /// 让「这条消息的块」在 `transcript` 里就位：有就返回下标，没有就（可选）新起一块。
    ///
    /// 事件里没带 `messageId` 时（异常/老路径）退化成「追加到最后一个助手块」——
    /// 这正是旧行为，保留它只是为了不把正文弄丢。
    fn assistant_idx(&mut self, msg_id: &str, create: bool) -> Option<usize> {
        if !msg_id.is_empty() {
            if let Some(&i) = self.transcript.assistant_blocks.get(msg_id) {
                if i < self.transcript.lines.len() {
                    return Some(i);
                }
            }
            if !create {
                return None;
            }
            self.push(OutLine::new(LineKind::Assistant, String::new()));
            let i = self.transcript.lines.len() - 1;
            self.transcript.assistant_blocks.insert(msg_id.to_string(), i);
            return Some(i);
        }
        if let Some(i) = self
            .transcript
            .lines
            .iter()
            .rposition(|l| l.kind == LineKind::Assistant)
        {
            return Some(i);
        }
        if !create {
            return None;
        }
        self.push(OutLine::new(LineKind::Assistant, String::new()));
        Some(self.transcript.lines.len() - 1)
    }

    /// 工具结束：把**最后一个还在运行中**的工具行原地翻成成功 / 失败（`suffix` 追加到它的附注后）
    ///
    /// 事件里没有 tool_call id（引擎的 `tool_result_created` 只带结果），所以按「最后一行运行中的
    /// 工具行」定位 —— 引擎的工具调用是串行的，这个近似与事实一致；真的并行时最坏也只是图标翻错一行，
    /// 不会丢内容（结果摘要行始终独立追加）。
    fn finish_tool_row(&mut self, ok: bool, suffix: &str) {
        if let Some(i) = self
            .transcript
            .lines
            .iter()
            .rposition(|l| l.kind == LineKind::Tool)
        {
            let line = &mut self.transcript.lines[i];
            line.kind = if ok {
                LineKind::ToolOk
            } else {
                LineKind::ToolFail
            };
            // 差异统计写在**调用行**上（`✓ edit_file  src/foo.rs  3 处 · +18/-6`）：
            // 结果行已经够长（预览 + 状态 + 字数），再挂一串数字就挤成两行了。
            if !suffix.is_empty() {
                if !line.detail.is_empty() {
                    line.detail.push_str("  ");
                }
                line.detail.push_str(suffix);
            }
            self.transcript.touch();
        }
    }
}
