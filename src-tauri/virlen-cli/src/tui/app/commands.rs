//! 斜杠命令的分派：`Action::Slash` 唯一落点。
//!
//! 两条口径：
//! 1. **`Report` 类先走**（`/help` `/status` `/usage` / 未知命令）：文本只一份（`tui::report`），
//!    与 `--no-tui` 打印的是同一份 —— 这里只负责贴到消息区（多行提示由 `view/rows.rs` 按 `\n` 拆）。
//! 2. **`Ui` 类不该到达这里**：状态机已经就地处理（开面板 / 回填输入框 / 本地动作）。留下的分支是
//!    防御性的说明文案 —— 将来多一个生产者时不会静默丢动作。
//!
//! ⚠️ 加的每一条命令都要在 `commands.rs::route()` 里归类（穷尽性测试钉住），本文件只实现 `Act` 类。

use super::*;

impl Chat {
    /// 执行一条斜杠命令（`Act` 类在此真正落地）
    pub(super) async fn dispatch(&mut self, cmd: Slash) {
        // `Report` 类（`/help` `/status` `/usage` / 未知命令）：文本只一份（`tui::report`），
        // 与 `--no-tui` 打印的是同一份 —— 这里只负责贴到消息区（多行提示按 `\n` 拆成多行）
        if let Some(r) = report::report_text(&self.rt, self.context_tokens, &cmd).await {
            if r.error {
                self.error(r.text);
            } else {
                self.note(r.text);
            }
            return;
        }
        match cmd {
            // Report 类已在上面接走（`route()` 与这里的穷尽性互为校验）
            Slash::Help | Slash::Status | Slash::Usage(_) | Slash::Unknown(_) => {}
            // 退出由 UI 侧直接处理（它已经发了 `Action::Quit`）
            Slash::Exit => {}
            Slash::Compress(arg) => match arg {
                // 防御分支：正常路径下「方式已定」由状态机直接发 `Action::Compress`，
                // 不会绕到这里（`submit_input`）。留着它不影响正确性，也避免将来多一个
                // 生产者时静默丢动作。
                CompressArg::Mode(m) => self.compress(m).await,
                CompressArg::Ask => self.note("用法: /compress [ai|raw|prune]（不带参数会弹出选择面板）"),
                CompressArg::Invalid(name) => self.note(format!(
                    "未知压缩方式: {}（可用：ai = AI 摘要 / raw = 正文压缩 / prune = 工具剪枝）",
                    name
                )),
            },
            Slash::New => {
                if self.running || self.compressing {
                    self.error("忙时不能切会话（等当前操作结束）");
                    return;
                }
                match self.rt.activate(None).await {
                    Ok(()) => {
                        // transcript 整块清空：旧内容属于**上一个**会话，留着会和新建后的内容读串
                        // （与 `switch_session` 同一条口径；新建的会话没有历史，给空表）。
                        let _ = self.evt.send(UiEvent::SessionOpened {
                            history: Vec::new(),
                            has_more: false,
                        });
                        // **不再压**「已新建会话 · 会话 …」那一行：`landing()` 只认「transcript 全空」，
                        // 多一行提示就永远回不到首页字标。身份信息不丢 —— 状态行由 `SessionChanged`
                        // 更新，模型 / 工作目录首页的输入块元信息行与提示行本来就写着。
                        self.push_session(self.rt.messages_total);
                        self.refresh_context().await;
                        self.push_effort();
                        self.refresh_sessions().await;
                    }
                    Err(e) => self.error(format!("新建会话失败: {}", e)),
                }
            }
            Slash::Model(arg) => match arg {
                // TUI 里不带参数 = **弹面板**（顺序输出模式仍打印清单，见 `plain.rs`）
                ModelArg::List => {
                    let _ = self.evt.send(UiEvent::ModelChoices {
                        groups: self.rt.resources.model_groups.clone(),
                        current: self.rt.resources.model_id.clone(),
                    });
                }
                // 命令行只能给模型名：按「当前 Provider」解释（跨供应商请用面板）
                ModelArg::Set(id) => {
                    let provider_id = self.rt.resources.provider.provider_id.clone();
                    self.switch_model_to(&provider_id, &id).await
                }
            },
            // `/agent`：不带参数弹面板（候选由 `app` 读配置下发），带 id 直切（与面板同一条链）
            Slash::Agent(arg) => match arg {
                AgentArg::Pick => self.agent_choices(),
                AgentArg::Set(id) => self.switch_agent_to(&id).await,
            },
            // 工作目录（`/cd`）：查看 / 改当前会话 / 只给下一条新建会话
            Slash::Cd(arg) => match arg {
                WorkspaceArg::Show => self.set_workspace("", false).await,
                WorkspaceArg::Set(path) => self.set_workspace(&path, false).await,
                WorkspaceArg::NextSession(path) => self.set_workspace(&path, true).await,
            },
            // `/effort <档位>`：与面板选中同一条 `set_effort`（不带参数的面板由状态机开）
            Slash::Effort(arg) => match arg {
                EffortArg::Set(v) => self.set_effort(Some(v)).await,
                EffortArg::Default => self.set_effort(None).await,
                EffortArg::List => {
                    self.note("推理强度面板由界面打开（命令里没收到档位）")
                }
            },
            // 浏览 / 切换会话（与 `/new` 同一道忙闸：切会话会重建资源与系统提示词）
            Slash::Sessions(arg) => match arg {
                SessionArg::Pick => self.session_choices().await,
                SessionArg::Switch(id) => self.switch_session(&id).await,
            },
            // 用量账本已由 `report` 接走；这里只是穷尽性（`Slash::Usage` 在 Report 分支）
            // 思考区开关 / 会话内搜索：两者都是**TUI 专属**的呈现（顺序模式不打思考、无法滚动）
            Slash::Thinking(_) => self.note("思考区开关由界面直接处理（顺序模式不打思考）"),
            Slash::Find(_) => self.note("会话内搜索由界面直接处理（Ctrl+F）"),
            // 排队面板 / 消息级操作（产品 PG/PH）：两者都在状态机里完成
            Slash::Queue => self.note("排队面板由界面打开（/queue）"),
            Slash::Retry => self.note("/retry 由界面直接处理（没收到可重发的消息）"),
            Slash::Edit => self.note("/edit 由界面直接处理（Ctrl+E）"),
            // `/bell`：提示音开关在状态机里改（不需要异步侧）
            Slash::Bell(_) => self.note("提示音开关由界面直接处理（/bell on|off）"),
            // `/copy` 全在 UI 侧完成（状态机已处理）；走到这里只可能是将来多了一个生产者
            Slash::Copy(_) => self.note("/copy 由界面直接处理（没收到可复制的文本）"),
            // `/theme <名称>`：真换主题（不带参数的面板由状态机开）
            Slash::Theme(arg) => match arg {
                ThemeArg::Set(name) => self.set_theme_to(&name),
                ThemeArg::List => self.note("主题面板由界面打开（命令里没收到主题名）"),
            },
            // 会话管理（产品 PK）：改名 / 导出 / 删除
            Slash::Rename(title) => self.rename_current_session(&title).await,
            Slash::Export(arg) => self.export_current_session(arg).await,
            // 正常路径下删除由状态机两段式确认后发 `Action::DeleteSession`；
            // 走到这里说明有别的生产者，不能静默丢
            Slash::Delete(_) => self.note("删除确认由界面处理（/delete 两段式）"),
            // 设置：清单 / 面板（不带参数）与直写（`/settings <键> <值>`）
            Slash::Settings(arg) => match arg {
                SettingsArg::List => self.push_settings(None).await,
                SettingsArg::Set { key, value } => {
                    let outcome = apply_setting(&mut self.rt, &key, &value).await;
                    match outcome {
                        Ok(msg) => {
                            self.note(msg);
                            // 状态行 / 压缩面板立刻跟上（其余项的消费方每回合现读 `rt.settings`）
                            self.announce_setting(&key);
                        }
                        Err(e) => self.note(e),
                    }
                }
                SettingsArg::MissingValue(key) => self.note(format!(
                    "用法: /settings {} <值>（不带参数则弹出设置面板；可改项见 /help）",
                    key
                )),
            },
        }
    }
}
