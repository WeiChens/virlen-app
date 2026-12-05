use crate::tui::commands::{CompressArg, SessionArg, Slash, UsageArg};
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

/// 续连的历史预览：整批进 transcript，并统一标成 `History`（渲染成暗色的回看样式）
#[test]
fn history_preview_is_marked_as_history() {
    let mut st = UiState::new();
    st.apply(UiEvent::History(vec![
        OutLine::new(LineKind::Notice, "—— 历史预览 ——"),
        OutLine::new(LineKind::User, "[你] 你好"),
        OutLine::new(LineKind::Assistant, "[AI] 你好，有什么可以帮你？"),
    ]));
    assert_eq!(st.transcript().len(), 3);
    assert!(st.transcript().iter().all(|l| l.kind == LineKind::History));
    assert_eq!(
        st.transcript()[2].text,
        "[AI] 你好，有什么可以帮你？",
        "文本原样保留"
    );
}

/// 空的历史（新会话）：连表头都不该出现
#[test]
fn empty_history_is_ignored() {
    let mut st = UiState::new();
    st.apply(UiEvent::History(Vec::new()));
    assert!(st.transcript().is_empty());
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
    assert_eq!(p.options.len(), 2);
    assert_eq!(p.index, 1, "初始高亮 = 设置里的默认方式");
    // 命令回显进了 transcript
    assert!(st.transcript().iter().any(|l| l.text == "/compress"));
}

/// ↑↓ 移动 + Enter 确认 → 产生压缩动作；两端停在原地（不回绕）
#[test]
fn picker_moves_and_confirms_a_mode() {
    let mut st = UiState::new();
    keys(&mut st, "/compress");
    st.apply_key(Key::Enter);
    assert_eq!(st.picker().unwrap().index, 0, "没配默认时高亮第一项");
    assert_eq!(st.apply_key(Key::Down), None);
    assert_eq!(st.picker().unwrap().index, 1);
    st.apply_key(Key::Down);
    assert_eq!(st.picker().unwrap().index, 1, "到了底就停住");
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::Compress(CompressMode::Raw))
    );
    assert!(st.picker().is_none(), "确认后面板关闭");
    // 结果回显在 transcript 里：用户看得见自己选了什么
    assert!(st.transcript().iter().any(|l| l.text.contains("正文压缩")));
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
    assert_eq!(st.picker().unwrap().index, 0, "字符不得改变高亮");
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
    });
    let kinds: Vec<LineKind> = st.transcript().iter().map(|l| l.kind).collect();
    assert!(kinds.contains(&LineKind::ToolOk), "工具行应被翻成成功");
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
    assert_eq!(cmd_names(&st), vec!["help"]);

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
    // 已经在最后一项时再按 ↓ 不越界
    for _ in 0..10 {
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
            current: false,
        },
        SessionChoice {
            id: "s-cur".into(),
            label: "当前的 | 刚刚 | m1 | 当前".into(),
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
    assert_eq!(p.options.len(), 2);
    assert_eq!(p.index, 1, "初始高亮当前会话");
    assert!(p.options[0].label.contains("旧的对话"));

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
    assert_eq!(st.picker().unwrap().index, 0);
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
            OutLine::new(LineKind::Notice, "—— 历史预览：最近 1 条 / 共 1 条 ——"),
            OutLine::new(LineKind::User, "[你] 上次的问题"),
        ],
    });
    assert_eq!(st.transcript().len(), 2, "旧内容一条不留");
    assert!(
        st.transcript().iter().all(|l| l.kind == LineKind::History),
        "历史预览统一标成 History（暗色回看样式）"
    );
    assert!(st.following(), "滚动位置回到底部");

    // 记账已清：新的工具结果不会写到旧行上（只追加一行结果摘要）
    st.apply(UiEvent::ToolDone {
        ok: true,
        chars: 1,
        preview: "ok".into(),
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

/// `/copy` 不走异步侧：状态机直接把文本放进待写队列（TUI 线程用 OSC52 写出）
#[test]
fn copy_hands_the_text_to_the_tui_thread() {
    let mut st = UiState::new();
    st.apply(UiEvent::AssistantContent {
        message_id: "m1".into(),
        content: "答案正文".into(),
    });
    keys(&mut st, "/copy");
    assert_eq!(st.apply_key(Key::Enter), None, "/copy 不产生异步动作");
    assert_eq!(st.take_clipboard().as_deref(), Some("答案正文"));
    assert_eq!(st.take_clipboard(), None, "取走之后就空了（不会重发）");
    assert!(
        st.transcript()
            .iter()
            .any(|l| l.text.contains("已复制最后一条回复")),
        "回显要写清复制了什么: {:?}",
        st.transcript()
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
    assert_eq!(st.take_clipboard().as_deref(), Some("1f2e3d4c-aa11"));
}

/// 没东西可复制时只说一句，不往剪贴板里塞空串（否则用户会粘出一声不响）
#[test]
fn copy_with_nothing_to_copy_says_so() {
    let mut st = UiState::new();
    keys(&mut st, "/copy");
    st.apply_key(Key::Enter);
    assert_eq!(st.take_clipboard(), None);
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
        models: vec!["a-model".into(), "b-model".into()],
        current: "a-model".into(),
    });
    let p = st.picker().expect("清单到了就打开面板");
    assert_eq!(p.purpose, PickerPurpose::Model);
    assert_eq!(p.index, 0, "初始高亮当前模型");
    assert!(p.options[0].label.contains("当前"), "{:?}", p.options[0].label);

    // 移到下一项再回车 → 切换动作（回显交给 app，它才知道校验结果）
    st.apply_key(Key::Down);
    assert_eq!(
        st.apply_key(Key::Enter),
        Some(Action::SwitchModel("b-model".into()))
    );
    assert!(st.picker().is_none());
}

/// Provider 没配模型：不弹空白面板，直接说清楚
#[test]
fn empty_model_list_says_so_instead_of_opening_an_empty_panel() {
    let mut st = UiState::new();
    st.apply(UiEvent::ModelChoices {
        models: Vec::new(),
        current: "a".into(),
    });
    assert!(st.picker().is_none());
    assert!(st
        .transcript()
        .iter()
        .any(|l| l.text.contains("没有配置模型")));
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
