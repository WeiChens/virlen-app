//! 引擎事件 → UI 状态的唯一解释点（`impl UiState` 的事件处理段）：事件语义只在这里解释一次
//! （如「同一次工具调用两帧开始事件按 id 去重」「助手正文先增量、最后整体替换」
//! 「工具结束时**原地**把那一行从『运行中』翻成『成功 / 失败』」）。

use super::*;

impl UiState {
    // ==================== 事件 ====================

    pub(crate) fn apply(&mut self, ev: UiEvent) {
        self.dirty = true;
        // 内容（或与内容有关的提示行）变了 → 行缓存失效。放在事件入口这一处：
        // 所有写入路径（正文增量 / 原地改工具行 / 前插历史）都从这里进
        self.touch();
        match ev {
            UiEvent::TextDelta { message_id, delta } => self.append_assistant(&message_id, &delta),
            UiEvent::AssistantContent {
                message_id,
                content,
            } => self.set_assistant(&message_id, &content),
            UiEvent::ToolStart { id, name, detail } => {
                if !id.is_empty() && !self.started_tools.insert(id) {
                    return; // 同一次调用的第二帧
                }
                self.tool_tail.clear();
                self.push(OutLine::with_detail(LineKind::Tool, name, detail));
            }
            UiEvent::ToolOutput { chunk } => {
                self.tool_tail.push_str(&sanitize(&chunk));
                if self.tool_tail.chars().count() > TOOL_TAIL_MAX {
                    let keep: String = self
                        .tool_tail
                        .chars()
                        .rev()
                        .take(TOOL_TAIL_MAX)
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .collect();
                    self.tool_tail = keep;
                }
            }
            UiEvent::ToolDone { ok, chars, preview } => {
                self.tool_tail.clear();
                self.finish_tool_row(ok);
                // 结果摘要行：`⎿ 预览 · ok · 1.2k 字符`（渲染层按 `⎿` 前缀 + 暗色处理）
                self.push(OutLine::with_detail(
                    LineKind::ToolOutput,
                    preview,
                    format!(
                        "{} · {} 字符",
                        if ok { "ok" } else { "failed" },
                        count(chars)
                    ),
                ));
            }
            UiEvent::Usage { total } => {
                self.status.tokens = Some(total);
            }
            UiEvent::ContextUsage { tokens } => {
                self.status.context_tokens = tokens;
            }
            UiEvent::Compressing(on) => {
                self.compressing = on;
            }
            UiEvent::DefaultCompressMode(m) => {
                self.default_compress_mode = Some(m);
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
                match self.interaction {
                    None => self.interaction = Some(it),
                    Some(_) => self.queue.push_back(it),
                }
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
                self.tool_tail.clear();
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
                self.history_more = has_more;
                self.history_loading = false;
                self.history_wanted = false;
            }
            // 上滑回补的一页更早历史：插到**顶部**（`scroll` 是距底部的行数 → 视口自然不动）
            UiEvent::HistoryPrepended { lines, more } => {
                self.history_loading = false;
                // 空一页（到底了 / 读失败）：把开关关掉，不能变成「一直请求、一直空页」
                self.history_more = more && !lines.is_empty();
                self.prepend_transcript(lines);
            }
            // `/model` 的候选：空清单不弹空面板（用户只能 Esc），直接说清楚为什么
            UiEvent::ModelChoices { groups, current } => {
                self.open_model_picker(groups, &current);
            }
            // 推理强度：三个值一起进（输入块显示生效值，面板列出档位）
            UiEvent::ReasoningEffort {
                current,
                default,
                levels,
            } => {
                self.effort = Effort::new(current, default, levels);
            }
            // 侧边栏的会话清单（与 `/sessions` 的面板是两条路：那个会弹面板，这个不弹）
            UiEvent::SessionList(choices) => {
                self.sessions = choices;
            }
            // 文件索引：`@` 补全的候选集（扫描失败时是空表 → `@` 不弹浮层，不影响其他功能）
            UiEvent::FileIndex(files) => {
                self.files = files;
            }
            // `/settings` 的配置快照：面板由状态机开（读库是 I/O，`app` 负责）
            UiEvent::Settings { values, focus } => {
                self.open_settings_picker(values, focus.as_deref());
            }
            UiEvent::Shutdown => {
                self.should_quit = true;
            }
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
        let mut text = std::mem::take(&mut self.transcript[idx].text);
        text.push_str(delta);
        self.transcript[idx].text = sanitize(&text);
    }

    /// 全量内容：**整块替换这条消息的块**（收尾帧用它纠正增量偏差）
    fn set_assistant(&mut self, msg_id: &str, content: &str) {
        let clean = sanitize(content);
        if let Some(idx) = self.assistant_idx(msg_id, false) {
            self.transcript[idx].text = clean;
            return;
        }
        if clean.is_empty() {
            return;
        }
        // 该消息还没有块（只有收尾帧、没收到过增量）→ 新起一块并记账
        self.push(OutLine::new(LineKind::Assistant, clean));
        if !msg_id.is_empty() {
            self.assistant_blocks
                .insert(msg_id.to_string(), self.transcript.len() - 1);
        }
    }

    /// 让「这条消息的块」在 `transcript` 里就位：有就返回下标，没有就（可选）新起一块。
    ///
    /// 事件里没带 `messageId` 时（异常/老路径）退化成「追加到最后一个助手块」——
    /// 这正是旧行为，保留它只是为了不把正文弄丢。
    fn assistant_idx(&mut self, msg_id: &str, create: bool) -> Option<usize> {
        if !msg_id.is_empty() {
            if let Some(&i) = self.assistant_blocks.get(msg_id) {
                if i < self.transcript.len() {
                    return Some(i);
                }
            }
            if !create {
                return None;
            }
            self.push(OutLine::new(LineKind::Assistant, String::new()));
            let i = self.transcript.len() - 1;
            self.assistant_blocks.insert(msg_id.to_string(), i);
            return Some(i);
        }
        if let Some(i) = self
            .transcript
            .iter()
            .rposition(|l| l.kind == LineKind::Assistant)
        {
            return Some(i);
        }
        if !create {
            return None;
        }
        self.push(OutLine::new(LineKind::Assistant, String::new()));
        Some(self.transcript.len() - 1)
    }

    /// 工具结束：把**最后一个还在运行中**的工具行原地翻成成功 / 失败。
    ///
    /// 事件里没有 tool_call id（引擎的 `tool_result_created` 只带结果），所以按「最后一行运行中的
    /// 工具行」定位 —— 引擎的工具调用是串行的，这个近似与事实一致；真的并行时最坏也只是图标翻错一行，
    /// 不会丢内容（结果摘要行始终独立追加）。
    fn finish_tool_row(&mut self, ok: bool) {
        if let Some(i) = self
            .transcript
            .iter()
            .rposition(|l| l.kind == LineKind::Tool)
        {
            self.transcript[i].kind = if ok {
                LineKind::ToolOk
            } else {
                LineKind::ToolFail
            };
        }
    }
}

/// 工具结果字数：小于 1000 直接给出，否则 `1.2k`
fn count(n: usize) -> String {
    if n < 1000 {
        n.to_string()
    } else {
        format!("{:.1}k", n as f64 / 1000.0)
    }
}
