use crate::tui::commands::{
    CompressArg, ExportArg, ExportFormat, ModelArg, SessionArg, SettingsArg, Slash, UsageArg,
};
use serde_json::json;
use virlen_core::agent::compress::CompressMode;

use super::*;

fn keys(st: &mut UiState, s: &str) -> Option<Action> {
    let mut last = None;
    for c in s.chars() {
        if let a @ Some(_) = st.apply_key(Key::Char(c)) {
            last = a;
        }
    }
    last
}

/// 推入一次授权请求（`confirm_command_native`）—— 多处复用
fn push_confirm(st: &mut UiState, request_id: &str) {
    st.apply(UiEvent::Interaction {
        request_id: request_id.to_string(),
        kind: "confirm_command_native".into(),
        data: json!({ "title": "删除目录", "desc": "rm -rf", "risk": "dangerous" }),
    });
}

/// 造模型分组的辅助：`(provider_id, models)` 列表 + 当前 Provider
fn model_groups(pairs: &[(&str, &[&str])], current: &str) -> Vec<ModelGroup> {
    pairs
        .iter()
        .map(|(id, models)| ModelGroup {
            provider_id: (*id).to_string(),
            label: (*id).to_string(),
            models: models.iter().map(|m| (*m).to_string()).collect(),
            current: *id == current,
        })
        .collect()
}

/// 浮层里的**命令**名（`/` 触发；文件候选不参与这些断言）
fn cmd_names(st: &UiState) -> Vec<&'static str> {
    st.completion_items()
        .into_iter()
        .filter_map(|i| match i {
            CompletionItem::Command(c) => Some(c.name),
            CompletionItem::File(_) => None,
        })
        .collect()
}

#[test]
fn typing_then_enter_submits_and_echoes() {
    let mut st = UiState::new();
    keys(&mut st, "你好");
    assert_eq!(st.input(), "你好");
    assert_eq!(st.cursor(), 2);
    let act = st.apply_key(Key::Enter);
    assert_eq!(act, Some(Action::Submit("你好".into())));
    assert!(st.running(), "提交后应进入运行中");
    assert!(st.input().is_empty(), "提交后输入框清空");
    // 回显（不带 `> ` 前缀：渲染层会把它画成左侧竖条面板）
    let transcript = st.transcript().to_vec();
    assert_eq!(transcript.len(), 1);
    assert_eq!(transcript[0].text, "你好");
    assert_eq!(transcript[0].kind, LineKind::User);
}

/// 以 `/` 开头的**路径类正文**是提问（不是命令）：以前被回一句「未知命令」，用户根本问不出去
#[test]
fn path_like_prompt_starts_a_turn() {
    let mut st = UiState::new();
    keys(&mut st, "/etc/hosts 是什么意思");
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::Submit("/etc/hosts 是什么意思".into()))
    );
    assert!(st.running());
    let transcript = st.transcript().to_vec();
    assert_eq!(transcript[0].kind, LineKind::User);
}

#[test]
fn empty_enter_is_a_noop() {
    let mut st = UiState::new();
    assert_eq!(st.apply_key(Key::Enter), None);
    assert!(!st.running());
    assert!(st.transcript().is_empty());
}

#[test]
fn slash_commands_do_not_start_a_turn() {
    let mut st = UiState::new();
    keys(&mut st, "/help");
    assert_eq!(st.apply_key(Key::Enter), Some(Action::Slash(Slash::Help)));
    assert!(!st.running());

    keys(&mut st, "/nope");
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::Slash(Slash::Unknown("nope".into())))
    );
}

#[test]
fn exit_command_quits() {
    let mut st = UiState::new();
    keys(&mut st, "/exit");
    assert_eq!(st.apply_key(Key::Enter), Some(Action::Quit));
    assert!(st.should_quit);
}

#[test]
fn ctrl_c_cancels_when_running_and_quits_when_idle() {
    let mut st = UiState::new();
    assert_eq!(st.apply_key(Key::CtrlC), Some(Action::Quit));
    assert!(st.should_quit);

    let mut st = UiState::new();
    keys(&mut st, "hi");
    st.apply_key(Key::Enter);
    assert_eq!(st.apply_key(Key::CtrlC), Some(Action::Cancel));
    assert!(!st.should_quit, "运行中第一次 Ctrl+C 只取消，不退出");
    // Esc 从 W1 起是**两次确认**（产品 PC）：第一次只上膛并提示，第二次才真的取消
    assert_eq!(st.apply_key(Key::Esc), None);
    assert!(st.interrupt_armed());
    assert_eq!(st.apply_key(Key::Esc), Some(Action::Cancel));
}

/// 有草稿时 Ctrl+C **先清空输入**，再按一次才退出（否则一段长输入会被一次手滑蒸发）
#[test]
fn ctrl_c_clears_a_draft_before_it_quits() {
    let mut st = UiState::new();
    keys(&mut st, "写了好久的一段话");
    st.apply_key(Key::Home);
    assert_eq!(st.apply_key(Key::CtrlC), None, "有草稿时不得直接退出");
    assert!(st.input().is_empty(), "第一下 Ctrl+C 清空输入框");
    assert_eq!(st.cursor(), 0, "光标跟着回零（不留在空气里）");
    assert!(!st.should_quit);
    assert!(
        st.transcript()
            .iter()
            .any(|l| l.text.contains("再按一次 Ctrl+C 退出")),
        "要告诉用户刚才是什么效果: {:?}",
        st.transcript()
    );
    // 输入框已空 → 再按一次才退出
    assert_eq!(st.apply_key(Key::CtrlC), Some(Action::Quit));
    assert!(st.should_quit);
}

#[test]
fn cursor_editing_is_char_based() {
    let mut st = UiState::new();
    keys(&mut st, "中文ab");
    st.apply_key(Key::Left);
    st.apply_key(Key::Left);
    st.apply_key(Key::Backspace); // 删掉 '文'
    assert_eq!(st.input(), "中ab");
    assert_eq!(st.cursor(), 1);
    st.apply_key(Key::Home);
    st.apply_key(Key::Delete); // 删掉 '中'
    assert_eq!(st.input(), "ab");
    st.apply_key(Key::End);
    keys(&mut st, "!");
    assert_eq!(st.input(), "ab!");
}

#[test]
fn history_walks_back_and_forth() {
    let mut st = UiState::new();
    for m in ["one", "two"] {
        keys(&mut st, m);
        st.apply_key(Key::Enter);
        st.apply(UiEvent::RunFinished {
            ok: true,
            error: None,
            elapsed_ms: 1,
        });
    }
    keys(&mut st, "draft");
    st.apply_key(Key::Up);
    assert_eq!(st.input(), "two");
    st.apply_key(Key::Up);
    assert_eq!(st.input(), "one");
    st.apply_key(Key::Up); // 到头不越界
    assert_eq!(st.input(), "one");
    st.apply_key(Key::Down);
    assert_eq!(st.input(), "two");
    st.apply_key(Key::Down);
    assert_eq!(st.input(), "draft", "回到末尾应恢复草稿");
}

#[test]
fn assistant_deltas_accumulate_then_final_content_replaces() {
    let mut st = UiState::new();
    st.apply(UiEvent::TextDelta {
        message_id: "m1".into(),
        delta: "你".into(),
    });
    st.apply(UiEvent::TextDelta {
        message_id: "m1".into(),
        delta: "好".into(),
    });
    let transcript = st.transcript().to_vec();
    assert_eq!(transcript.len(), 1, "连续增量合成一块");
    assert_eq!(transcript[0].text, "你好");

    st.apply(UiEvent::AssistantContent {
        message_id: "m1".into(),
        content: "你好，世界".into(),
    });
    assert_eq!(st.transcript()[0].text, "你好，世界", "全量内容整块替换");
}

/// 回归（真机实测：`user_choice` 之后正文整段重复）：
///
/// 引擎的事件顺序是「正文增量 → `tool_call`（工具行）→ 收尾帧（`streaming:false` + 全量正文）」。
/// 收尾帧到达时「正在追加的块」已被工具行清掉；**必须按 `messageId` 找回原块**，
/// 否则会再插一块 → 正文整段重复。
#[test]
fn finalize_frame_after_tool_call_reuses_the_same_block() {
    let mut st = UiState::new();
    st.apply(UiEvent::TextDelta {
        message_id: "m1".into(),
        delta: "你好！我想先确认一下：".into(),
    });
    st.apply(UiEvent::ToolStart {
        id: "tc1".into(),
        name: "user_choice".into(),
        detail: "问题".into(),
    });
    st.apply(UiEvent::AssistantContent {
        message_id: "m1".into(),
        content: "你好！我想先确认一下：".into(),
    });
    let rows: Vec<(String, String)> = st
        .transcript()
        .iter()
        .map(|l| (l.text.clone(), l.detail.clone()))
        .collect();
    assert_eq!(
        rows,
        vec![
            ("你好！我想先确认一下：".to_string(), String::new()),
            ("user_choice".to_string(), "问题".to_string()),
        ],
        "收尾帧不得再插一块：{rows:?}"
    );
}

/// 回归（真机实测：工具结果跑到了下一轮正文后面）：
///
/// 工具行之后的**下一轮**正文必须新起一块（落在工具行 / 答案回显之后），
/// 不得接着上一条消息的块继续长 —— 否则它在屏幕上会跑到工具结果**前面**。
#[test]
fn next_message_text_starts_a_new_block_after_the_tool_line() {
    let mut st = UiState::new();
    st.apply(UiEvent::TextDelta {
        message_id: "m1".into(),
        delta: "第一轮".into(),
    });
    st.apply(UiEvent::ToolStart {
        id: "tc1".into(),
        name: "user_choice".into(),
        detail: "q".into(),
    });
    st.apply(UiEvent::ToolDone {
        ok: true,
        chars: 2,
        preview: "答案".into(),
        body: "答案".into(),
        ui: None,
        ms: None,
    });
    st.apply(UiEvent::TextDelta {
        message_id: "m2".into(),
        delta: "第二轮".into(),
    });
    let rows = st.transcript();
    assert_eq!(rows.len(), 4, "{rows:?}");
    assert_eq!(rows[0].text, "第一轮");
    assert_eq!(
        rows[1].text, "user_choice",
        "工具行只写工具名，入参在 detail"
    );
    assert_eq!(rows[1].detail, "q");
    assert_eq!(rows[2].kind, LineKind::ToolOutput);
    assert!(rows[2].detail.contains("ok"), "{:?}", rows[2]);
    assert_eq!(
        rows[3].text, "第二轮",
        "下一轮正文必须新起一块（排在工具结果之后）"
    );
}

#[test]
fn tool_start_dedupes_two_frames_and_keeps_output_tail() {
    let mut st = UiState::new();
    st.apply(UiEvent::ToolStart {
        id: "tc1".into(),
        name: "execute_command".into(),
        detail: "npm test".into(),
    });
    st.apply(UiEvent::ToolStart {
        id: "tc1".into(),
        name: "execute_command".into(),
        detail: "npm test".into(),
    });
    assert_eq!(st.transcript().len(), 1, "同一 id 的第二次开始帧必须去重");
    assert!(st.transcript()[0].detail.contains("npm test"));

    st.apply(UiEvent::ToolOutput {
        chunk: "running…\n".into(),
    });
    st.apply(UiEvent::ToolOutput {
        chunk: "ok\n".into(),
    });
    assert_eq!(st.tool_tail(), "running…\nok\n");

    st.apply(UiEvent::ToolDone {
        ok: true,
        chars: 12,
        preview: "ok".into(),
        body: "ok\n".into(),
        ui: None,
        ms: None,
    });
    assert!(st.tool_tail().is_empty());
    // 工具行**原地**翻成「成功」（不是再插一行）
    assert_eq!(st.transcript()[0].kind, LineKind::ToolOk);
    assert!(st.transcript().last().unwrap().detail.contains("ok"));

    // 新 id 仍要显示
    st.apply(UiEvent::ToolStart {
        id: "tc2".into(),
        name: "read_file".into(),
        detail: "a.rs".into(),
    });
    assert_eq!(st.transcript().len(), 3);
}

#[test]
fn control_chars_and_ansi_are_stripped() {
    let mut st = UiState::new();
    st.apply(UiEvent::ToolOutput {
        chunk: "\x1b[31mred\x1b[0m\r\n".into(),
    });
    assert_eq!(
        st.tool_tail(),
        "red\n",
        "ANSI 转义序列要整段剥掉，不能留下 [31m"
    );
    // OSC（设置标题之类）也不能漏
    st.apply(UiEvent::ToolOutput {
        chunk: "\x1b]0;title\x07ok".into(),
    });
    assert_eq!(st.tool_tail(), "red\nok");
    let l = OutLine::new(LineKind::Notice, "a\x07b");
    assert_eq!(l.text, "ab");
}

/// 回合结束：内容**全部保留**（全屏模式没有“固化”这回事），并追加一行收尾摘要
#[test]
fn finishing_a_turn_keeps_the_content_and_appends_a_summary() {
    let mut st = UiState::new();
    keys(&mut st, "hi");
    st.apply_key(Key::Enter);
    // 回合进行中：正文已经在 transcript 里（用户能看见自己刚发的）
    assert_eq!(st.transcript().len(), 1);

    st.apply(UiEvent::RunFinished {
        ok: true,
        error: None,
        elapsed_ms: 700,
    });
    let texts: Vec<String> = st.transcript().iter().map(|l| l.text.clone()).collect();
    assert!(texts.iter().any(|t| t.contains("✓ 完成")), "{texts:?}");
    assert!(texts.iter().any(|t| t.contains("0.7s")), "{texts:?}");
    assert_eq!(texts[0], "hi", "用户消息不得被清掉");
}

/// 提示（/help 之类）就是 transcript 里的一行
#[test]
fn notice_is_appended_to_the_transcript() {
    let mut st = UiState::new();
    st.apply(UiEvent::Notice("帮助".into()));
    assert_eq!(st.transcript().len(), 1);
    assert_eq!(st.transcript()[0].text, "帮助");
    assert_eq!(st.transcript()[0].kind, LineKind::Notice);
}

/// 续连：历史窗口整批进 transcript，并按**真实角色的 kind** 入列（不再是一行摘要）
#[test]
fn opening_a_session_keeps_the_real_message_kinds() {
    let mut st = UiState::new();
    st.apply(UiEvent::SessionOpened {
        history: vec![
            OutLine::new(LineKind::User, "你好"),
            OutLine::new(LineKind::Assistant, "你好，有什么可以帮你？"),
        ],
        has_more: true,
    });
    assert_eq!(st.transcript().len(), 2);
    assert_eq!(st.transcript()[0].kind, LineKind::User);
    assert_eq!(st.transcript()[1].kind, LineKind::Assistant);
    assert_eq!(
        st.transcript()[1].text,
        "你好，有什么可以帮你？",
        "文本原样保留"
    );
    assert!(st.history_more(), "上面还有更早的历史");
    assert!(!st.history_loading());
}

#[test]
fn run_finished_reports_errors_and_clears_running() {
    let mut st = UiState::new();
    keys(&mut st, "hi");
    st.apply_key(Key::Enter);
    st.apply(UiEvent::RunFinished {
        ok: false,
        error: Some("boom".into()),
        elapsed_ms: 3,
    });
    assert!(!st.running());
    st.apply(UiEvent::RunFinished {
        ok: false,
        error: None,
        elapsed_ms: 1,
    });
    let texts: Vec<String> = st.transcript().iter().map(|l| l.text.clone()).collect();
    assert!(texts.iter().any(|t| t.contains("boom")), "{texts:?}");
    assert!(texts.iter().any(|t| t.contains("✗ 失败")), "{texts:?}");
}

#[test]
fn confirm_interaction_answers_and_queues_next() {
    let mut st = UiState::new();
    st.apply(UiEvent::Interaction {
        request_id: "r1".into(),
        kind: "confirm_command_native".into(),
        data: json!({ "title": "删除目录", "desc": "rm -rf", "risk": "dangerous" }),
    });
    // 第二个请求排队等待
    st.apply(UiEvent::Interaction {
        request_id: "r2".into(),
        kind: "user_choice".into(),
        data: json!({ "question": "选哪个", "options": ["A", "B"] }),
    });
    assert_eq!(st.interaction().unwrap().request_id, "r1");

    // 授权面板：显式选择 —— 普通字符**不参与**（用户此刻可能在打字），也不进输入框
    keys(&mut st, "y");
    assert_eq!(st.input(), "");
    // → 把高亮移到「允许」，再回车才放行
    assert_eq!(st.apply_key(Key::Right), None);
    let act = st.apply_key(Key::Enter);
    assert_eq!(
        act,
        Some(Action::Reply {
            request_id: "r1".into(),
            payload: json!({ "__kind": "value", "value": "approved" }),
        })
    );
    // 队列里的下一个顶上
    assert_eq!(st.interaction().unwrap().request_id, "r2");

    // 选择类仍是行输入（序号 / 文本都可用）
    keys(&mut st, "2");
    let act = st.apply_key(Key::Enter);
    assert_eq!(
        act,
        Some(Action::Reply {
            request_id: "r2".into(),
            payload: json!({ "__kind": "value", "value": "B" }),
        })
    );
    assert!(st.interaction().is_none());
}

#[test]
fn interaction_esc_cancels_and_unknown_kind_is_answered() {
    let mut st = UiState::new();
    st.apply(UiEvent::Interaction {
        request_id: "r1".into(),
        kind: "user_choice".into(),
        data: json!({ "question": "q", "options": ["A"] }),
    });
    assert_eq!(
        st.apply_key(Key::Esc),
        Some(Action::Reply {
            request_id: "r1".into(),
            payload: json!({ "__kind": "cancelled" }),
        })
    );

    // 未知类型也必须应答（否则引擎永久等待）
    st.apply(UiEvent::Interaction {
        request_id: "r2".into(),
        kind: "something_new".into(),
        data: json!({}),
    });
    let it = st.interaction().unwrap().clone();
    assert_eq!(it.answer(), json!({ "__kind": "cancelled" }));
    assert_eq!(
        st.apply_key(Key::Enter).unwrap(),
        Action::Reply {
            request_id: "r2".into(),
            payload: json!({ "__kind": "cancelled" }),
        }
    );
}

/// 回归（fail-open → fail-closed）：授权面板的**默认项是「拒绝」**。
///
/// 旧实现把空白输入当作「允许」（提示写着 `[y/N]` 却回车即放行）：用户正在打下一句
/// 消息时的一次误触 Enter，就等于批准了一条危险命令（`execute_command` 会真的跑）。
/// 这里钉住：**不主动移动高亮 + 回车 = 拒绝**。
#[test]
fn confirm_defaults_to_deny_so_a_stray_enter_never_approves() {
    let mut st = UiState::new();
    push_confirm(&mut st, "r1");

    // 先把输入框写满（模拟「用户正在打字」），再误触 Enter
    keys(&mut st, "帮我看看");
    let act = st.apply_key(Key::Enter).unwrap();
    assert_eq!(
        act,
        Action::Reply {
            request_id: "r1".into(),
            payload: json!({ "__kind": "cancelled" }),
        },
        "误触 Enter 绝不能放行"
    );
    // 结果行按「实际发出的载荷」回显
    let texts: Vec<String> = st.transcript().iter().map(|l| l.text.clone()).collect();
    assert!(texts.iter().any(|t| t == "✘ 已拒绝"), "{texts:?}");
}

/// 授权必须**主动**把高亮移到「允许」：→/↓ 选中、←/↑ 撤回
#[test]
fn confirm_requires_moving_the_highlight_to_allow() {
    let mut st = UiState::new();
    push_confirm(&mut st, "r1");

    // → 选「允许」→ 回车放行
    st.apply_key(Key::Right);
    let act = st.apply_key(Key::Enter).unwrap();
    assert_eq!(
        act,
        Action::Reply {
            request_id: "r1".into(),
            payload: json!({ "__kind": "value", "value": "approved" }),
        }
    );
    let texts: Vec<String> = st.transcript().iter().map(|l| l.text.clone()).collect();
    assert!(texts.iter().any(|t| t == "✔ 已允许"), "{texts:?}");

    // ↓ 同向；← 撤回后回车又是拒绝（两端不越界）
    let mut st = UiState::new();
    push_confirm(&mut st, "r2");
    st.apply_key(Key::Down);
    st.apply_key(Key::Up);
    st.apply_key(Key::Left);
    st.apply_key(Key::Left);
    assert_eq!(
        st.apply_key(Key::Enter).unwrap(),
        Action::Reply {
            request_id: "r2".into(),
            payload: json!({ "__kind": "cancelled" }),
        }
    );
}

/// 授权面板**不吃普通字符**：`y` / `YES` / 回车组合都不能绕过显式选择，
/// 也不会污染输入框（用户打的字不该被当成对授权的表态）
#[test]
fn confirm_ignores_letter_keys_and_keeps_input_clean() {
    let mut st = UiState::new();
    push_confirm(&mut st, "r1");

    keys(&mut st, "y");
    keys(&mut st, "YES");
    assert_eq!(st.input(), "", "授权期间的字符不得进输入框");
    // 连 Backspace 也不改变选择
    st.apply_key(Key::Backspace);
    assert_eq!(
        st.apply_key(Key::Enter).unwrap(),
        Action::Reply {
            request_id: "r1".into(),
            payload: json!({ "__kind": "cancelled" }),
        },
        "只有 →/↓ 才能把选择挪到「允许」"
    );
}

#[test]
fn session_changed_updates_status() {
    let mut st = UiState::new();
    st.apply(UiEvent::SessionChanged {
        session_id: "s1".into(),
        title: "t".into(),
        model: "m".into(),
        workspace: "E:/w".into(),
        messages: 3,
    });
    assert_eq!(st.status.session_id, "s1");
    assert_eq!(st.status.messages, 3);
    assert!(st.is_dirty(), "切会话至少要让 header 重绘");
    // 切会话本身不产生正文（提示行由调用方另发 `Notice`）
    assert!(st.transcript().is_empty());
}

/// 斜杠命令的回显就是 transcript 里的一行（不带 `> `）
#[test]
fn slash_echo_is_echoed_into_the_transcript() {
    let mut st = UiState::new();
    keys(&mut st, "/status");
    st.apply_key(Key::Enter);
    assert_eq!(st.transcript().len(), 1);
    assert_eq!(st.transcript()[0].text, "/status");
    assert_eq!(st.transcript()[0].kind, LineKind::User);
}

#[test]
fn shutdown_sets_quit() {
    let mut st = UiState::new();
    st.apply(UiEvent::Shutdown);
    assert!(st.should_quit);
}

#[test]
fn expand_splits_embedded_newlines() {
    let lines = vec![
        OutLine::new(LineKind::Assistant, "a\nb"),
        OutLine::new(LineKind::User, "c"),
    ];
    assert_eq!(
        expand(&lines),
        vec![
            (LineKind::Assistant, "a"),
            (LineKind::Assistant, "b"),
            (LineKind::User, "c"),
        ]
    );
}

/// spinner 帧号只在**真有运行中的工具行**时参与行缓存失效
///
/// 判据是一个派生值（`TranscriptState::has_running_tool`，key 在 `rev` 上）；判错的症状是
/// 「工具早就结束了，整段对话还每 100ms 重排一次」或反过来「spinner 不转」。
#[test]
fn spinner_only_repaints_while_a_tool_is_running() {
    let mut st = UiState::new();
    keys(&mut st, "跑个命令");
    st.apply_key(Key::Enter); // running = true（只有忙时 tick 才推帧号）
    st.apply(UiEvent::ToolStart {
        id: "t1".into(),
        name: "execute_command".into(),
        detail: "ls".into(),
    });
    let _ = st.transcript_rows(80);
    let built = st.rows_builds();
    st.tick();
    let _ = st.transcript_rows(80);
    assert!(st.rows_builds() > built, "运行中的工具行要按帧号重排（spinner 在转）");

    st.apply(UiEvent::ToolDone {
        ok: true,
        chars: 2,
        preview: "ok".into(),
        body: String::new(),
        ui: None,
        ms: None,
    });
    let _ = st.transcript_rows(80); // 吃掉 ToolDone 自己造成的那次重排
    let built = st.rows_builds();
    st.tick();
    let _ = st.transcript_rows(80);
    assert_eq!(st.rows_builds(), built, "工具行收尾后帧号不该再参与失效");
}

/// 压缩中：「停止」必须能发出来
///
/// 以前 Ctrl+C 在压缩中直接退出、Esc 什么也不做 —— 而主循环此时正阻塞在压缩上，
/// 用户看到的就是「按了没反应」（只能等模型调用自己结束）。
#[test]
fn cancel_keys_work_while_compressing() {
    let mut st = UiState::new();
    st.apply(UiEvent::Compressing(true));
    assert!(st.compressing());
    // Ctrl+C：第一下就是取消（不是退出进程）
    assert_eq!(st.apply_key(Key::CtrlC), Some(Action::Cancel));
    assert!(!st.should_quit, "压缩中 Ctrl+C 不能直接退出");
    // Esc：两次确认（与回合取消同一口径）
    assert_eq!(st.apply_key(Key::Esc), None);
    assert!(st.interrupt_armed());
    assert_eq!(st.apply_key(Key::Esc), Some(Action::Cancel));
}

#[test]
fn tick_only_advances_while_running() {
    let mut st = UiState::new();
    st.clear_dirty();
    st.tick();
    assert_eq!(st.frame(), 0);
    assert!(!st.is_dirty(), "tick 不该触发重绘（重绘节流由调用方管）");

    keys(&mut st, "hi");
    st.apply_key(Key::Enter);
    st.clear_dirty();
    st.tick();
    assert_eq!(st.frame(), 1);
    assert!(!st.is_dirty());
}

/// 回合进行中再回车：**排队**（不丢输入），回合结束后由 TUI 线程显式出队
///
/// 旧行为是「直接拒绝、输入框保留」—— 但用户往往正是看着回答时想到了下一句，
/// 拒绝掉等于让它丢掉（与 opencode 的 queued prompts 对齐）。
#[test]
fn submit_while_running_is_queued_not_dropped() {
    let mut st = UiState::new();
    keys(&mut st, "first");
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::Submit("first".into()))
    );
    keys(&mut st, "second");
    assert_eq!(st.apply_key(Key::Enter), None, "回合进行中不得立刻发第二个回合");
    assert_eq!(st.input(), "", "排队后输入框清空（用户已经在写下一句了）");
    assert_eq!(st.queued_len(), 1);
    assert!(
        st.transcript().iter().any(|l| l.text.contains("已排队")),
        "排队必须回显，否则用户以为消息丢了: {:?}",
        st.transcript()
    );

    // 回合结束：状态机**不自己抢跑**（不在这里发动作），由 TUI 线程取
    st.apply(UiEvent::RunFinished {
        ok: true,
        error: None,
        elapsed_ms: 1,
    });
    assert_eq!(st.queued_len(), 1);
    assert_eq!(st.take_next_queued(), Some(Action::Submit("second".into())));
    assert!(st.running(), "出队即进入运行中");
    assert_eq!(st.queued_len(), 0);
    let last = st.transcript().last().unwrap();
    assert_eq!(last.kind, LineKind::User);
    assert_eq!(last.text, "second", "出队时才回显用户消息（与真实发送顺序一致）");
    assert_eq!(st.take_next_queued(), None, "队列空了一个动作也不产生");
}

/// 排队多句：先到先发；压缩中不排队（压缩结束前根本发不出去）
#[test]
fn queue_keeps_order_and_is_blocked_while_compressing() {
    let mut st = UiState::new();
    keys(&mut st, "a");
    st.apply_key(Key::Enter);
    for m in ["b", "c"] {
        keys(&mut st, m);
        assert_eq!(st.apply_key(Key::Enter), None);
    }
    assert_eq!(st.queued_len(), 2);
    st.apply(UiEvent::RunFinished {
        ok: true,
        error: None,
        elapsed_ms: 1,
    });
    assert_eq!(st.take_next_queued(), Some(Action::Submit("b".into())));
    st.apply(UiEvent::RunFinished {
        ok: true,
        error: None,
        elapsed_ms: 1,
    });
    assert_eq!(st.take_next_queued(), Some(Action::Submit("c".into())));

    // 压缩中：**不排队**（压缩要重建上下文），只提示；输入框保留
    let mut st = UiState::new();
    st.apply(UiEvent::Compressing(true));
    keys(&mut st, "等一下");
    assert_eq!(st.apply_key(Key::Enter), None);
    assert_eq!(st.queued_len(), 0, "压缩中不入队");
    assert_eq!(st.input(), "等一下", "输入内容保留");
}

// ==================== 排队项面板（产品 PG） ====================

/// `/queue`：列出排队的那几句；回车 = 取消那一条并把文本**放回输入框**
#[test]
fn queue_panel_cancels_an_item_and_puts_it_back_into_the_input() {
    let mut st = UiState::new();
    keys(&mut st, "first");
    st.apply_key(Key::Enter);
    for m in ["second", "third"] {
        keys(&mut st, m);
        assert_eq!(st.apply_key(Key::Enter), None);
    }
    assert_eq!(st.queued_len(), 2);

    keys(&mut st, "/queue");
    assert_eq!(st.apply_key(Key::Enter), None, "开面板不产生动作");
    let p = st.picker().expect("应打开排队面板");
    assert_eq!(p.purpose, PickerPurpose::Queued);
    assert_eq!(p.list.items().len(), 2, "两句都列出来");
    assert!(p.list.items()[0].label.starts_with("1. second"), "带序号与前缀");

    // 取消第一条：文本回到输入框，队列剩 1 条
    assert_eq!(st.apply_key(Key::Enter), None);
    assert!(st.picker().is_none(), "确认后面板关闭");
    assert_eq!(st.input(), "second", "文本回填输入框，用户不用重打");
    assert_eq!(st.queued_len(), 1);
    // 剩下的那条仍然是原来的顺序（出队时先发它）
    st.apply(UiEvent::RunFinished {
        ok: true,
        error: None,
        elapsed_ms: 1,
    });
    assert_eq!(st.take_next_queued(), Some(Action::Submit("third".into())));
}

/// 空队列不弹空白面板（只能按 Esc 的界面等于没反应）
#[test]
fn queue_command_with_an_empty_queue_explains_itself() {
    let mut st = UiState::new();
    keys(&mut st, "/queue");
    assert_eq!(st.apply_key(Key::Enter), None);
    assert!(st.picker().is_none());
    assert!(
        st.transcript().iter().any(|l| l.text.contains("没有排队中的输入")),
        "{:?}",
        st.transcript()
    );
}

// ==================== 消息级操作（产品 PH） ====================

/// `Ctrl+E` / `/edit`：取回上一条**提问**，旧消息标记成「已编辑」且**不删**
#[test]
fn edit_last_prompt_fills_the_input_and_marks_the_old_line() {
    let mut st = UiState::new();
    keys(&mut st, "第一句");
    st.apply_key(Key::Enter);
    st.apply(UiEvent::RunFinished {
        ok: true,
        error: None,
        elapsed_ms: 1,
    });

    st.apply_key(Key::EditLast);
    assert_eq!(st.input(), "第一句", "正文回填输入框");
    assert_eq!(st.cursor(), "第一句".chars().count(), "光标在末尾");
    // 旧消息仍在，只是标成「已编辑」
    let user: Vec<_> = st
        .transcript()
        .iter()
        .filter(|l| matches!(l.kind, LineKind::User | LineKind::UserEdited))
        .collect();
    assert_eq!(user.len(), 1, "旧消息不删");
    assert_eq!(user[0].kind, LineKind::UserEdited);
    assert_eq!(user[0].text, "第一句");
    // 改完再发 = 新的一条（不回滚历史）
    st.apply_key(Key::Char('改'));
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::Submit("第一句改".into()))
    );
}

/// 输入框有草稿时 `Ctrl+E` 不默默盖掉它
#[test]
fn edit_last_refuses_to_overwrite_a_draft() {
    let mut st = UiState::new();
    keys(&mut st, "旧的");
    st.apply_key(Key::Enter);
    st.apply(UiEvent::RunFinished {
        ok: true,
        error: None,
        elapsed_ms: 1,
    });
    keys(&mut st, "正在写");
    st.apply_key(Key::EditLast);
    assert_eq!(st.input(), "正在写", "草稿必须留着");
    assert!(
        st.transcript().iter().any(|l| l.text.contains("输入框里还有内容")),
        "{:?}",
        st.transcript()
    );
}

/// `/retry`：把上一条提问原样再发一次（走与手敲回车同一条 `start_turn`）
#[test]
fn retry_resends_the_last_prompt_and_respects_the_busy_gate() {
    let mut st = UiState::new();
    // 没有提问时：只提示
    keys(&mut st, "/retry");
    assert_eq!(st.apply_key(Key::Enter), None);
    assert!(!st.running());

    keys(&mut st, "重跑这句");
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::Submit("重跑这句".into()))
    );
    st.apply(UiEvent::RunFinished {
        ok: true,
        error: None,
        elapsed_ms: 1,
    });
    keys(&mut st, "/retry");
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::Submit("重跑这句".into())),
        "重发走同一条 `start_turn`（回显 / running 一并就位）"
    );
    assert!(st.running());
    // 忙时再按：拒绝（不偷偷插一句）
    keys(&mut st, "/retry");
    assert_eq!(st.apply_key(Key::Enter), None);
    assert!(
        st.transcript().iter().any(|l| l.text.contains("忙时不能重发")),
        "{:?}",
        st.transcript()
    );
}

// ==================== 上下文占用与压缩 ====================

/// 上下文占用与「本进程累计 token」是两个口径，各走各的字段
#[test]
fn context_usage_event_updates_status() {
    let mut st = UiState::new();
    assert_eq!(st.status.context_tokens, None);
    st.apply(UiEvent::ContextUsage {
        tokens: Some(40_000),
    });
    assert_eq!(st.status.context_tokens, Some(40_000));
    st.apply(UiEvent::Usage { total: 12_345 });
    assert_eq!(st.status.tokens, Some(12_345));
    assert_eq!(st.status.context_tokens, Some(40_000), "两个字段互不影响");
    // 切到没有用量数据的会话 → 回到 None（界面上不显示百分比，而不是 0%）
    st.apply(UiEvent::ContextUsage { tokens: None });
    assert_eq!(st.status.context_tokens, None);
}

/// `/compress` 不带参数：只弹面板，**不产生动作**（选择由面板完成后才产生）
#[test]
fn compress_without_mode_opens_picker_and_produces_no_action() {
    let mut st = UiState::new();
    st.apply(UiEvent::DefaultCompressMode(CompressMode::Raw));
    keys(&mut st, "/compress");
    assert_eq!(st.apply_key(Key::Enter), None, "不带参数不得直接开压");
    let p = st.picker().expect("应打开选择面板");
    assert_eq!(p.list.items().len(), 3, "ai / raw / prune 三种方式");
    assert_eq!(p.list.index(), Some(1), "初始高亮 = 设置里的默认方式");
    // 命令回显进了 transcript
    assert!(st.transcript().iter().any(|l| l.text == "/compress"));
}

/// ↑↓ 移动 + Enter 确认 → 产生压缩动作；两端停在原地（不回绕）
#[test]
fn picker_moves_and_confirms_a_mode() {
    let mut st = UiState::new();
    keys(&mut st, "/compress");
    st.apply_key(Key::Enter);
    assert_eq!(st.picker().unwrap().list.index(), Some(0), "没配默认时高亮第一项");
    assert_eq!(st.apply_key(Key::Down), None);
    assert_eq!(st.picker().unwrap().list.index(), Some(1));
    assert_eq!(st.apply_key(Key::Down), None);
    assert_eq!(st.picker().unwrap().list.index(), Some(2));
    st.apply_key(Key::Down);
    assert_eq!(st.picker().unwrap().list.index(), Some(2), "到了底就停住");
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::Compress(CompressMode::Prune))
    );
    assert!(st.picker().is_none(), "确认后面板关闭");
    // 结果回显在 transcript 里：用户看得见自己选了什么
    assert!(st.transcript().iter().any(|l| l.text.contains("工具剪枝")));
}

/// 面板开着时**普通字符不参与**（与授权面板同一条 fail-closed 口径）：
/// 用户此刻很可能在盲打下一句消息，那些字符既不该改变高亮，也不该落进输入框。
#[test]
fn picker_ignores_letter_keys_and_esc_cancels() {
    let mut st = UiState::new();
    keys(&mut st, "/compress");
    st.apply_key(Key::Enter);
    for c in ['a', 'i', 'r', 'a', 'w'] {
        assert_eq!(st.apply_key(Key::Char(c)), None);
    }
    assert!(st.input().is_empty(), "面板开着时字符不得落进输入框");
    assert_eq!(st.picker().unwrap().list.index(), Some(0), "字符不得改变高亮");
    assert_eq!(st.apply_key(Key::Esc), None);
    assert!(st.picker().is_none());
    assert!(st.transcript().iter().any(|l| l.text == "→ 已取消压缩"));
}

/// 带参数走命令分派（直接压）；认不出的方式名**不得**静默退化成默认
#[test]
fn compress_mode_arg_goes_straight_through() {
    let mut st = UiState::new();
    keys(&mut st, "/compress ai");
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::Compress(CompressMode::Ai))
    );
    assert!(st.picker().is_none(), "带参数不弹面板");
    keys(&mut st, "/compress 全文");
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::Slash(Slash::Compress(CompressArg::Invalid(
            "全文".into()
        ))))
    );
}

/// 压缩期间：拦住新输入，但 spinner 继续转（用户在等一次模型调用）
#[test]
fn compressing_blocks_input_but_keeps_ticking() {
    let mut st = UiState::new();
    st.apply(UiEvent::Compressing(true));
    assert!(st.busy() && !st.running(), "压缩中算忙，但不是回合");

    keys(&mut st, "等一下");
    assert_eq!(st.apply_key(Key::Enter), None, "压缩中不得再提交");
    assert_eq!(st.input(), "等一下", "输入内容保留，压缩结束后可直接回车");

    assert_eq!(st.frame(), 0);
    st.tick();
    assert_eq!(st.frame(), 1, "压缩中也要推进 spinner");

    st.apply(UiEvent::Compressing(false));
    assert!(!st.busy());
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::Submit("等一下".into()))
    );
}

// ==================== 多行输入 / 滚动 / 裁剪 ====================

/// Shift+Enter（`Key::Newline`）插入换行；多行时 ↑↓ 走光标行，不再翻历史
#[test]
fn multiline_input_keeps_up_down_for_the_cursor() {
    let mut st = UiState::new();
    keys(&mut st, "ab");
    st.apply_key(Key::Newline);
    keys(&mut st, "cd");
    assert_eq!(st.input(), "ab\ncd");
    assert_eq!(st.cursor(), 5);

    // ↑ 回到第一行的同列（列 2 → 行尾）
    st.apply_key(Key::Up);
    assert_eq!(st.cursor(), 2);
    st.apply_key(Key::Down);
    assert_eq!(st.cursor(), 5);

    // 单行历史仍然可用（另一条路径不受影响）
    let mut st = UiState::new();
    keys(&mut st, "one");
    st.apply_key(Key::Enter);
    st.apply(UiEvent::RunFinished {
        ok: true,
        error: None,
        elapsed_ms: 1,
    });
    st.apply_key(Key::Up);
    assert_eq!(st.input(), "one");
}

/// 多行内容提交后成为一整块（换行保留）
#[test]
fn multiline_submit_keeps_the_newline() {
    let mut st = UiState::new();
    keys(&mut st, "第一行");
    st.apply_key(Key::Newline);
    keys(&mut st, "第二行");
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::Submit("第一行\n第二行".into()))
    );
    assert_eq!(st.transcript()[0].text, "第一行\n第二行");
}

/// PgUp 是「往上翻」，且不会越过顶部；回到底部就恢复跟随
#[test]
fn scrolling_clamps_and_resets() {
    let mut st = UiState::new();
    st.set_view_rows(10);
    assert!(st.following());
    st.apply_key(Key::PageUp);
    assert_eq!(st.scroll(), 9, "一页 = 可见行数 - 1");
    st.apply_key(Key::PageUp);
    assert_eq!(st.scroll(), 18);
    st.apply_key(Key::PageDown);
    assert_eq!(st.scroll(), 9);
    st.apply_key(Key::PageDown);
    assert_eq!(st.scroll(), 0);
    assert!(st.following());
    // 已经在底部时再往下滚不会变成负数
    st.apply_key(Key::PageDown);
    assert_eq!(st.scroll(), 0);
}

/// 滚轮：一格 3 行（整页留给 PgUp/PgDn）；到底就停住。
///
/// 坐标 `(0, 5)` 是为了区分「滚哪一块」：单测里没跑过渲染（`sidebar_zone` 是 `None`），
/// 所以它总是落在消息区。侧边栏那份另见 `wheel_over_the_sidebar_scrolls_the_session_list`。
#[test]
fn wheel_scrolls_three_lines() {
    let mut st = UiState::new();
    st.set_view_rows(10);
    assert!(st.following());
    st.apply_key(Key::WheelUp(0, 5));
    assert_eq!(st.scroll(), 3, "滚轮一格 = 3 行（不是整页）");
    st.apply_key(Key::WheelUp(0, 5));
    assert_eq!(st.scroll(), 6);
    st.apply_key(Key::WheelDown(0, 5));
    assert_eq!(st.scroll(), 3);
    st.apply_key(Key::WheelDown(0, 5));
    assert_eq!(st.scroll(), 0);
    assert!(st.following());
    // 已经在底部时再往下滚不会变成负数
    st.apply_key(Key::WheelDown(0, 5));
    assert_eq!(st.scroll(), 0);
}

/// 滚轮冲过头后，一旦 `view` 收敛上界，往回滚要**立刻**有反应
///
/// 不收敛的症状：一次 spin 推了 60 行，而内容只有 7 行可滚 —— 往回滚的前 17 格屏幕一动不动。
#[test]
fn wheel_overscroll_is_clamped_by_the_view() {
    let mut st = UiState::new();
    for _ in 0..20 {
        st.apply_key(Key::WheelUp(0, 5));
    }
    assert_eq!(st.scroll(), 60, "状态机不猜内容高度，先攒着");
    st.clamp_scroll(7);
    assert_eq!(st.scroll(), 7);
    st.apply_key(Key::WheelDown(0, 5));
    assert_eq!(st.scroll(), 4, "收敛后往回滚一格就动 3 行");
    // 内容比视口短（max_scroll = 0）→ 回到「跟随底部」
    st.clamp_scroll(0);
    assert!(st.following());
}

/// 空闲 Esc **不再**「回到底部」：那个职责搬到了输入块上方的可点按钮（与 opencode 同一处）
///
/// 运行中的 Esc 仍是「取消」（另有用例）；这里只钉「空闲时它什么都不做」。
#[test]
fn idle_escape_leaves_the_scroll_alone() {
    let mut st = UiState::new();
    st.set_view_rows(10);
    st.clamp_scroll(40);
    st.apply_key(Key::PageUp);
    assert!(!st.following());
    assert_eq!(st.apply_key(Key::Esc), None);
    assert!(!st.following(), "Esc 不该改变滚动位置");

    // 「跳转到底部」按钮（坐标由渲染期登记，这里直接登记一个）才是回到底部的入口
    st.add_click(ratatui::layout::Rect::new(4, 10, 12, 1), ClickTarget::JumpToBottom);
    assert_eq!(st.apply_key(Key::Click(4, 10)), None);
    assert!(st.following(), "点一下回到底部并恢复跟随");
}

// ==================== 消息区选区（鼠标拖动复制） ====================

/// 画一帧消息区的假快照（真实排版在 `view` 里，这里只要「屏幕上有这些字」）
fn with_screen(st: &mut UiState, rows: &[&str]) {
    st.set_transcript_view(
        ratatui::layout::Rect::new(0, 2, 40, rows.len() as u16),
        rows.iter().map(|r| (*r).to_string()).collect(),
    );
}

/// 取走待写剪贴板并按「原生写入成功」回灌（`app` 的真实路径：IO 完成 → `UiEvent::CopyResult`）
///
/// 状态机排队时**不再写回显**（成败由 IO 完成方决定），所以「复制了什么」与「回显长什么样」
/// 必须分两步断言。
fn copied(st: &mut UiState) -> String {
    let job = st.take_clipboard().expect("应该有排队中的复制请求");
    let chars = job.text.chars().count();
    st.apply(UiEvent::CopyResult {
        chars,
        total: job.total,
        outcome: CopyOutcome::Native,
        report: job.report,
    });
    job.text
}

/// 拖选一段 → 松手就复制（copy-on-release，与 opencode 同口径）；单击不复制
#[test]
fn dragging_over_messages_copies_the_selected_text() {
    let mut st = UiState::new();
    with_screen(&mut st, &["   hello world", "   第二行", ""]);

    // ① 只按下 = 空选区：不该往剪贴板里写任何东西
    st.apply_key(Key::Click(3, 2));
    assert_eq!(st.selection(), None, "单击不是选区");
    st.apply_key(Key::Release(3, 2));
    assert!(st.take_clipboard().is_none(), "单击不该复制");

    // ② 按住往下拖 → 高亮的起止点就是按下的格子与拖到的格子
    st.apply_key(Key::Click(3, 2));
    st.apply_key(Key::Drag(12, 3));
    assert_eq!(st.selection(), Some(((3, 2), (12, 3))));
    st.apply_key(Key::Release(12, 3));
    assert_eq!(
        copied(&mut st),
        "hello world\n   第二行",
        "按屏幕快照裁：行尾空格要去掉，中文按显示列算"
    );
    assert_eq!(st.copy_notice(), Some("已复制 18 字符"));

    // ③ 任何按键都让选区（屏幕坐标）作废
    st.apply_key(Key::Char('x'));
    assert!(st.selection().is_none());
    assert_eq!(st.copy_notice(), None, "提示只活到下一次按键");
}

/// 反着拖（从下往上）是同一个选区；拖出消息区就贴边（不会选到输入框里）
#[test]
fn dragging_backwards_or_outside_clamps_to_the_transcript() {
    let mut st = UiState::new();
    with_screen(&mut st, &["   第一行", "   第二行"]);

    // 从右下往上左拖：选区依然从「行首」读到「起手那一列」
    st.apply_key(Key::Click(8, 3));
    st.apply_key(Key::Drag(3, 2));
    st.apply_key(Key::Release(3, 2));
    assert_eq!(
        copied(&mut st),
        "第一行\n   第二行",
        "反着拖也要按屏幕顺序读"
    );

    // 拖到消息区外面（输入块所在的行）→ 终点贴到消息区末行末列
    st.apply_key(Key::Click(3, 2));
    st.apply_key(Key::Drag(99, 99));
    assert_eq!(st.selection(), Some(((3, 2), (39, 3))), "贴到末行末列");
}

/// 有选区时 Ctrl+C = 复制（不退出、不清输入）；Esc 只取消选区；滚轮也让选区失效
#[test]
fn ctrl_c_copies_the_selection_instead_of_quitting() {
    let mut st = UiState::new();
    with_screen(&mut st, &["   已经写好的回答"]);
    keys(&mut st, "草稿");

    st.apply_key(Key::Click(3, 2));
    st.apply_key(Key::Drag(15, 2));
    assert_eq!(st.apply_key(Key::CtrlC), None, "有选区时 CtrlC 不退出");
    assert!(!st.should_quit);
    assert_eq!(st.input(), "草稿", "也不清输入框");
    assert_eq!(copied(&mut st), "已经写好的回答");

    // Esc：先把选区退掉，且不当成退出
    st.apply_key(Key::Click(3, 2));
    st.apply_key(Key::Drag(9, 2));
    assert_eq!(st.apply_key(Key::Esc), None);
    assert!(st.selection().is_none(), "Esc 取消选区");
    assert!(!st.should_quit);

    // 滚轮：内容动了，屏幕坐标上的选区就失效了
    st.apply_key(Key::Click(3, 2));
    st.apply_key(Key::Drag(9, 2));
    st.apply_key(Key::WheelUp(3, 5));
    assert!(st.selection().is_none());
}

/// 没画消息区（首页 / 面板盖住）时按下不该产生选区；空内容也不写剪贴板
#[test]
fn selection_needs_a_drawn_transcript_with_text_in_it() {
    let mut st = UiState::new();
    // 从没渲染过：`zone` 是 None
    st.apply_key(Key::Click(3, 2));
    st.apply_key(Key::Drag(9, 2));
    st.apply_key(Key::Release(9, 2));
    assert!(st.take_clipboard().is_none());

    // 画了但选中的是空白区（只有空格）
    with_screen(&mut st, &["            ", "            "]);
    st.apply_key(Key::Click(3, 2));
    st.apply_key(Key::Drag(11, 2));
    st.apply_key(Key::Release(11, 2));
    assert!(st.take_clipboard().is_none(), "全空白不写剪贴板");
}

/// 面板开着时滚轮不参与：面板只有几行、不需要滚，而「滚了背后那段」反而让人以为改错了行
#[test]
fn wheel_is_ignored_while_a_picker_is_open() {
    let mut st = UiState::new();
    st.set_view_rows(10);
    st.open_compress_picker();
    st.apply_key(Key::WheelUp(0, 5));
    st.apply_key(Key::WheelDown(0, 5));
    assert_eq!(st.scroll(), 0);
}

/// 侧边栏上的滚轮翻会话清单（一格 2 条）—— 同一时刻消息区一动不动
///
/// 之前滚轮不带坐标，只能二选一；侧边栏落地后「指针在哪就滚哪儿」才是唯一可预期的语义。
#[test]
fn wheel_over_the_sidebar_scrolls_the_session_list() {
    let mut st = UiState::new();
    st.set_view_rows(10);
    st.apply(UiEvent::SessionList(session_choices()));
    // 矩形由渲染期登记（这里直接给一份 27×24 的，位置是重点）
    st.set_sidebar_zone(Some(ratatui::layout::Rect::new(0, 0, 27, 24)));

    st.apply_key(Key::WheelDown(5, 10));
    assert_eq!(st.sessions_scroll(), 2, "一格 2 条（消息区是 3 行）");
    st.apply_key(Key::WheelDown(5, 10));
    assert_eq!(st.sessions_scroll(), 4);
    assert_eq!(st.scroll(), 0, "消息区没被带着滚");

    // 上界只有渲染期知道：两条会话、放得下 → 起点必须归 0
    st.clamp_sessions_scroll(0);
    assert_eq!(st.sessions_scroll(), 0);
    st.apply_key(Key::WheelUp(5, 10));
    assert_eq!(st.sessions_scroll(), 0, "已到顶部再上滚不变负");

    // 指针离开侧边栏 → 又回到「滚消息区」
    st.apply_key(Key::WheelUp(60, 10));
    assert_eq!(st.scroll(), 3, "侧边栏外面仍是消息区的一格 3 行");
    assert_eq!(st.sessions_scroll(), 0);

    // 没画侧边栏（窄终端）时 `sidebar_zone` 是 `None` → 一律滚消息区
    st.set_sidebar_zone(None);
    st.apply_key(Key::WheelUp(5, 10));
    assert_eq!(st.scroll(), 6, "没有侧边栏时 (5, 10) 也是消息区");
}

/// 点击：只有命中登记过的区域才有动作（区域是渲染期由 `view` 登记的真坐标）
#[test]
fn click_hits_only_registered_areas() {
    let mut st = UiState::new();
    st.clear_clicks();
    st.add_click(ratatui::layout::Rect::new(4, 10, 12, 1), ClickTarget::Model);
    let model_list = Some(Action::Slash(Slash::Model(ModelArg::List)));
    // 区域内（含首列）
    assert_eq!(st.apply_key(Key::Click(4, 10)), model_list);
    // 右边界是开区间：x + width - 1 仍在内
    assert_eq!(st.apply_key(Key::Click(15, 10)), model_list);
    assert_eq!(st.apply_key(Key::Click(16, 10)), None, "右边界外");
    assert_eq!(st.apply_key(Key::Click(4, 11)), None, "下一行");
    // 清掉后同一坐标就不再命中（每帧重登记）
    st.clear_clicks();
    assert_eq!(st.apply_key(Key::Click(4, 10)), None);
}

/// 点面板的某一行 = 高亮到那一行再确认（点哪儿就是选哪儿，不是「确认当前高亮」）
#[test]
fn clicking_a_picker_row_selects_that_row() {
    let mut st = UiState::new();
    st.open_model_picker(model_groups(&[("p", &["model-one", "model-two"])], "p"), "model-one");
    st.clear_clicks();
    st.add_click(
        ratatui::layout::Rect::new(2, 5, 20, 1),
        ClickTarget::PickerRow(0),
    );
    st.add_click(
        ratatui::layout::Rect::new(2, 6, 20, 1),
        ClickTarget::PickerRow(1),
    );
    assert_eq!(
        st.apply_key(Key::Click(5, 6)),
        Some(Action::SwitchModel {
            provider_id: "p".into(),
            model: "model-two".into()
        }),
        "点第二行 = 选第二个"
    );
    assert!(st.picker().is_none(), "确认后面板关闭");
}

/// 设置清单点一行只会展开第二级（不写库）；点越界的行号什么也不做
#[test]
fn clicking_a_settings_row_expands_the_value_picker() {
    let mut st = UiState::new();
    st.open_settings_picker(serde_json::Map::new(), None);
    st.clear_clicks();
    st.add_click(
        ratatui::layout::Rect::new(1, 2, 30, 1),
        ClickTarget::PickerRow(2),
    );
    assert_eq!(st.apply_key(Key::Click(2, 2)), None, "第一级只展开");
    assert!(
        matches!(
            st.picker().map(|p| p.purpose),
            Some(PickerPurpose::SettingValue(_))
        ),
        "应当换成了该行的取值面板"
    );
    // 面板已换成第二级，但旧坐标还在（还没重绘）—— 越界行号不能把面板搞坏
    st.picker_select(99);
    assert!(st.picker().is_some());
}

/// 面板 / 交互开着时点模型名不另开面板（模态，与键盘同一条口径）；
/// 授权面板干脆不接点击（安全闸门）
#[test]
fn clicks_respect_the_modal_panels() {
    let model = ratatui::layout::Rect::new(0, 0, 80, 24);
    let mut st = UiState::new();
    st.open_compress_picker();
    st.clear_clicks();
    st.add_click(model, ClickTarget::Model);
    assert_eq!(st.apply_key(Key::Click(3, 3)), None);

    let mut st = UiState::new();
    push_confirm(&mut st, "r1");
    st.clear_clicks();
    st.add_click(model, ClickTarget::Model);
    assert_eq!(st.apply_key(Key::Click(3, 3)), None);
}

/// transcript 超过上限时从头部丢，且按 id 记的下标不会错位
///
/// 下标错位的症状：正文长到别的消息里 / 工具图标不翻 —— 这类 bug 很难从屏幕上看出来。
#[test]
fn trimming_the_transcript_keeps_indices_consistent() {
    let mut st = UiState::new();
    for i in 0..(TRANSCRIPT_MAX_LINES + 40) {
        st.apply(UiEvent::Notice(format!("n{i}")));
    }
    assert_eq!(st.transcript().len(), TRANSCRIPT_MAX_LINES, "超限要裁剪");
    assert_eq!(st.transcript().last().unwrap().text, "n3039");

    // 工具行仍然能被认出来并原地翻状态
    st.apply(UiEvent::ToolStart {
        id: "t1".into(),
        name: "read_file".into(),
        detail: "a.rs".into(),
    });
    st.apply(UiEvent::ToolDone {
        ok: true,
        chars: 1,
        preview: "ok".into(),
        body: String::new(),
        ui: None,
        ms: None,
    });
    let kinds: Vec<LineKind> = st.transcript().iter().map(|l| l.kind).collect();
    assert!(kinds.contains(&LineKind::ToolOk), "工具行应被翻成成功");
}

/// 上滑加载的历史被钉住（T6）：它不会被下一次 `push` 的裁剪从头部丢掉
#[test]
fn pinned_history_survives_trim() {
    let mut st = UiState::new();
    for i in 0..TRANSCRIPT_MAX_LINES {
        st.push(OutLine::new(LineKind::Notice, format!("old {i}")));
    }
    // 模拟上滑回补：一页历史（`history_lines` 会把这些行置 pinned）
    let mut hist: Vec<OutLine> = (0..5)
        .map(|i| OutLine::new(LineKind::User, format!("hist {i}")))
        .collect();
    for l in &mut hist {
        l.pinned = true;
    }
    st.prepend_transcript(hist);

    // 再来一段新内容 → 触发多次裁剪
    for i in 0..10 {
        st.push(OutLine::new(LineKind::Notice, format!("new {i}")));
    }
    assert_eq!(
        st.transcript().len(),
        TRANSCRIPT_MAX_LINES,
        "裁剪后应回到上限（钉住的行也算在里面）"
    );
    assert!(
        st.transcript().iter().any(|l| l.text == "hist 0"),
        "刚加载的历史不能被裁掉"
    );
    assert!(st.transcript().iter().any(|l| l.text == "new 9"));
}

/// 全是钉住的行时不裁剪、不 panic（宁可不增长，也不能删用户要看的东西）
#[test]
fn all_pinned_transcript_stops_growing_without_panic() {
    let mut st = UiState::new();
    let mut hist: Vec<OutLine> = (0..TRANSCRIPT_MAX_LINES)
        .map(|i| OutLine::new(LineKind::User, format!("h{i}")))
        .collect();
    for l in &mut hist {
        l.pinned = true;
    }
    st.prepend_transcript(hist);
    st.push(OutLine::new(LineKind::Notice, "多出来的一行".to_string()));
    assert_eq!(st.transcript().len(), TRANSCRIPT_MAX_LINES + 1);
    assert!(st.transcript().iter().any(|l| l.text == "h0"));
}

/// 钉住行存在时下标表跟着正确平移（不能因为跳过某些行就算错）
#[test]
fn index_maps_stay_correct_with_pinned_rows() {
    let mut st = UiState::new();
    // 先把一条助手消息放进去（它在裁剪中会被丢，之后重建）
    st.apply(UiEvent::TextDelta {
        message_id: "old".into(),
        delta: "旧".into(),
    });
    for i in 0..(TRANSCRIPT_MAX_LINES - 1) {
        st.push(OutLine::new(LineKind::Notice, format!("n{i}")));
    }
    // 钉住 3 行插到顶部（不能被裁）
    let mut hist: Vec<OutLine> = (0..3)
        .map(|i| OutLine::new(LineKind::User, format!("hist {i}")))
        .collect();
    for l in &mut hist {
        l.pinned = true;
    }
    st.prepend_transcript(hist);
    // 一条新的助手消息在裁剪后仍可原地追加
    st.apply(UiEvent::TextDelta {
        message_id: "m1".into(),
        delta: "开头".into(),
    });
    for i in 0..10 {
        st.apply(UiEvent::Notice(format!("tail{i}")));
    }
    st.apply(UiEvent::TextDelta {
        message_id: "m1".into(),
        delta: "结尾".into(),
    });
    assert!(
        st.transcript()
            .iter()
            .any(|l| l.kind == LineKind::Assistant && l.text == "开头结尾"),
        "按 id 记的位置应指向同一行（不能写到别的行）"
    );
    assert!(st.transcript().iter().any(|l| l.text == "hist 0"));
}

/// 内容一变，选区就失效（T6）：高亮不能指着旧文字
#[test]
fn content_change_invalidates_selection() {
    let mut st = UiState::new();
    st.apply(UiEvent::Notice("hello world".into()));
    st.set_transcript_view(
        ratatui::layout::Rect::new(0, 2, 40, 1),
        vec!["hello world".to_string()],
    );
    st.begin_selection(1, 2);
    st.extend_selection(5, 2);
    assert!(st.selection().is_some(), "拖出非空选区");

    st.apply(UiEvent::Notice("又一行".into()));
    assert!(st.selection().is_none(), "内容变了，选区必须失效");
}

/// 裁剪后正文块的下标仍然指向自己（不能写到别人的行里）
#[test]
fn trimming_keeps_assistant_blocks_addressable() {
    let mut st = UiState::new();
    st.apply(UiEvent::TextDelta {
        message_id: "m1".into(),
        delta: "开头".into(),
    });
    for i in 0..(TRANSCRIPT_MAX_LINES + 10) {
        st.apply(UiEvent::Notice(format!("n{i}")));
    }
    // 老块已被裁掉：增量不会 panic，也不会写到错误位置
    st.apply(UiEvent::TextDelta {
        message_id: "m2".into(),
        delta: "新消息".into(),
    });
    assert_eq!(st.transcript().last().unwrap().text, "新消息");
}

// ==================== 无会话首页 ====================

/// 首页只在 transcript **全空**时出现：任何一条内容（提示 / 错误 / 消息 / 历史）都把它顶掉
#[test]
fn landing_is_only_while_the_transcript_is_empty() {
    let mut st = UiState::new();
    assert!(st.landing());
    st.apply(UiEvent::Notice("提示".into()));
    assert!(!st.landing(), "提示也算内容");

    let mut st = UiState::new();
    st.apply(UiEvent::SessionChanged {
        session_id: "s".into(),
        title: "t".into(),
        model: "m".into(),
        workspace: "w".into(),
        messages: 0,
    });
    assert!(st.landing(), "会话元信息不是内容，首页照旧");
}

// ==================== 命令补全 ====================

/// 敲 `/` 弹出候选；过滤；Tab 采纳
#[test]
fn typing_a_slash_opens_completion_and_tab_accepts() {
    let mut st = UiState::new();
    assert!(!st.completion_open(), "空输入不弹");
    keys(&mut st, "/");
    assert_eq!(
        cmd_names(&st).len(),
        crate::tui::commands::COMPLETIONS.len()
    );
    keys(&mut st, "he");
    assert_eq!(cmd_names(&st), vec!["help", "theme"], "`theme` 里含 `he`（子串档）");

    // ↑↓ 把高亮移到 `help` 再采纳（子串档排在后面，`help` 仍是第一项）
    st.apply_key(Key::Tab);
    assert_eq!(st.input(), "/help ", "Tab 应补成完整命令（并留一个空格）");
    assert_eq!(st.cursor(), 6);
    assert!(!st.completion_open(), "补完之后浮层自动收起");
}

/// ↑↓ 在候选里移动（两端不回绕），Tab 采纳高亮项
#[test]
fn completion_selection_moves_and_accepts() {
    let mut st = UiState::new();
    keys(&mut st, "/");
    st.apply_key(Key::Down);
    assert_eq!(st.completion_index(cmd_names(&st).len()), 1);
    // 已经在最后一项时再按 ↓ 不越界（按候选数循环，加命令/文件候选时用例不用改）
    for _ in 0..cmd_names(&st).len() {
        st.apply_key(Key::Down);
    }
    let last = cmd_names(&st).len() - 1;
    assert_eq!(st.completion_index(cmd_names(&st).len()), last);
    st.apply_key(Key::Tab);
    let want = format!("/{} ", crate::tui::commands::COMPLETIONS[last].name);
    assert_eq!(st.input(), want);
}

/// 回车：命令没敲全 → 采纳补全（不提交）；敲全了 → 执行
#[test]
fn enter_completes_a_partial_command_but_runs_a_complete_one() {
    let mut st = UiState::new();
    keys(&mut st, "/he");
    assert_eq!(st.apply_key(Key::Enter), None, "半截命令不该发出去");
    assert_eq!(st.input(), "/help ");

    // 敲全了：回车就是执行（否则完整命令永远发不出去）
    let mut st = UiState::new();
    keys(&mut st, "/help");
    assert!(st.completion_open(), "敲全时浮层也在");
    assert_eq!(st.apply_key(Key::Enter), Some(Action::Slash(Slash::Help)));
}

/// Esc 只关浮层：不退出、不删输入、不触发取消
#[test]
fn escape_only_closes_the_completion_popup() {
    let mut st = UiState::new();
    keys(&mut st, "/st");
    assert_eq!(st.apply_key(Key::Esc), None);
    assert!(!st.completion_open());
    assert!(!st.should_quit);
    assert_eq!(st.input(), "/st", "输入内容不动");
    // 再打字就重新弹（否则用户会以为补全坏了）
    keys(&mut st, "a");
    assert!(st.completion_open());
}

/// 普通提问里的 `/` （路径 / 网址）不弹浮层，回车照常提交
#[test]
fn slashes_inside_a_prompt_do_not_open_the_popup() {
    let mut st = UiState::new();
    keys(&mut st, "看看 E:/code/a 和 b/c");
    assert!(!st.completion_open());
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::Submit("看看 E:/code/a 和 b/c".into()))
    );
}

/// 交互面板开着时不弹补全（按键归面板，浮层只会遮挡）
#[test]
fn completion_is_suppressed_while_a_dialog_is_open() {
    let mut st = UiState::new();
    keys(&mut st, "/st");
    push_confirm(&mut st, "r1");
    assert!(!st.completion_open(), "授权面板接管时不该同时弹补全");
}

// ==================== 会话切换（`/sessions`） ====================

/// 两条候选：第二条是当前会话（面板应该从它开始高亮）
fn session_choices() -> Vec<SessionChoice> {
    vec![
        SessionChoice {
            id: "s-old".into(),
            label: "旧的对话 | 3 分钟前 | m1".into(),
            title: "旧的对话".into(),
            current: false,
        },
        SessionChoice {
            id: "s-cur".into(),
            label: "当前的 | 刚刚 | m1 | 当前".into(),
            title: "当前的".into(),
            current: true,
        },
    ]
}

/// `/sessions` 自己不开面板（清单要读库，是异步的）：回车只发出动作，等 `SessionChoices` 回来
#[test]
fn sessions_command_asks_for_the_list_then_opens_the_picker() {
    let mut st = UiState::new();
    keys(&mut st, "/sessions");
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::Slash(Slash::Sessions(SessionArg::Pick)))
    );
    assert!(st.picker().is_none(), "清单还没到，先不开面板");

    st.apply(UiEvent::SessionChoices(session_choices()));
    let p = st.picker().expect("清单到了就打开面板");
    assert_eq!(p.purpose, PickerPurpose::Sessions);
    assert_eq!(p.list.items().len(), 2);
    assert_eq!(p.list.index(), Some(1), "初始高亮当前会话");
    assert!(p.list.items()[0].label.contains("旧的对话"));

    // Enter → 切换动作（**不**回显「→ …」：成功后 transcript 会被整块换掉）
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::SwitchSession("s-cur".into()))
    );
    assert!(st.picker().is_none());
    assert!(!st.transcript().iter().any(|l| l.text.starts_with("→ ")));
}

/// ↑↓ 选到另一条；Esc 取消（结果文案要说清取消的是「切换会话」）
#[test]
fn sessions_picker_moves_and_esc_cancels_the_switch() {
    let mut st = UiState::new();
    keys(&mut st, "/sessions");
    st.apply_key(Key::Enter);
    st.apply(UiEvent::SessionChoices(session_choices()));
    assert_eq!(st.apply_key(Key::Up), None);
    assert_eq!(st.picker().unwrap().list.index(), Some(0));
    assert_eq!(st.apply_key(Key::Esc), None);
    assert!(st.picker().is_none());
    assert!(
        st.transcript().iter().any(|l| l.text == "→ 已取消切换会话"),
        "取消文案要说清是切换会话: {:?}",
        st.transcript()
    );
    // 面板关着时 Esc 不再退出（空闲 Esc 不退出）
    assert!(!st.should_quit);
}

/// 库里没有会话（或都读不到）：直接说清楚，不弹一个只能 Esc 的空白面板
#[test]
fn empty_session_list_says_so_instead_of_opening_an_empty_panel() {
    let mut st = UiState::new();
    st.apply(UiEvent::SessionChoices(Vec::new()));
    assert!(st.picker().is_none(), "空清单不弹面板");
    assert_eq!(st.transcript().len(), 1);
    assert_eq!(st.transcript()[0].kind, LineKind::Notice);
    assert!(st.transcript()[0].text.contains("还没有其它会话"));
}

/// 带 id 直切（`/sessions <id>`）：走命令通道，不动面板
#[test]
fn sessions_with_an_id_switches_without_a_panel() {
    let mut st = UiState::new();
    keys(&mut st, "/sessions s-old");
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::Slash(Slash::Sessions(SessionArg::Switch(
            "s-old".into()
        ))))
    );
    assert!(st.picker().is_none());
}

/// 切过去之后 transcript **整块换成**新会话：旧内容、工具/正文记账、滚动位置全要清干净
#[test]
fn opening_another_session_replaces_the_transcript() {
    let mut st = UiState::new();
    keys(&mut st, "旧会话的问题");
    st.apply_key(Key::Enter);
    st.apply(UiEvent::TextDelta {
        message_id: "m1".into(),
        delta: "旧会话的回答".into(),
    });
    st.apply(UiEvent::ToolStart {
        id: "t1".into(),
        name: "read_file".into(),
        detail: "a.rs".into(),
    });
    st.apply_key(Key::PageUp);
    assert!(st.transcript().len() >= 3);

    st.apply(UiEvent::SessionOpened {
        history: vec![
            OutLine::new(LineKind::User, "上次的问题"),
            OutLine::new(LineKind::Assistant, "上次的回答"),
        ],
        has_more: false,
    });
    assert_eq!(st.transcript().len(), 2, "旧内容一条不留");
    assert_eq!(
        st.transcript()[0].kind,
        LineKind::User,
        "历史消息保留真实角色（不再统一压成 History）"
    );
    assert!(st.following(), "滚动位置回到底部");

    // 记账已清：新的工具结果不会写到旧行上（只追加一行结果摘要）
    st.apply(UiEvent::ToolDone {
        ok: true,
        chars: 1,
        preview: "ok".into(),
        body: String::new(),
        ui: None,
        ms: None,
    });
    assert_eq!(st.transcript().last().unwrap().kind, LineKind::ToolOutput);
    // 正文块也重新认：`m1` 不再指向旧 transcript 的下标
    st.apply(UiEvent::TextDelta {
        message_id: "m1".into(),
        delta: "新会话的回答".into(),
    });
    assert_eq!(st.transcript().last().unwrap().text, "新会话的回答");
}

/// 切到一条**没有消息**的会话：回到无会话首页（与 `/new` 同一条视觉约定）
#[test]
fn opening_an_empty_session_returns_to_the_landing_screen() {
    let mut st = UiState::new();
    keys(&mut st, "hi");
    st.apply_key(Key::Enter);
    assert!(!st.landing());
    st.apply(UiEvent::SessionOpened {
        history: Vec::new(),
        has_more: false,
    });
    assert!(st.landing(), "新会话没有内容 → 首页");
}

// ==================== 文件补全（`@`） ====================

fn file_index() -> Vec<String> {
    vec![
        "src-tauri/virlen-cli/src/tui/app.rs".into(),
        "src-tauri/virlen-cli/src/main.rs".into(),
        "README.md".into(),
    ]
}

/// `@` 弹文件浮层，Tab 补成 `@路径 `（不自动发问）
#[test]
fn at_sign_opens_file_completion_and_tab_inserts_the_path() {
    let mut st = UiState::new();
    st.apply(UiEvent::FileIndex(file_index()));
    assert!(!st.completion_open(), "空输入不弹");

    keys(&mut st, "看看 @app");
    let items = st.completion_items();
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(items[0].insert_text(), "@src-tauri/virlen-cli/src/tui/app.rs");

    st.apply_key(Key::Tab);
    assert_eq!(
        st.input(),
        "看看 @src-tauri/virlen-cli/src/tui/app.rs ",
        "补全只插路径 + 空格，不替用户提交"
    );
    assert!(!st.completion_open(), "补完自动收起");
}

/// 索引还没下来（启动扫描中）时 `@` **不弹空浮层**，回车照常当普通文本提交
#[test]
fn file_completion_stays_quiet_until_the_index_arrives() {
    let mut st = UiState::new();
    keys(&mut st, "@app");
    assert!(!st.completion_open());
    assert_eq!(st.apply_key(Key::Enter), Some(Action::Submit("@app".into())));
}

/// 邮件地址里的 `@`（前面不是空白）不触发文件补全
#[test]
fn email_at_sign_does_not_open_file_completion() {
    let mut st = UiState::new();
    st.apply(UiEvent::FileIndex(file_index()));
    keys(&mut st, "写邮件给 a@b.com");
    assert!(!st.completion_open());
}

// ==================== `/copy` ====================

/// `/copy` 不走异步侧：状态机只把文本放进待写队列，回显由 IO 完成方回灌
#[test]
fn copy_hands_the_text_to_the_tui_thread() {
    let mut st = UiState::new();
    st.apply(UiEvent::AssistantContent {
        message_id: "m1".into(),
        content: "答案正文".into(),
    });
    keys(&mut st, "/copy");
    assert_eq!(st.apply_key(Key::Enter), None, "/copy 不产生异步动作");
    // 排队时**不许**先写「已复制」：能不能写进剪贴板还不知道
    assert!(st
        .transcript()
        .iter()
        .all(|l| !l.text.contains("已复制") && !l.text.contains("OSC52")));
    assert_eq!(copied(&mut st), "答案正文");
    assert!(st.take_clipboard().is_none(), "取走之后就空了（不会重发）");
    assert!(
        st.transcript()
            .iter()
            .any(|l| l.text.contains("已复制最后一条回复")),
        "回显要写清复制了什么: {:?}",
        st.transcript()
    );
}

/// 实时输出尾部：超过上限只留**尾部**（且不能把中文割成乱码）——
/// 超限时的裁剪是头部 `drain`，字符边界要保证
#[test]
fn tool_tail_keeps_the_tail_and_cuts_on_char_boundaries() {
    let mut st = UiState::new();
    st.apply(UiEvent::ToolStart {
        id: "t1".into(),
        name: "execute_command".into(),
        detail: "ls".into(),
    });
    // 中文 chunk：字节 ≠ 字符，按字节切会直接 panic（`drain` 的参数必须是边界）
    for _ in 0..5 {
        st.apply(UiEvent::ToolOutput {
            chunk: "中文输出".repeat(500),
        });
    }
    let tail = st.tool_tail();
    assert_eq!(tail.chars().count(), TOOL_TAIL_MAX, "超限只留尾部这么多字");
    assert!(tail.ends_with("中文输出"), "留下的是**尾部**（最新输出）: {tail:?}");
    assert!(!tail.contains('\u{fffd}'), "不能切在字符中间");
}

/// `/copy all` 超过 OSC52 载荷上限时**截断并说明**（不能默默发一条终端会丢的序列）
#[test]
fn copy_all_is_capped_and_says_so() {
    let mut st = UiState::new();
    // 造一段超限的 long 会话（每行 1000 字 × 200 行 ≈ 200k 字）
    let long = "字".repeat(1000);
    for i in 0..200 {
        st.apply(UiEvent::AssistantContent {
            message_id: format!("m{i}"),
            content: long.clone(),
        });
    }
    keys(&mut st, "/copy all");
    st.apply_key(Key::Enter);
    let job = st.take_clipboard().expect("要真的放进待写队列");
    assert_eq!(job.text.chars().count(), 100_000, "超出上限只拷前 10 万字");
    assert!(
        job.total > 200_000,
        "原文长度要一起带下去（回显要说差多少），实际 {}",
        job.total
    );
    // 回灌（原生写入成功）后才出现回显：必须同时点明**写进去了多少**与**原文多长**
    st.apply(UiEvent::CopyResult {
        chars: job.text.chars().count(),
        total: job.total,
        outcome: CopyOutcome::Native,
        report: job.report,
    });
    assert!(
        st.transcript().iter().any(|l| {
            l.text.contains("100000 字符") && l.text.contains("原文 ")
                && l.text.contains("字符已截断")
        }),
        "必须告诉用户被截断了: {:?}",
        st.transcript().iter().map(|l| &l.text).collect::<Vec<_>>()
    );
}

/// `/copy id` 复制会话 id（要拿去续连 / 贴给别人）
#[test]
fn copy_id_takes_the_full_session_id() {
    let mut st = UiState::new();
    st.apply(UiEvent::SessionChanged {
        session_id: "1f2e3d4c-aa11".into(),
        title: "t".into(),
        model: "m".into(),
        workspace: "w".into(),
        messages: 0,
    });
    keys(&mut st, "/copy id");
    st.apply_key(Key::Enter);
    assert_eq!(copied(&mut st), "1f2e3d4c-aa11");
}

/// 没东西可复制时只说一句，不往剪贴板里塞空串（否则用户会粘出一声不响）
#[test]
fn copy_with_nothing_to_copy_says_so() {
    let mut st = UiState::new();
    keys(&mut st, "/copy");
    st.apply_key(Key::Enter);
    assert!(st.take_clipboard().is_none());
    assert!(st
        .transcript()
        .iter()
        .any(|l| l.text.contains("没有可复制的内容")));
}

// ==================== `/model` 面板 ====================

/// `/model` 自己不开面板（清单由 `app` 从 Resources 读好下发）；到了之后初始高亮当前模型
#[test]
fn model_command_opens_a_picker_and_switching_emits_an_action() {
    let mut st = UiState::new();
    keys(&mut st, "/model");
    assert_eq!(st.apply_key(Key::Enter), Some(Action::Slash(Slash::Model(crate::tui::commands::ModelArg::List))));
    assert!(st.picker().is_none(), "清单还没到，先不开面板");

    st.apply(UiEvent::ModelChoices {
        groups: model_groups(&[("p", &["a-model", "b-model"])], "p"),
        current: "a-model".into(),
    });
    let p = st.picker().expect("清单到了就打开面板");
    assert_eq!(p.purpose, PickerPurpose::Model);
    assert_eq!(p.list.index(), Some(0), "初始高亮当前模型");
    assert!(
        p.list.items()[0].label.contains("当前"),
        "{:?}",
        p.list.items()[0].label
    );

    // 移到下一项再回车 → 切换动作（回显交给 app，它才知道校验结果）
    st.apply_key(Key::Down);
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::SwitchModel {
            provider_id: "p".into(),
            model: "b-model".into()
        })
    );
    assert!(st.picker().is_none());
}

/// Provider 没配模型：不弹空白面板，直接说清楚
#[test]
fn empty_model_list_says_so_instead_of_opening_an_empty_panel() {
    let mut st = UiState::new();
    st.apply(UiEvent::ModelChoices {
        groups: Vec::new(),
        current: "a".into(),
    });
    assert!(st.picker().is_none());
    assert!(st
        .transcript()
        .iter()
        .any(|l| l.text.contains("没有可选模型")));
}

// ==================== `/usage` ====================

/// `/usage` 走命令通道（读账本要异步），带 `all` 时范围变成全部会话
#[test]
fn usage_command_goes_through_the_slash_channel() {
    let mut st = UiState::new();
    keys(&mut st, "/usage");
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::Slash(Slash::Usage(UsageArg::Session)))
    );
    let mut st = UiState::new();
    keys(&mut st, "/usage all");
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::Slash(Slash::Usage(UsageArg::All)))
    );
    // 认不出的范围不去读库（逐层报错，不猜）
    let mut st = UiState::new();
    keys(&mut st, "/usage 全部");
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::Slash(Slash::Usage(UsageArg::Invalid(
            "全部".into()
        ))))
    );
}

// ==================== 输入历史（脉进程） ====================

/// 启动时灌进来的历史能用 ↑ 翻到，且新提交的接在后面
#[test]
fn seeded_history_is_reachable_with_the_up_arrow() {
    let mut st = UiState::new();
    st.seed_history(vec!["更早的问题".into(), "上次的问题".into()]);
    st.apply_key(Key::Up);
    assert_eq!(st.input(), "上次的问题", "↑ 从最近一条开始往回翻");
    st.apply_key(Key::Up);
    assert_eq!(st.input(), "更早的问题");
    st.apply_key(Key::Down);
    assert_eq!(st.input(), "上次的问题");
    st.apply_key(Key::Down);
    assert_eq!(st.input(), "", "回到底部 = 恢复草稿（这里是空）");

    // 新提交的接在历史尾部（与磁盘历史同一条链）
    keys(&mut st, "新的问题");
    st.apply_key(Key::Enter);
    st.apply(UiEvent::RunFinished {
        ok: true,
        error: None,
        elapsed_ms: 1,
    });
    st.apply_key(Key::Up);
    assert_eq!(st.input(), "新的问题");
}

// ==================== `/settings` 面板 ====================

/// 快照的构造（库里的键 → JSON；空对象 = 什么也没写过）
fn snapshot(v: serde_json::Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

/// `/settings` 自己不开面板（要读库）：回车只发出动作，等快照回来才弹
#[test]
fn settings_command_asks_for_the_snapshot_then_opens_the_panel() {
    let mut st = UiState::new();
    keys(&mut st, "/settings");
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::Slash(Slash::Settings(SettingsArg::List)))
    );
    assert!(st.picker().is_none(), "快照还没到，先不开面板");

    st.apply(UiEvent::Settings {
        values: snapshot(json!({ "sandboxMode": "off" })),
        focus: None,
    });
    let p = st.picker().expect("快照到了就打开面板");
    assert_eq!(p.purpose, PickerPurpose::Settings);
    assert_eq!(
        p.list.items().len(),
        crate::session_rt::SETTINGS.len(),
        "每一项都要有一行（少一行就等于那一项改不了）"
    );
    // 每行自带当前值；库里没写过的标「默认」，写过的不标
    let rows: Vec<&str> = p.list.items().iter().map(|o| o.label.as_str()).collect();
    assert!(rows[0].contains("上下文窗口"), "{rows:?}");
    assert!(rows[0].contains("（默认）"), "{rows:?}");
    let sandbox = rows.iter().find(|r| r.contains("沙盒模式")).unwrap();
    assert!(sandbox.contains("off 裸跑"), "{sandbox}");
    assert!(!sandbox.contains("默认"), "写过的不该标默认: {sandbox}");
}

/// 两级面板：回车展开取值 → 回车发出写库动作（不在这里回显，等 `app` 写完再说）
#[test]
fn settings_panel_edits_one_key_and_returns_the_value() {
    let mut st = UiState::new();
    st.apply(UiEvent::Settings {
        values: Map::new(),
        focus: None,
    });
    // 移到「沙盒模式」（0 上下文窗口 / 1 上下文阈值 / 2 默认压缩方式 / 3 沙盒模式）
    st.apply_key(Key::Down);
    st.apply_key(Key::Down);
    st.apply_key(Key::Down);
    assert_eq!(st.apply_key(Key::Enter), None, "第一级只展开第二级");

    let p = st.picker().expect("第二级面板");
    assert_eq!(p.purpose, PickerPurpose::SettingValue("sandboxMode"));
    assert_eq!(p.list.index(), Some(0), "初始高亮当前生效值（默认 on）");
    assert!(
        p.list.items()[0].label.contains("当前"),
        "{:?}",
        p.list.items()[0].label
    );

    // 移到「off 裸跑」：on / readonly / off
    st.apply_key(Key::Down);
    st.apply_key(Key::Down);
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::SetSetting {
            key: "sandboxMode".into(),
            value: json!("off")
        })
    );
    assert!(st.picker().is_none(), "选中后关面板（写库结果由 app 回显并重开）");
}

/// 库里已经写过的值要在候选里高亮（而不是总停在第一项）
#[test]
fn value_panel_highlights_the_value_from_the_database() {
    let mut st = UiState::new();
    st.apply(UiEvent::Settings {
        values: snapshot(json!({ "contextWindowTokens": 128000 })),
        focus: None,
    });
    st.apply_key(Key::Enter); // 第一行 = 上下文窗口
    let p = st.picker().expect("取值面板");
    assert_eq!(p.purpose, PickerPurpose::SettingValue("contextWindowTokens"));
    // 32k / 64k / 128k → 下标 2
    assert_eq!(p.list.index(), Some(2));
    assert!(
        p.list.items()[2].label.contains("128k"),
        "{:?}",
        p.list.items()[2]
    );
}

/// 第二级按 Esc 退回清单（且**不**往消息区写东西：来回按 Esc 不该把屏幕刷满）
#[test]
fn escaping_the_value_panel_goes_back_to_the_list_quietly() {
    let mut st = UiState::new();
    st.apply(UiEvent::Settings {
        values: Map::new(),
        focus: Some("contextCompressMode".into()),
    });
    assert_eq!(st.picker().unwrap().list.index(), Some(2), "focus 把高亮停在刚改的那项");
    st.apply_key(Key::Enter);
    assert_eq!(
        st.picker().unwrap().purpose,
        PickerPurpose::SettingValue("contextCompressMode")
    );

    let before = st.transcript().len();
    assert_eq!(st.apply_key(Key::Esc), None);
    assert_eq!(st.picker().unwrap().purpose, PickerPurpose::Settings);
    assert_eq!(st.transcript().len(), before, "退回清单不该写回显");

    // 清单再按 Esc 才真的关掉（并回一句「已关闭设置」）
    st.apply_key(Key::Esc);
    assert!(st.picker().is_none());
    assert!(
        st.transcript().iter().any(|l| l.text == "→ 已关闭设置"),
        "{:?}",
        st.transcript()
    );
}

/// 直写形式：回车把「键 + 值」原样交给 `app`（校验 / 落库都在它那一侧）
#[test]
fn settings_with_a_key_and_value_goes_through_the_slash_channel() {
    let mut st = UiState::new();
    keys(&mut st, "/settings sandboxMode off");
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::Slash(Slash::Settings(SettingsArg::Set {
            key: "sandboxMode".into(),
            value: "off".into()
        })))
    );
    assert!(st.picker().is_none(), "直写不弹面板");

    // 只给键：也不能当成「列清单」（用户以为自己改了）
    let mut st = UiState::new();
    keys(&mut st, "/settings sandboxMode");
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::Slash(Slash::Settings(SettingsArg::MissingValue(
            "sandboxMode".into()
        ))))
    );
    assert!(st.picker().is_none());
}

// ==================== 模型面板：分组 / 折叠 / 搜索 ====================

/// 两个 Provider 时：只展开当前那一组，高亮当前模型；搜到的（即使组折叠）也能选中
#[test]
fn model_picker_groups_by_provider_and_collapses_the_others() {
    let mut st = UiState::new();
    st.apply(UiEvent::ModelChoices {
        groups: model_groups(&[("p1", &["a1", "a2"]), ("p2", &["b1", "b2"])], "p1"),
        current: "a2".into(),
    });
    let p = st.picker().expect("应开面板");
    assert!(p.list.has_groups());
    assert_eq!(p.list.groups().len(), 2);
    assert_eq!(p.list.index(), Some(1), "高亮当前模型（a2）");
    // p2 整组默认折叠 → 它的候选不可达，但**分组头**走得到
    assert!(!p.list.is_collapsed(0));
    assert!(p.list.is_collapsed(1));
    st.apply_key(Key::Down);
    assert_eq!(
        st.picker().unwrap().list.cursor(),
        Some(PanelRow::Group(1)),
        "↓ 能停在 p2 的分组头上（折叠组里的模型走不到）"
    );
    assert_eq!(st.picker().unwrap().list.index(), None, "分组头上没有选中项");
    // 回车 = 展开，不是切换模型
    assert_eq!(st.apply_key(Key::Enter), None, "分组头回车是展开");
    let p = st.picker().expect("面板不关");
    assert!(!p.list.is_collapsed(1), "回车把 p2 展开了");
    assert_eq!(p.list.rows().len(), 6, "两组都展开：两个头 + 四个模型");

    // 搜索忽略折叠：输 p2 的组名 → 它的两个模型出现且可选
    for c in "p2".chars() {
        st.apply_key(Key::Char(c));
    }
    let p = st.picker().expect("搜索不关面板");
    assert_eq!(p.list.rows().len(), 3, "分组头 + 两个模型");
    assert_eq!(p.list.index(), Some(2), "高亮自愈到第一条命中项（b1）");
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::SwitchModel {
            provider_id: "p2".into(),
            model: "b1".into()
        }),
        "跳 Provider 的切换必须带上 provider_id"
    );
}

/// 分组头是**键盘可达**的：↑/↓ 能停在头上，←/→ 与回车都能折叠 / 展开
#[test]
fn arrows_toggle_the_group_under_the_cursor() {
    let mut st = UiState::new();
    st.apply(UiEvent::ModelChoices {
        groups: model_groups(&[("p1", &["a1"]), ("p2", &["b1"])], "p1"),
        current: "a1".into(),
    });
    // ↓ 一次：a1（唯一可见项）→ p2 的分组头
    st.apply_key(Key::Down);
    assert_eq!(st.picker().unwrap().list.cursor(), Some(PanelRow::Group(1)));
    st.apply_key(Key::Right);
    assert!(!st.picker().unwrap().list.is_collapsed(1), "→ 展开");
    assert_eq!(
        st.picker().unwrap().list.cursor(),
        Some(PanelRow::Group(1)),
        "展开不动光标（在头上，↓ 才进组）"
    );
    st.apply_key(Key::Left);
    assert!(st.picker().unwrap().list.is_collapsed(1), "← 收起");
    // 折叠后回车仍然是「展开」，不会选中看不见的 b1
    assert_eq!(st.apply_key(Key::Enter), None);
    assert!(!st.picker().unwrap().list.is_collapsed(1));
}

/// 点分组头 = 折叠 / 展开（不关面板、不选东西）
#[test]
fn clicking_a_group_header_toggles_the_group() {
    let mut st = UiState::new();
    st.apply(UiEvent::ModelChoices {
        groups: model_groups(&[("p1", &["a1"]), ("p2", &["b1"])], "p1"),
        current: "a1".into(),
    });
    st.clear_clicks();
    st.add_click(
        ratatui::layout::Rect::new(2, 7, 20, 1),
        ClickTarget::PickerGroup(1),
    );
    assert_eq!(st.apply_key(Key::Click(5, 7)), None, "折叠不是选择");
    let p = st.picker().expect("面板不关");
    assert!(!p.list.is_collapsed(1), "再点一下展开");
    // 折起来再点一次
    st.apply_key(Key::Click(5, 7));
    assert!(st.picker().unwrap().list.is_collapsed(1));
}

/// 非可过滤面板里普通字符仍然不参与（fail-closed 没被搜索功能放宽）
#[test]
fn only_filterable_panels_take_letter_keys() {
    let mut st = UiState::new();
    st.open_compress_picker();
    st.apply_key(Key::Char('r'));
    assert!(st.input().is_empty(), "压缩面板里的字符不能落进输入框");
    assert_eq!(st.picker().unwrap().list.query(), "");
}

// ==================== 推理强度面板 ====================

/// `/effort` 不带参数 → 弹面板；带档位 / `default` → 直接发 `Action::SetEffort`
#[test]
fn effort_command_opens_the_panel_or_emits_the_action() {
    let mut st = UiState::new();
    st.apply(UiEvent::ReasoningEffort {
        current: Some("high".into()),
        default: "medium".into(),
        levels: vec!["low".into(), "medium".into(), "high".into()],
    });
    // 不带参数：只开面板，不产生动作
    keys(&mut st, "/effort");
    assert_eq!(st.apply_key(Key::Enter), None);
    let p = st.picker().expect("应开强度面板");
    assert_eq!(p.list.index(), Some(3), "高亮当前覆盖（high 在第三档）");
    st.apply_key(Key::Esc);

    // 带档位：直写（不弹面板）
    keys(&mut st, "/effort low");
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::SetEffort(Some("low".into())))
    );
    assert!(st.picker().is_none());

    // default：清掉覆盖
    keys(&mut st, "/effort default");
    assert_eq!(st.apply_key(Key::Enter), Some(Action::SetEffort(None)));
}

/// 点输入块的「强度」→ 面板列出「默认 + 各档位」，选中发出 `Action::SetEffort`
#[test]
fn effort_picker_lists_levels_and_emits_an_action() {
    let mut st = UiState::new();
    st.apply(UiEvent::ReasoningEffort {
        current: None,
        default: "medium".into(),
        levels: vec!["low".into(), "medium".into(), "high".into()],
    });
    st.clear_clicks();
    st.add_click(ratatui::layout::Rect::new(4, 12, 10, 1), ClickTarget::Effort);
    assert_eq!(st.apply_key(Key::Click(5, 12)), None, "点强度只开面板");
    let p = st.picker().expect("应开强度面板");
    assert_eq!(p.purpose, PickerPurpose::Effort);
    assert_eq!(p.list.items().len(), 4, "默认 + 三个档位");
    assert_eq!(p.list.index(), Some(0), "没设覆盖 → 高亮「默认」");
    assert!(
        p.list.items()[0].label.contains("medium"),
        "默认要标出生效值"
    );

    // 默认 / 低 / 中 / 高 → 选「高」
    st.apply_key(Key::Down);
    st.apply_key(Key::Down);
    st.apply_key(Key::Down);
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::SetEffort(Some("high".into())))
    );
}

/// Provider 没声明档位：不开空面板，说清楚去哪里配
#[test]
fn effort_without_levels_explains_instead_of_opening_a_panel() {
    let mut st = UiState::new();
    st.apply(UiEvent::ReasoningEffort {
        current: None,
        default: String::new(),
        levels: Vec::new(),
    });
    st.clear_clicks();
    st.add_click(ratatui::layout::Rect::new(4, 12, 10, 1), ClickTarget::Effort);
    assert_eq!(st.apply_key(Key::Click(5, 12)), None);
    assert!(st.picker().is_none(), "不许弹一个只能 Esc 的空面板");
    assert!(
        st.transcript()
            .iter()
            .any(|l| l.text.contains("reasoningEffortList")),
        "{:?}",
        st.transcript()
    );
}

// ==================== 历史分页（上滑回补） ====================

/// 行缓存按**视觉行**切片：偏移落在哪一行、切片里还要跳过几行，都得对
///
/// 它是「只画屏幕那几十行」的全部机制：算错一行 → 滚动位置整体偏一行（或底部差一行空白）。
#[test]
fn the_row_cache_slices_by_visual_rows() {
    fn flat(line: &ratatui::text::Line<'_>) -> String {
        line.spans.iter().map(|s| s.content.as_ref()).collect()
    }
    let mut st = UiState::new();
    for i in 1..=5 {
        st.apply(UiEvent::Notice(format!("第 {i} 行")));
    }
    let cache = st.transcript_rows(40);
    assert_eq!(cache.total(), 5, "5 行短提示 = 5 个视觉行");

    let (lines, skip) = cache.slice(0, 2);
    assert_eq!(skip, 0);
    assert!(flat(&lines[0]).ends_with("第 1 行"), "{}", flat(&lines[0]));

    // 从第 3 个视觉行开始（正好落在行边界上）→ 从「第 4 行」开始、不需要行内偏移
    let (lines, skip) = cache.slice(3, 2);
    assert_eq!(skip, 0);
    assert!(flat(&lines[0]).ends_with("第 4 行"), "{}", flat(&lines[0]));

    // 折行超过一行时：偏移落在第一行的第二视觉行 → 同一逻辑行 + 行内跳过 1
    let mut long = UiState::new();
    long.apply(UiEvent::Notice(
        "这一行足够长，会在窄宽度下折成好几行，用来验证行内偏移".repeat(4),
    ));
    let cache = long.transcript_rows(30);
    assert!(cache.total() > 3, "窄宽度下应该折成多行");
    let (lines, skip) = cache.slice(1, 2);
    assert_eq!(skip, 1, "行内偏移要算回来");
    assert_eq!(lines.len(), 1, "还在同一逻行里");
}

/// 滑到最顶上还要继续往上 → 只要**一页**更早的（加载中不重复要）
#[test]
fn reaching_the_top_asks_for_older_history_once() {
    let mut st = UiState::new();
    st.apply(UiEvent::SessionOpened {
        history: vec![OutLine::new(LineKind::User, "最新的一问")],
        has_more: true,
    });
    st.set_view_rows(10);
    // 上界由渲染期下发（这里直接给：内容比视口高 20 行）
    st.clamp_scroll(20);
    assert_eq!(st.take_history_request(), None, "还没滑过就不该要");

    st.apply_key(Key::WheelUp(0, 5));
    assert_eq!(st.scroll(), 3);
    assert_eq!(st.take_history_request(), None, "中间位置不要");

    // 继续往上滑到顶（及过一点：状态机不猜高度，收敛在 view 侧）
    for _ in 0..7 {
        st.apply_key(Key::WheelUp(0, 5));
    }
    assert_eq!(st.scroll(), 24);
    assert_eq!(st.take_history_request(), Some(Action::LoadOlderHistory));
    assert!(st.history_loading(), "发出后进入加载中");
    assert_eq!(st.take_history_request(), None, "一页在路上时不重复要");

    // 回来一页：解除加载中，且上面还有 → 可以继续要
    st.apply(UiEvent::HistoryPrepended {
        lines: vec![OutLine::new(LineKind::User, "更早的一问")],
        more: true,
    });
    assert!(!st.history_loading());
    assert!(st.history_more());
    assert_eq!(st.transcript()[0].text, "更早的一问", "插到顶部");

    // 空一页（到底了 / 读失败）→ 开关关掉，不能变成「一直请求、一直空页」
    st.apply(UiEvent::HistoryPrepended {
        lines: Vec::new(),
        more: true,
    });
    assert!(!st.history_more());
    assert_eq!(st.take_history_request(), None);
}

/// 前插历史不能把「按 id 记的绝对下标」挤错：正文增量/工具行必须仍写到原来那一行
#[test]
fn prepending_history_keeps_the_streaming_indices() {
    let mut st = UiState::new();
    st.apply(UiEvent::SessionOpened {
        history: vec![OutLine::new(LineKind::User, "上半场")],
        has_more: true,
    });
    st.apply(UiEvent::TextDelta {
        message_id: "m1".into(),
        delta: "回答".into(),
    });
    st.apply(UiEvent::ToolStart {
        id: "t1".into(),
        name: "read_file".into(),
        detail: "a.rs".into(),
    });
    let before = st.transcript().len();

    st.apply(UiEvent::HistoryPrepended {
        lines: vec![
            OutLine::new(LineKind::User, "更早的一问"),
            OutLine::new(LineKind::Assistant, "更早的一答"),
        ],
        more: false,
    });
    assert_eq!(st.transcript().len(), before + 2);
    assert_eq!(st.transcript()[0].text, "更早的一问", "插到顶部");

    // 正文块仍指向原来那一条（下标整体右移了 2）
    st.apply(UiEvent::TextDelta {
        message_id: "m1".into(),
        delta: "，继续".into(),
    });
    assert!(
        st.transcript().iter().any(|l| l.text == "回答，继续"),
        "增量不能写进历史里: {:?}",
        st.transcript()
    );
}

// ==================== 侧边栏 ====================
/// 点侧边栏的一条会话 → 切过去；点底部「新建会话」→ `/new`
#[test]
fn clicking_the_sidebar_switches_sessions_and_creates_one() {
    let mut st = UiState::new();
    st.apply(UiEvent::SessionList(session_choices()));
    st.clear_clicks();
    st.add_click(
        ratatui::layout::Rect::new(0, 3, 24, 1),
        ClickTarget::SessionRow(0),
    );
    st.add_click(
        ratatui::layout::Rect::new(0, 20, 24, 1),
        ClickTarget::NewSession,
    );
    assert_eq!(
        st.apply_key(Key::Click(2, 3)),
        Some(Action::SwitchSession("s-old".into()))
    );
    assert_eq!(
        st.apply_key(Key::Click(2, 20)),
        Some(Action::Slash(Slash::New))
    );
}

/// 面板开着时侧边栏不接点击（模态：键盘也落不进去，鼠标不能例外）
#[test]
fn the_sidebar_does_not_hijack_clicks_while_a_panel_is_open() {
    let mut st = UiState::new();
    st.apply(UiEvent::SessionList(session_choices()));
    st.open_compress_picker();
    st.clear_clicks();
    st.add_click(
        ratatui::layout::Rect::new(0, 3, 24, 1),
        ClickTarget::SessionRow(0),
    );
    st.add_click(
        ratatui::layout::Rect::new(0, 20, 24, 1),
        ClickTarget::NewSession,
    );
    assert_eq!(st.apply_key(Key::Click(2, 3)), None);
    assert_eq!(st.apply_key(Key::Click(2, 20)), None);
}

// ==================== W0：思考双事件（与正文各记各的账） ====================

/// 思考增量与正文增量**互不干扰**：各按 `messageId` 记账，正文一个字符都不能被思考污染
#[test]
fn reasoning_is_kept_apart_from_the_assistant_body() {
    let mut st = UiState::new();
    st.apply(UiEvent::ReasoningDelta {
        message_id: "m1".into(),
        delta: "先想一下".into(),
    });
    st.apply(UiEvent::TextDelta {
        message_id: "m1".into(),
        delta: "答案".into(),
    });
    assert_eq!(st.thinking_len("m1"), 4);
    let body: String = st
        .transcript()
        .iter()
        .map(|l| l.text.clone())
        .collect::<Vec<_>>()
        .join("");
    assert_eq!(body, "答案", "思考不能被当正文写进去: {body:?}");

    // 收尾帧的全量思考：**整块替换**（纠正增量偏差）
    st.apply(UiEvent::ReasoningContent {
        message_id: "m1".into(),
        content: "换个想法".into(),
    });
    assert_eq!(st.thinking_len("m1"), 4);
}

/// 切会话会把思考表一起清空（否则切回来会拼出错乱的文字）
#[test]
fn switching_sessions_drops_the_thinking_table() {
    let mut st = UiState::new();
    st.apply(UiEvent::ReasoningDelta {
        message_id: "m1".into(),
        delta: "想".into(),
    });
    st.apply(UiEvent::SessionOpened {
        history: vec![OutLine::new(LineKind::User, "旧问题")],
        has_more: false,
    });
    assert_eq!(st.thinking_len("m1"), 0);
}

// ==================== W1-PA：工具块展开 ====================

/// 一次带正文的工具调用
fn tool_with_body(st: &mut UiState, body: &str) {
    st.apply(UiEvent::ToolStart {
        id: "tc1".into(),
        name: "execute_command".into(),
        detail: "cargo test".into(),
    });
    st.apply(UiEvent::ToolDone {
        ok: true,
        chars: body.chars().count(),
        preview: "88 passed".into(),
        body: body.to_string(),
        ui: None,
        ms: None,
    });
}

#[test]
fn ctrl_o_toggles_only_the_latest_tool_block() {
    let mut st = UiState::new();
    tool_with_body(&mut st, "第一块\n第二行");
    tool_with_body(&mut st, "第二块的正文");
    let last = st.last_tool_block().expect("刚有正文，应该能找到那一行");
    assert_eq!(st.transcript()[last].text, "88 passed");
    assert!(st.transcript()[last].collapsed, "默认折叠");

    st.apply_key(Key::ToggleToolBlock);
    assert!(!st.transcript()[last].collapsed, "展开最新的那一块");
    // 更早的那一块不受影响
    let first = st
        .transcript()
        .iter()
        .position(|l| l.kind == LineKind::ToolOutput)
        .expect("还有第一块");
    assert!(st.transcript()[first].collapsed, "其它块不能被一起展开");

    st.apply_key(Key::ToggleToolBlock);
    assert!(st.transcript()[last].collapsed, "再按一次收起");
}

/// 没有正文的工具结果：`Ctrl+O` 什么也不做（不能把一行没内容的块当成"可展开"）
#[test]
fn ctrl_o_without_a_body_is_a_noop() {
    let mut st = UiState::new();
    st.apply(UiEvent::ToolStart {
        id: "tc1".into(),
        name: "read_file".into(),
        detail: "a.rs".into(),
    });
    st.apply(UiEvent::ToolDone {
        ok: true,
        chars: 1,
        preview: "ok".into(),
        body: String::new(),
        ui: None,
        ms: None,
    });
    assert_eq!(st.last_tool_block(), None);
    st.apply_key(Key::ToggleToolBlock);
    assert!(st.transcript().iter().all(|l| l.collapsed));
}

/// 展开 / 收起必须让行缓存失效（否则展开后屏幕不变 —— 最像「功能没反应」的那种 bug）
#[test]
fn toggling_a_block_invalidates_the_row_cache() {
    let mut st = UiState::new();
    tool_with_body(&mut st, "正文");
    let _ = st.transcript_rows(40);
    let before = st.rows_builds();
    st.apply_key(Key::ToggleToolBlock);
    let _ = st.transcript_rows(40);
    assert!(st.rows_builds() > before, "切换后必须重排");
}

/// 切会话后展开态不复存在（新 transcript 的每一行都是默认折叠）
#[test]
fn switching_sessions_resets_the_expanded_state() {
    let mut st = UiState::new();
    tool_with_body(&mut st, "正文");
    st.apply_key(Key::ToggleToolBlock);
    st.apply(UiEvent::SessionOpened {
        history: vec![OutLine::new(LineKind::User, "旧问题")],
        has_more: false,
    });
    assert!(st.transcript().iter().all(|l| l.collapsed));
    assert_eq!(st.last_tool_block(), None);
}

// ==================== W1-PB：输入编辑（撤销 / 按词 / 删到行首尾） ====================

#[test]
fn undo_and_redo_walk_the_draft_back_and_forth() {
    let mut st = UiState::new();
    keys(&mut st, "hello world");
    // 一次撤销退到上一个词边界（空白处是确定的断点，不靠时钟）
    st.apply_key(Key::Undo);
    assert_eq!(st.input(), "hello ");
    st.apply_key(Key::Undo);
    assert_eq!(st.input(), "hello");
    st.apply_key(Key::Undo);
    assert_eq!(st.input(), "");
    // 再按就到底了，不会掉进"上一句"
    st.apply_key(Key::Undo);
    assert_eq!(st.input(), "");
    // 重做逐段回来
    st.apply_key(Key::Redo);
    assert_eq!(st.input(), "hello");
    st.apply_key(Key::Redo);
    assert_eq!(st.input(), "hello ");
    st.apply_key(Key::Redo);
    assert_eq!(st.input(), "hello world");
    assert_eq!(st.cursor(), st.input().chars().count());
}

/// 新的编辑会清空重做栈（所有编辑器同口径）
#[test]
fn typing_after_undo_clears_the_redo_stack() {
    let mut st = UiState::new();
    keys(&mut st, "abc def");
    st.apply_key(Key::Undo);
    assert_eq!(st.input(), "abc ");
    keys(&mut st, "x");
    assert_eq!(st.input(), "abc x");
    st.apply_key(Key::Redo);
    assert_eq!(st.input(), "abc x", "重做栈已失效");
}

/// 提交后撤销不会把已发出去的内容拽回来
#[test]
fn submitting_clears_the_undo_stack() {
    let mut st = UiState::new();
    keys(&mut st, "写一句");
    st.apply_key(Key::Enter);
    assert!(st.input().is_empty());
    st.apply_key(Key::Undo);
    assert!(st.input().is_empty(), "不能把上一条消息的草稿抽回来");
}

/// Ctrl+Backspace / Ctrl+Delete 按词删（`--all` 是「分隔符 + 词」，先删 `all` 再删 `--`）
#[test]
fn word_deletion_eats_whole_words() {
    let mut st = UiState::new();
    keys(&mut st, "cargo test --all");
    st.apply_key(Key::WordDeleteBackward);
    assert_eq!(st.input(), "cargo test --");
    st.apply_key(Key::WordDeleteBackward);
    assert_eq!(st.input(), "cargo ");
    // 光标回行首后按 Ctrl+Delete 删右侧一词
    st.apply_key(Key::DocStart);
    st.apply_key(Key::WordDeleteForward);
    assert_eq!(st.input(), "", "词 + 词后的分隔符一起消掉");
}

/// 按词移动：英文按词，中文**每个字一词**（不这样的话按词跳在中文里原地不动）
#[test]
fn word_movement_handles_cjk_and_paths() {
    let mut st = UiState::new();
    keys(&mut st, "改一下 src/tui/view.rs 的配色");
    // 「改一下 … 的配色」一共 23 字，光标在末尾
    st.apply_key(Key::WordLeft);
    assert_eq!(st.cursor(), 22, "汉字一个一个字退");
    st.apply_key(Key::WordLeft);
    assert_eq!(st.cursor(), 21);
    st.apply_key(Key::WordLeft);
    assert_eq!(st.cursor(), 20);
    // 再往左是路径：`.` 与 `/` 都是分隔符（方案 §4 的口径），所以按**段**退
    st.apply_key(Key::WordLeft);
    assert_eq!(st.cursor(), 17, "停在 view.rs 的 `rs` 前面（`.` 是分隔符）");
    st.apply_key(Key::WordLeft);
    assert_eq!(st.cursor(), 12, "停在 tui/ 的 `tui` 前面");
    st.apply_key(Key::WordRight);
    assert_eq!(st.cursor(), 17, "右移一“词”：view");
    st.apply_key(Key::WordRight);
    assert_eq!(st.cursor(), 20, "越过 rs 与它后面的空格");
}

/// Ctrl+K / Ctrl+U：只动当前逻辑行；行尾再按 Ctrl+K 就把换行删掉（readline 口径）
#[test]
fn kill_to_line_edges_stays_inside_the_line() {
    let mut st = UiState::new();
    keys(&mut st, "ab\ncd");
    st.apply_key(Key::DocStart);
    assert_eq!(st.cursor(), 0);
    st.apply_key(Key::KillToEnd);
    assert_eq!(st.input(), "\ncd", "只删本行（不跨行）");
    st.apply_key(Key::KillToEnd);
    assert_eq!(st.input(), "cd", "已在行尾：删掉换行，把下一行接上来");
    st.apply_key(Key::DocEnd);
    st.apply_key(Key::KillToStart);
    assert_eq!(st.input(), "");
}

// ==================== W1-PC：Esc 两次确认 ====================

#[test]
fn one_esc_arms_and_the_second_cancels() {
    let mut st = UiState::new();
    keys(&mut st, "跑长任务");
    st.apply_key(Key::Enter);
    assert_eq!(st.apply_key(Key::Esc), None, "第一次只上膛");
    assert!(st.interrupt_armed());
    assert_eq!(st.apply_key(Key::Esc), Some(Action::Cancel));
    assert!(!st.interrupt_armed(), "取消后要清位");
}

/// 隔了 5s 以上再按：算新的第一次
#[test]
fn esc_after_the_window_starts_over() {
    let mut st = UiState::new();
    keys(&mut st, "跑长任务");
    st.apply_key(Key::Enter);
    st.apply_key(Key::Esc);
    // 手动把上膛时间推到窗口外（单测不睡 5 秒）
    st.interrupt_armed_ms = Some(virlen_core::telemetry::now_ms() - 6000);
    assert!(!st.interrupt_armed());
    assert_eq!(st.apply_key(Key::Esc), None, "过窗后的按键算第一次");
    assert_eq!(st.apply_key(Key::Esc), Some(Action::Cancel));
}

/// 回合结束后清位：下一回合的第一次 Esc 不会被当成第二次
#[test]
fn run_finished_clears_the_armed_state() {
    let mut st = UiState::new();
    keys(&mut st, "跑长任务");
    st.apply_key(Key::Enter);
    st.apply_key(Key::Esc);
    st.apply(UiEvent::RunFinished {
        ok: true,
        error: None,
        elapsed_ms: 10,
    });
    assert!(!st.interrupt_armed());
}

/// 空闲时 Esc 不上膛（它只是关浮层 / 清选区）
#[test]
fn esc_while_idle_never_arms() {
    let mut st = UiState::new();
    st.apply_key(Key::Esc);
    assert!(!st.interrupt_armed());
}

// ==================== W2-PE：思考折叠区 ====================

/// 思考行在正文**之前**，且与正文各记各的账
#[test]
fn thinking_line_sits_above_the_answer() {
    let mut st = UiState::new();
    st.apply(UiEvent::ReasoningDelta {
        message_id: "m1".into(),
        delta: "先看代码".into(),
    });
    st.apply(UiEvent::TextDelta {
        message_id: "m1".into(),
        delta: "改好了".into(),
    });
    let rows = st.transcript();
    assert_eq!(rows[0].kind, LineKind::Thinking, "{rows:?}");
    assert_eq!(rows[0].body, "先看代码");
    assert!(rows[0].collapsed, "默认折叠（一行）");
    assert_eq!(rows[1].kind, LineKind::Assistant);
    assert_eq!(rows[1].text, "改好了", "正文不能被思考污染");
    assert_eq!(st.thinking_len("m1"), 4);
}

/// 正文先到、思考后到：思考仍要插在正文**前面**（事件交错是常态）
#[test]
fn late_thinking_is_still_inserted_above_the_answer() {
    let mut st = UiState::new();
    st.apply(UiEvent::TextDelta {
        message_id: "m1".into(),
        delta: "答案".into(),
    });
    st.apply(UiEvent::ReasoningDelta {
        message_id: "m1".into(),
        delta: "想过".into(),
    });
    let kinds: Vec<LineKind> = st.transcript().iter().map(|l| l.kind).collect();
    assert_eq!(kinds, vec![LineKind::Thinking, LineKind::Assistant]);
    // 正文块的下标要让插行后的位置仍然正确（否则后续增量会写到思考行里）
    st.apply(UiEvent::TextDelta {
        message_id: "m1".into(),
        delta: "！".into(),
    });
    assert_eq!(st.transcript()[1].text, "答案！");
    assert_eq!(st.transcript()[0].body, "想过");
}

/// 全量思考（快照改写）**整块替换**，不是追加
#[test]
fn reasoning_content_replaces_the_whole_thinking_block() {
    let mut st = UiState::new();
    st.apply(UiEvent::ReasoningDelta {
        message_id: "m1".into(),
        delta: "旧的".into(),
    });
    st.apply(UiEvent::ReasoningContent {
        message_id: "m1".into(),
        content: "全新的思考".into(),
    });
    assert_eq!(st.transcript()[0].body, "全新的思考");
    assert_eq!(st.transcript().len(), 1, "不能变成两行");
}

/// `Ctrl+T` = 全局显示开关（不删内容）；`/think off` 同义
#[test]
fn ctrl_t_toggles_the_thinking_visibility() {
    let mut st = UiState::new();
    st.apply(UiEvent::ReasoningDelta {
        message_id: "m1".into(),
        delta: "想过".into(),
    });
    assert!(st.show_thinking());
    st.apply_key(Key::ToggleThinking);
    assert!(!st.show_thinking());
    assert_eq!(st.thinking_len("m1"), 2, "内容还在（只是不画）");
    st.apply_key(Key::ToggleThinking);
    assert!(st.show_thinking());

    // `/think off` 同一条路径
    let mut st = UiState::new();
    keys(&mut st, "/think off");
    assert_eq!(st.apply_key(Key::Enter), None);
    assert!(!st.show_thinking());
    keys(&mut st, "/think on");
    st.apply_key(Key::Enter);
    assert!(st.show_thinking());
}

/// 点击 `▸ 思考（N 字）` 那一行 = 展开单块（与点击工具摘要行同一套可点区域）
#[test]
fn clicking_a_thinking_row_toggles_only_that_block() {
    let mut st = UiState::new();
    st.apply(UiEvent::ReasoningDelta {
        message_id: "m1".into(),
        delta: "想过".into(),
    });
    let idx = st.last_thinking_block().expect("应有思考行");
    st.add_click(
        ratatui::layout::Rect::new(0, 5, 40, 1),
        ClickTarget::Thinking(idx),
    );
    assert_eq!(st.apply_key(Key::Click(3, 5)), None);
    assert!(!st.transcript()[idx].collapsed, "点一下展开");
    // 不是思考行时什么也不做（点错地方不能翻掉别的块）
    assert!(!st.toggle_thinking_block(999));
}

/// 切会话：思考表整块清掉（否则新会话会拼到旧会话的思考上）
#[test]
fn switching_session_clears_the_thinking_table() {
    let mut st = UiState::new();
    st.apply(UiEvent::ReasoningDelta {
        message_id: "m1".into(),
        delta: "想过".into(),
    });
    st.apply(UiEvent::SessionOpened {
        history: vec![OutLine::new(LineKind::User, "旧问题")],
        has_more: false,
    });
    assert_eq!(st.thinking_len("m1"), 0);
    assert!(st.transcript().iter().all(|l| l.kind != LineKind::Thinking));
}

// ==================== W2-PF：会话内搜索 ====================

/// 造一段有内容的 transcript（用户 / 助手 / 工具结果各一条）
fn state_with_text() -> UiState {
    let mut st = UiState::new();
    st.apply(UiEvent::SessionOpened {
        history: vec![
            OutLine::new(LineKind::User, "看看 ExecuteCommand 怎么调"),
            OutLine::new(LineKind::Assistant, "它执行命令"),
            OutLine::with_detail(LineKind::ToolOk, "execute_command", "cargo test"),
            OutLine::new(LineKind::ToolOutput, "88 passed").with_body("88 passed\n耗时 3s"),
        ],
        has_more: false,
    });
    st
}

/// 大小写不敏感；命中是 transcript 下标（升序）；计数跟着当前命中走
#[test]
fn find_collects_case_insensitive_hits() {
    let mut st = state_with_text();
    st.find_open("execute");
    assert!(st.find_active());
    assert_eq!(st.find_hits(), &[0, 2], "大写也要命中，且工具行也算");
    assert_eq!(st.find_counter(), "(1/2)");
    st.find_next();
    assert_eq!(st.find_counter(), "(2/2)");
}

/// 正文（展开后的 `body`）也参与命中；不区分大小写
#[test]
fn find_looks_inside_the_tool_body() {
    let mut st = state_with_text();
    st.find_open("88 PASSED");
    assert_eq!(st.find_hits(), &[3]);
    assert_eq!(st.find_counter(), "(1/1)");
    // 无命中：给 (0/0)，不弹错误也不崩
    st.find_open("zzz");
    assert_eq!(st.find_counter(), "(0/0)");
    assert_eq!(st.find_mark(0), None);
}

/// ↑↓ 在两个方向上回绕（到末尾再往下 = 第一条）
#[test]
fn find_wraps_around_in_both_directions() {
    let mut st = state_with_text();
    st.find_open("o");
    let n = st.find_hits().len();
    assert!(n >= 2, "这段文本里至少两行有 o");
    for _ in 0..n {
        st.find_next();
    }
    assert_eq!(st.find_counter(), format!("(1/{n})"));
    st.find_prev();
    assert_eq!(st.find_counter(), format!("({n}/{n})"));
}

/// 搜索期间输入的字符进查询词，**输入框内容不动**（Esc 退出后原样还在）
#[test]
fn find_does_not_touch_the_draft() {
    let mut st = state_with_text();
    keys(&mut st, "草稿");
    st.apply_key(Key::Find);
    assert!(st.find_active());
    for c in "passed".chars() {
        st.apply_key(Key::Char(c));
    }
    assert_eq!(st.find_query(), "passed");
    assert_eq!(st.input(), "草稿", "搜索不该改草稿");
    st.apply_key(Key::Esc);
    assert!(!st.find_active());
    assert_eq!(st.input(), "草稿");
}

/// 搜索期间 Agent 继续输出：命中按内容重算（不崩、不按旧坐标乱跳）
#[test]
fn find_recomputes_when_new_content_arrives() {
    let mut st = state_with_text();
    st.find_open("passed");
    assert_eq!(st.find_hits(), &[3]);
    st.apply(UiEvent::Notice("another passed line".into()));
    assert_eq!(st.find_hits(), &[3, 4], "新内容里的命中要算进去");
}

/// Esc 退出搜索：滚动位置不动（用户是想接着读，不是想回底部）
#[test]
fn find_close_keeps_the_scroll_position() {
    let mut st = state_with_text();
    // 视口组拆包后不再直接写字段（contract-v2 承诺的访问器就是这一条）
    st.viewport_mut().scroll = 7;
    st.find_open("passed");
    st.find_close();
    assert_eq!(st.scroll(), 7);
}

/// 首页（transcript 全空）按 Ctrl+F：不开搜索行 —— 那里没有消息区，开了也看不见
#[test]
fn find_on_the_landing_page_explains_itself() {
    let mut st = UiState::new();
    st.apply_key(Key::Find);
    assert!(!st.find_active());
    assert!(
        st.transcript().iter().any(|l| l.text.contains("还没有内容可搜索")),
        "{:?}",
        st.transcript()
    );
}

// ==================== 配色主题（产品 PI） ====================

/// `/theme`：候选 = `app` 下发的主题表，当前那一项带「（当前）」；回车把名字交给 `app`
#[test]
fn theme_picker_lists_themes_and_hands_the_choice_to_the_app() {
    let mut st = UiState::new();
    st.apply(UiEvent::Themes {
        names: vec!["dark".into(), "light".into(), "My-Dark".into()],
        current: "light".into(),
    });
    keys(&mut st, "/theme");
    assert_eq!(st.apply_key(Key::Enter), None, "开面板不产生动作");
    let p = st.picker().expect("应打开主题面板");
    assert_eq!(p.purpose, PickerPurpose::Theme);
    assert_eq!(
        p.list.items().iter().map(|i| i.label.as_str()).collect::<Vec<_>>(),
        vec!["dark", "light（当前）", "My-Dark"]
    );
    // 高亮默认落在当前主题上（盲按回车不会把主题切到别的）
    assert_eq!(p.list.index(), Some(1));

    // 选第三项：名字交给 `app`（真正换主题的是它，状态机不碰全局主题表）
    st.apply_key(Key::Down);
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::SetTheme("My-Dark".into()))
    );
    assert!(st.picker().is_none(), "确认后面板关闭");
}

/// 切完主题 `app` 会重推一次主题表：面板开着就关掉（候选里的「（当前）」已经过期）
#[test]
fn a_refreshed_theme_list_closes_the_open_panel() {
    let mut st = UiState::new();
    st.apply(UiEvent::Themes {
        names: vec!["dark".into(), "light".into()],
        current: "dark".into(),
    });
    keys(&mut st, "/theme");
    st.apply_key(Key::Enter);
    assert!(st.picker().is_some());
    st.apply(UiEvent::Themes {
        names: vec!["dark".into(), "light".into()],
        current: "light".into(),
    });
    assert!(st.picker().is_none(), "重推主题表后面板关闭");
}

/// 没有任何主题表时不能弹一个空面板（只能按 Esc 的界面等于没反应）
#[test]
fn theme_command_without_a_table_explains_itself() {
    let mut st = UiState::new();
    keys(&mut st, "/theme");
    assert_eq!(st.apply_key(Key::Enter), None);
    assert!(st.picker().is_none());
    assert!(
        st.transcript()
            .iter()
            .any(|l| l.text.contains("还没读到主题表")),
        "{:?}",
        st.transcript()
    );
}

// ==================== 帮助浮层（产品 PI） ====================

/// `F1` 开关帮助浮层；打开期间是**只读模态**：字符不漏进输入框、回车只用来关
#[test]
fn f1_toggles_the_help_overlay_and_swallows_typing() {
    let mut st = UiState::new();
    assert!(!st.help_open());
    assert_eq!(st.apply_key(Key::Help), None);
    assert!(st.help_open());

    keys(&mut st, "你好");
    assert_eq!(st.input(), "", "帮助开着时字符不能漏进输入框");

    // 回车关闭，但**不能**顺手把空输入提交 / 把帮助盖着时敲的字发出去
    st.apply_key(Key::Enter);
    assert!(!st.help_open());
    assert_eq!(st.input(), "");

    // Esc 也能关
    st.apply_key(Key::Help);
    st.apply_key(Key::Esc);
    assert!(!st.help_open());
    // 关掉之后再敲字恢复正常
    keys(&mut st, "hi");
    assert_eq!(st.input(), "hi");
}

/// 授权面板开着时 `F1` 不能把安全闸门盖住（它可以被看不见，但不能被遮住）
#[test]
fn help_never_covers_the_authorization_panel() {
    let mut st = UiState::new();
    push_confirm(&mut st, "req-1");
    st.apply_key(Key::Help);
    assert!(!st.help_open(), "授权是安全闸门：F1 不得盖在它上面");
}

/// 帮助开着时 Ctrl+C 仍然能退出（否则「帮助盖着时退不出去」）
#[test]
fn ctrl_c_still_quits_while_help_is_open() {
    let mut st = UiState::new();
    st.apply_key(Key::Help);
    assert_eq!(st.apply_key(Key::CtrlC), Some(Action::Quit));
    assert!(!st.help_open(), "退出前先把浮层收掉");
}

/// `edit_file` 的结果：块挂在结果行上，统计写回**调用行**的附注
#[test]
fn tool_done_keeps_diff_blocks_and_stats() {
    let mut st = UiState::new();
    st.apply(UiEvent::ToolStart {
        id: "t1".into(),
        name: "edit_file".into(),
        detail: "src/foo.rs".into(),
    });
    st.apply(UiEvent::ToolDone {
        ok: true,
        chars: 30,
        preview: "File edited: src/foo.rs".into(),
        body: "File edited: src/foo.rs".into(),
        ui: Some(json!({
            "fullPath": "src/foo.rs",
            "edits": [{ "oldStartLine": 12, "oldString": "a\nb", "newString": "a\nc\nd" }]
        })),
        ms: None,
    });
    let rows = st.transcript();
    assert_eq!(rows[0].kind, LineKind::ToolOk);
    assert!(
        rows[0].detail.contains("src/foo.rs") && rows[0].detail.contains("1 处 · +3/-2"),
        "调用行要带差异统计: {}",
        rows[0].detail
    );
    assert_eq!(rows[1].blocks.len(), 1, "结果行挂着差异块");
    assert!(rows[1].has_body(), "有块也算可展开");
}

/// 普通工具（没有 uiData）：没块、附注不变（不能凭空多出一段统计）
#[test]
fn plain_tools_have_no_diff_blocks() {
    let mut st = UiState::new();
    st.apply(UiEvent::ToolStart {
        id: "t1".into(),
        name: "read_file".into(),
        detail: "a.rs".into(),
    });
    st.apply(UiEvent::ToolDone {
        ok: true,
        chars: 3,
        preview: "abc".into(),
        body: "abc".into(),
        ui: None,
        ms: None,
    });
    assert!(st.transcript()[1].blocks.is_empty());
    assert_eq!(st.transcript()[0].detail, "a.rs");
}

// ==================== 注意力提示（产品 PJ） ====================

/// 回合结束 / 需要授权时置位铃声，`take_bell` 取走即清
#[test]
fn bell_fires_on_finish_and_interaction() {
    let mut st = UiState::new();
    st.apply(UiEvent::RunFinished {
        ok: true,
        error: None,
        elapsed_ms: 1200,
    });
    assert_eq!(st.take_bell(), Some(1), "回合结束响一声");
    assert_eq!(st.take_bell(), None, "取走一次就没了");

    push_confirm(&mut st, "r1");
    assert_eq!(st.take_bell(), Some(2), "授权比普通完成多一声");
}

/// `/bell off` 之后不再置位；`/bell` 不带参数只回显
#[test]
fn bell_can_be_turned_off() {
    let mut st = UiState::new();
    keys(&mut st, "/bell off");
    assert_eq!(st.apply_key(Key::Enter), None);
    assert!(!st.bell_enabled());
    st.apply(UiEvent::RunFinished {
        ok: false,
        error: None,
        elapsed_ms: 10,
    });
    assert_eq!(st.take_bell(), None, "关掉之后不能再响");

    keys(&mut st, "/bell");
    assert_eq!(st.apply_key(Key::Enter), None);
    assert!(
        st.transcript()
            .iter()
            .any(|l| l.text.contains("提示音: 关")),
        "不带参数要回显当前状态"
    );

    keys(&mut st, "/bell on");
    assert_eq!(st.apply_key(Key::Enter), None);
    assert!(st.bell_enabled());
}

/// 标题跟着状态走：会话底座 → 思考中 → 等待授权 → 底座 → 完成
#[test]
fn window_title_tracks_turn_and_interaction() {
    let mut st = UiState::new();
    st.apply(UiEvent::SessionChanged {
        session_id: "s1".into(),
        title: "重构".into(),
        model: "m".into(),
        workspace: "/w".into(),
        messages: 0,
    });
    assert_eq!(st.take_title().as_deref(), Some("virlen · 重构"));

    keys(&mut st, "hi");
    assert_eq!(st.apply_key(Key::Enter), Some(Action::Submit("hi".into())));
    assert_eq!(st.take_title().as_deref(), Some("virlen · 思考中"));

    push_confirm(&mut st, "r1");
    assert_eq!(st.take_title().as_deref(), Some("⚠ virlen · 等待授权"));
    // 不动就回车 = 拒绝（fail-closed），答完标题回底座
    assert!(st.apply_key(Key::Enter).is_some());
    assert_eq!(st.take_title().as_deref(), Some("virlen · 重构"));

    st.apply(UiEvent::RunFinished {
        ok: true,
        error: None,
        elapsed_ms: 2500,
    });
    assert_eq!(st.take_title().as_deref(), Some("✔ virlen · 完成 (2.5s)"));
}

// ==================== 会话管理（产品 PK） ====================

/// `/delete` 两段式：第一次只上膛（不产生动作），窗口内再来一次才发 `DeleteSession`
#[test]
fn delete_needs_two_steps() {
    let mut st = UiState::new();
    keys(&mut st, "/delete");
    assert_eq!(st.apply_key(Key::Enter), None, "第一次只提示风险");
    assert!(st.delete_armed());
    assert!(
        st.transcript()
            .iter()
            .any(|l| l.text.contains("不可恢复")),
        "要说清楚后果"
    );

    keys(&mut st, "/delete");
    assert_eq!(st.apply_key(Key::Enter), Some(Action::DeleteSession));
    assert!(!st.delete_armed(), "确认后要清位（下一回合从零开始）");
}

/// `/delete confirm` 是一次性的确认串（不需要先上膛）
#[test]
fn delete_confirm_is_one_shot() {
    let mut st = UiState::new();
    keys(&mut st, "/delete confirm");
    assert_eq!(st.apply_key(Key::Enter), Some(Action::DeleteSession));
}

/// 改名 / 导出交给异步侧（状态机不碰库与文件）
#[test]
fn rename_and_export_go_to_the_async_side() {
    let mut st = UiState::new();
    keys(&mut st, "/rename 新标题");
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::Slash(Slash::Rename("新标题".into())))
    );
    keys(&mut st, "/export json");
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::Slash(Slash::Export(ExportArg::Format(
            ExportFormat::Json
        ))))
    );
    keys(&mut st, "/bell off");
    assert_eq!(
        st.apply_key(Key::Enter),
        None,
        "提示音是本地开关，不走异步侧"
    );
    assert!(matches!(
        st.transcript().last().map(|l| l.kind),
        Some(LineKind::Notice)
    ));
}


// ==================== 项目 A：重试不可见 → 可见 ====================

/// 重试横幅：次数 + 倒计时（用**绝对截止时刻**算，所以断言不依赖现在是几点）
#[test]
fn retrying_shows_attempt_and_countdown() {
    let mut st = UiState::new();
    st.apply(UiEvent::Retrying {
        attempt: 2,
        max: 5,
        delay_ms: 3000,
        error: "连接被重置".into(),
    });
    let text = st.retry_text(80).expect("宽度够时应给全形");
    assert_eq!(text, "正在重试 2/5（3s 后）", "全角括号：宽度确定");
    assert!(st.retry_error().is_some(), "错误原文进状态（footer 不放）");
}

/// 任何**其它**事件都说明这次重试已经过去了 → 横幅消失（与桌面端逐字对齐）
#[test]
fn any_other_event_clears_retrying() {
    let mut st = UiState::new();
    st.apply(UiEvent::Retrying {
        attempt: 1,
        max: 5,
        delay_ms: 4000,
        error: "timeout".into(),
    });
    assert!(st.retry_text(80).is_some());
    // 连纯计数帧（Usage / 上下文占用）也算「过了」—— 桌面端口径就是这样
    st.apply(UiEvent::Usage { total: 10 });
    assert_eq!(st.retry_text(80), None, "Usage 之后横幅应消失");
}

/// 回合结束后横幅一定不残留（`RunFinished` 是「其它事件」的一个）
#[test]
fn retrying_does_not_survive_the_turn() {
    let mut st = UiState::new();
    st.apply(UiEvent::Retrying {
        attempt: 5,
        max: 5,
        delay_ms: 1000,
        error: "最后一次".into(),
    });
    st.apply(UiEvent::RunFinished {
        ok: false,
        error: Some("失败".into()),
        elapsed_ms: 1200,
    });
    assert_eq!(st.retry_text(80), None);
}

/// 宽度预算不够时逐级降级：全形 → 短形 → 不画（footer 是撑满行，截断会劈开全角括号）
#[test]
fn retry_text_degrades_to_the_short_form() {
    // 全形「正在重试 2/5（3s 后）」= 8 + 1 + 3 + 6 + 6 = 约 24 列
    assert_eq!(retry_label(2, 5, 3000, 40).as_deref(), Some("正在重试 2/5（3s 后）"));
    assert_eq!(retry_label(2, 5, 3000, 12).as_deref(), Some("重试 2/5"));
    assert_eq!(retry_label(2, 5, 3000, 4), None, "4 列连短形都放不下");
    // 倒计时为 0（引擎该马上发下一帧）时不给一个假的「0s 后」
    assert_eq!(retry_label(2, 5, 0, 40).as_deref(), Some("正在重试 2/5"));
}

// ==================== 项目 B：工具参数累积 ====================

#[test]
fn tool_progress_shows_in_the_footer() {
    let mut st = UiState::new();
    st.apply(UiEvent::ToolProgress {
        name: "edit_file".into(),
        chars: 1200,
    });
    assert_eq!(
        st.progress_text(80).as_deref(),
        Some("正在写入 edit_file（1.2k 字符）"),
        "字数与工具结果行同一个口径（`count`）"
    );
    // 宽度不够退成短形（仍能看出在写哪个工具、写了多少）
    assert_eq!(
        st.progress_text(18).as_deref(),
        Some("edit_file 1.2k")
    );
    assert_eq!(st.progress_text(4), None);
}

/// 真正开跑 / 结束 / 回合结束 / 开始压缩 —— 四个清空点
#[test]
fn tool_start_clears_progress() {
    let mut st = UiState::new();
    st.apply(UiEvent::ToolProgress {
        name: "edit_file".into(),
        chars: 10,
    });
    assert!(st.progress_text(80).is_some());

    st.apply(UiEvent::ToolStart {
        id: "t1".into(),
        name: "edit_file".into(),
        detail: "a.rs".into(),
    });
    assert_eq!(st.progress_text(80), None, "开跑后不该还写「正在写入」");

    st.apply(UiEvent::ToolProgress {
        name: "edit_file".into(),
        chars: 10,
    });
    st.apply(UiEvent::ToolDone {
        ok: true,
        chars: 1,
        preview: "ok".into(),
        body: String::new(),
        ui: None,
        ms: None,
    });
    assert_eq!(st.progress_text(80), None, "ToolDone 也清");

    st.apply(UiEvent::ToolProgress {
        name: "edit_file".into(),
        chars: 10,
    });
    st.apply(UiEvent::Compressing(true));
    assert_eq!(st.progress_text(80), None, "开始压缩也清");
}

// ==================== 项目 C：工具行耗时 ====================

/// 结果行的 detail 带上耗时（引擎给的 `elapsedMs`，TUI 不自己计时）
#[test]
fn tool_detail_carries_the_elapsed() {
    let mut st = UiState::new();
    st.apply(UiEvent::ToolStart {
        id: "t1".into(),
        name: "execute_command".into(),
        detail: "cargo test".into(),
    });
    st.apply(UiEvent::ToolDone {
        ok: true,
        chars: 1200,
        preview: "88 passed".into(),
        body: String::new(),
        ui: None,
        ms: Some(4200),
    });
    let out = st
        .transcript()
        .iter()
        .find(|l| l.kind == LineKind::ToolOutput)
        .expect("结果行");
    assert_eq!(out.detail, "ok · 1.2k 字符 · 4.2s");
}

/// 引擎没给耗时（断点恢复 / 事件乱序）→ 不显示，而不是显示 `0.0s`
#[test]
fn no_start_means_no_elapsed() {
    let mut st = UiState::new();
    st.apply(UiEvent::ToolDone {
        ok: false,
        chars: 3,
        preview: "err".into(),
        body: String::new(),
        ui: None,
        ms: None,
    });
    let out = st
        .transcript()
        .iter()
        .find(|l| l.kind == LineKind::ToolOutput)
        .expect("结果行");
    assert_eq!(out.detail, "failed · 3 字符");
    assert!(!out.detail.ends_with('s'), "不该出现一个 0s 的尾巴");
}

/// 耗时格式：亚秒给一位小数、秒级给整秒、分钟级带补零（最长 6 列）
#[test]
fn elapsed_text_is_compact() {
    assert_eq!(elapsed_text(420), "0.4s");
    assert_eq!(elapsed_text(1000), "1s");
    assert_eq!(elapsed_text(12_400), "12s");
    assert_eq!(elapsed_text(62_000), "1m02s");
    assert_eq!(elapsed_text(3 * 3_600_000 + 7 * 60_000), "3h07m");
    for ms in [0, 999, 59_999, 3_599_999, 86_400_000] {
        assert!(elapsed_text(ms).chars().count() <= 6, "{}", elapsed_text(ms));
    }
}

// ==================== 项目 E：复制回显的三档文案 ====================

/// 回显必须区分「写进系统剪贴板」与「只是发了 OSC52」，失败要说明原因
#[test]
fn copy_notice_text_has_three_forms() {
    assert_eq!(
        copy_notice_text(None, 18, 18, &CopyOutcome::Native),
        "已复制 18 字符"
    );
    assert_eq!(
        copy_notice_text(Some("最后一条回复"), 18, 18, &CopyOutcome::Native),
        "已复制最后一条回复（18 字符）"
    );
    // 截断要说明原文多长
    assert_eq!(
        copy_notice_text(None, 100_000, 120_000, &CopyOutcome::Native),
        "已复制 100000 字符，原文 120000 字符已截断"
    );
    // OSC52 不敢保证成功（conhost 就不实现它）
    assert_eq!(
        copy_notice_text(None, 18, 18, &CopyOutcome::Osc52),
        "已发送 OSC52（18 字符，终端不支持时不生效）"
    );
    // 失败：原因截到 30 字（footer / 提示行只有一行）
    let long = "x".repeat(80);
    let failed = copy_notice_text(None, 0, 0, &CopyOutcome::Failed(long));
    assert!(failed.starts_with("复制失败："), "{failed}");
    assert!(failed.ends_with("..."), "{failed}");
    assert_eq!(failed.chars().count(), "复制失败：".chars().count() + 33);
}

// ==================== 项目 F：会话面板可搜索 ====================

/// 搜索行以前只对模型面板开：会话一多就只能一路按 ↓
#[test]
fn session_picker_is_filterable() {
    let mut st = UiState::new();
    st.apply(UiEvent::SessionChoices(session_choices()));
    assert!(st.picker().expect("应开面板").list.is_filterable());
    for c in "旧".chars() {
        st.apply_key(Key::Char(c));
    }
    let p = st.picker().expect("搜索不关面板");
    assert_eq!(p.list.query(), "旧");
    assert_eq!(p.list.rows().len(), 1, "只剩命中的那条");
    assert_eq!(st.apply_key(Key::Enter), Some(Action::SwitchSession("s-old".into())));
}

/// 回归：模型面板的过滤口径没被改动（分组名命中仍然生效）
#[test]
fn model_picker_filter_is_unchanged() {
    let mut st = UiState::new();
    st.apply(UiEvent::ModelChoices {
        groups: model_groups(&[("p1", &["a1"]), ("p2", &["b1"])], "p1"),
        current: "a1".into(),
    });
    for c in "b1".chars() {
        st.apply_key(Key::Char(c));
    }
    assert_eq!(st.picker().unwrap().list.query(), "b1");
    assert_eq!(
        st.picker().unwrap().list.visible().len(),
        1,
        "只有 b1 命中"
    );
}

// ==================== 项目 G：kill ring / `Ctrl+Y` ====================

/// `Ctrl+K` 删掉的那一段能被 `Ctrl+Y` 粘回来（以前只能靠撤销，会把后面的编辑一起退掉）
#[test]
fn yank_pastes_the_last_kill() {
    let mut st = UiState::new();
    keys(&mut st, "hello world");
    // 光标在末尾：`Ctrl+U` 删掉整行
    st.apply_key(Key::KillToStart);
    assert_eq!(st.input(), "");
    st.apply_key(Key::Yank);
    assert_eq!(st.input(), "hello world");
    assert_eq!(st.cursor(), 11, "光标落在粘回来的那段之后");
}

/// 连续 kill 合并成一条（readline 口径）：`Ctrl+K` 两次不会在 ring 里留两条
#[test]
fn consecutive_kills_accumulate_as_one() {
    let mut st = UiState::new();
    keys(&mut st, "abcdef");
    st.apply_key(Key::Home);
    st.apply_key(Key::KillToEnd); // 删掉 "abcdef"
    st.apply_key(Key::KillToEnd); // 行尾已空：什么也不删（不产生新条目）
    st.apply_key(Key::Yank);
    assert_eq!(st.input(), "abcdef", "两次 Ctrl+K 只该粘回一段");

    // 中间插入过别的编辑 → 重新起一条
    let mut st = UiState::new();
    keys(&mut st, "one two");
    st.apply_key(Key::Home);
    st.apply_key(Key::KillToEnd); // ring: "one two"
    keys(&mut st, "mid");
    st.apply_key(Key::KillToStart); // ring: "mid"（新的一条）
    st.apply_key(Key::Yank);
    assert_eq!(st.input(), "mid", "粘的是最近一条");
}

/// yank 进撤销栈：粘错了能 `Ctrl+Z` 退回去
#[test]
fn yank_is_undoable() {
    let mut st = UiState::new();
    keys(&mut st, "abc");
    st.apply_key(Key::KillToStart);
    st.apply_key(Key::Yank);
    assert_eq!(st.input(), "abc");
    st.apply_key(Key::Undo);
    assert_eq!(st.input(), "", "撤销把粘回来的那段退掉");
}

/// 没 kill 过时 `Ctrl+Y` 什么也不做（readline 同：不弹提示、不污染输入框）
#[test]
fn yank_without_a_kill_does_nothing() {
    let mut st = UiState::new();
    keys(&mut st, "abc");
    st.apply_key(Key::Yank);
    assert_eq!(st.input(), "abc");
}

// ==================== 项目 H：上下文分级只影响颜色 ====================

/// 百分比分级只是展示层的东西：它不改任何闸门，也不改 `compress` 判定
#[test]
fn context_percent_still_comes_from_the_engine_gate() {
    let mut st = UiState::new();
    st.apply(UiEvent::ContextWindowTokens(100_000));
    st.apply(UiEvent::ContextUsage { tokens: Some(92_000) });
    assert_eq!(st.status.context_percent(), Some(92));
}

// ==================== `/agent`：切 Agent 的面板 ====================

fn agent_choices() -> Vec<AgentChoice> {
    vec![
        AgentChoice {
            id: "a1".into(),
            label: "只读助手 · 只能看".into(),
            current: false,
        },
        AgentChoice {
            id: "a2".into(),
            label: "全能助手 ·（当前）".into(),
            current: true,
        },
    ]
}

/// `/agent` 不带参数：候选到了就开面板、初始高亮当前 Agent，回车发 `SwitchAgent`
#[test]
fn agent_picker_opens_on_the_current_agent_and_switches() {
    let mut st = UiState::new();
    st.apply(UiEvent::AgentChoices(agent_choices()));
    let p = st.picker().expect("应开 Agent 面板");
    assert_eq!(p.purpose, PickerPurpose::Agent);
    assert_eq!(p.list.index(), Some(1), "初始高亮当前 Agent");

    // ↑ 选到另一个 → 回车：与 `/agent <id>` 同一条动作
    st.apply_key(Key::Up);
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::SwitchAgent("a1".into()))
    );
    assert!(st.picker().is_none(), "选完就关面板");
}

/// Esc = 取消，且说清「取消的是什么」（与切模型 / 切会话同一套回显口径）
#[test]
fn cancelling_the_agent_picker_says_what_was_cancelled() {
    let mut st = UiState::new();
    st.apply(UiEvent::AgentChoices(agent_choices()));
    assert_eq!(st.apply_key(Key::Esc), None);
    assert!(st.picker().is_none());
    assert!(st
        .transcript()
        .iter()
        .any(|l| l.text.contains("已取消切换 Agent")));
}

/// 没有 Agent 时不开空面板（用户只能按 Esc），直接把原因说清
#[test]
fn empty_agent_list_explains_instead_of_opening_a_blank_panel() {
    let mut st = UiState::new();
    st.apply(UiEvent::AgentChoices(Vec::new()));
    assert!(st.picker().is_none());
    assert!(st
        .transcript()
        .iter()
        .any(|l| l.text.contains("virlen-cli agent add")));
}

// ==================== 会话清单：不截断 + 搜索覆盖全部 ====================

/// 200 条会话全进面板（从前砍到 10 条 → 搜索只能搜到前 10 条，库里明明有的会话永远找不到）
#[test]
fn the_session_picker_keeps_every_session_and_search_reaches_the_last_one() {
    let mut st = UiState::new();
    let choices: Vec<SessionChoice> = (0..200)
        .map(|i| SessionChoice {
            id: format!("s{i}"),
            label: format!("会话 {:03} | 3 分钟前 | m1", i),
            title: format!("会话 {:03}", i),
            current: i == 0,
        })
        .collect();
    st.apply(UiEvent::SessionChoices(choices));
    let p = st.picker().expect("应开面板");
    assert_eq!(p.list.items().len(), 200, "一条都不能在界面层被截掉");

    // 搜最后那一条：命中就必须能高亮到它（搜索走 `items` 全表，不是已渲染的窗口）
    keys(&mut st, "199");
    assert_eq!(
        st.picker().unwrap().list.index(),
        Some(199),
        "搜索要能找到第 200 条"
    );
}

/// 侧边栏的会话清单也不截断（从前止于 60 条：第 61 条以后在界面上不存在）
#[test]
fn the_sidebar_list_keeps_every_session() {
    let mut st = UiState::new();
    let choices: Vec<SessionChoice> = (0..80)
        .map(|i| SessionChoice {
            id: format!("s{i}"),
            label: format!("会话 {}", i),
            title: format!("会话 {}", i),
            current: false,
        })
        .collect();
    st.apply(UiEvent::SessionList(choices));
    assert_eq!(st.sessions().len(), 80);
}

/// 长清单的翻页键：PgUp/PgDn = 10 行，Home/End = 首尾（会话 / Agent 可能上千条）
#[test]
fn long_pickers_can_page_and_jump_to_the_edges() {
    let mut st = UiState::new();
    let choices: Vec<SessionChoice> = (0..50)
        .map(|i| SessionChoice {
            id: format!("s{i}"),
            label: format!("会话 {}", i),
            title: format!("会话 {}", i),
            current: i == 0,
        })
        .collect();
    st.apply(UiEvent::SessionChoices(choices));
    assert_eq!(st.picker().unwrap().list.index(), Some(0));

    st.apply_key(Key::End);
    assert_eq!(st.picker().unwrap().list.index(), Some(49), "End = 最后一行");
    st.apply_key(Key::PageUp);
    assert_eq!(st.picker().unwrap().list.index(), Some(39), "PgUp = 10 行");
    st.apply_key(Key::Home);
    assert_eq!(st.picker().unwrap().list.index(), Some(0), "Home = 第一行");
    st.apply_key(Key::PageDown);
    assert_eq!(st.picker().unwrap().list.index(), Some(10));
}
