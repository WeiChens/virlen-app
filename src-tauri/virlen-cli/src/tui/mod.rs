//! `virlen-cli chat` —— 交互式会话：默认全屏（alt-screen）TUI，另有顺序输出模式兜底。
//!
//! ```text
//! virlen-cli chat [--session <id>] [--workspace <path>] [--no-tui]
//! ```
//!
//! 与桌面端共用同一份会话库（`virlen.db`）；`--session <id>` 续连时先显示最近 5 条历史（见
//! `history.rs`），退出时打印完整会话 id 与续连命令。
//!
//! 两条路径（TUI / 顺序输出）共用 `SessionRuntime` 与 `EventSink` 的应答约定，差别只在「事件怎么
//! 呈现」「输入从哪来」—— 非终端（管道 / CI）或终端连续失败超 5s 时降级为顺序输出，不重实现任何
//! 判定（安全 / 工具 / 会话）。
//!
//! TUI 的形态对齐 opencode：**备用屏全屏** —— 无会话时是**首页**（字标 + 居中输入块 + 按键提示 +
//! 右下角版本号，没有 header），发出第一句话后换成常规布局：header（会话 / 模型 / 上下文占用）、
//! 可滚动消息区、底部输入块（左侧品牌竖条 + 元信息行）、footer（状态与键位）、居中浮层
//! （授权 / 选择面板 / 切换会话面板）；输入框上方还有 `/` 触发的**命令补全**浮层。
//! 会话可以在界面里切（`/sessions`：带参数直切 id，不带参数弹最近会话面板）——
//! 走的是与 `/new` 同一条 `SessionRuntime::activate`（工作目录 / 安全策略 / 工具跟着重算）。
//! 输入框两种补全：`/` 命令、`@` 工程文件（索引由 `files.rs` 启动时扫好，`app` 经 `UiEvent::FileIndex` 下发）；
//! 回合进行中按回车 = **排队**（`take_next_queued` 在回合结束后续发）；输入历史落盘到 `prompt_history.rs`
//! （跳进程 ↑↓）；`/copy` 与拖选复制走 [`clipboard`]（Windows 原生写入，其余平台 OSC52；
//! 状态机只排队，成败由 IO 完成方回灌）；
//! `/settings` 改的是**与桌面端同一份** `app_settings`（设置项表在 `session_rt/settings.rs`：
//! 取值域 / 默认值 / 写库后的内存同步都在那里，TUI 面板与顺序模式共用）。
//! 配色与命令在 `theme.rs` / `commands.rs`，排版在 `view/`，终端接管在 `term.rs`。
//!
//! 主任务（tokio 当前线程）只 `select!` 两条无条件分支：用户动作 ← TUI 线程、回合结果 ← spawned
//! 任务（回合必须 spawn，`send_message` 是长 future）。
//!
//! ⚠️ TUI 不能同步阻塞读 stdin（会和输入框抢）：交互请求送进 UI → 按键产生 `Action::Reply` → 主任务
//! 用 `bridge::handle_user_interaction_response` 回执。未知交互类型也必须应答，否则引擎一直等；
//! 授权是显式二选一（←/→ + Enter，默认「拒绝」），不能像 `run` 那样把空白当「允许」（fail-open）。

pub(crate) mod app;
/// 写系统剪贴板（项目 E：Windows 原生优先，失败退 OSC52）
pub(crate) mod clipboard;
pub(crate) mod commands;
pub(crate) mod files;
pub(crate) mod history;
pub(crate) mod input;
/// 键位覆盖表（`<数据根>/cli-keybinds.json`，技术方案 contract-v4 第 5 步）
pub(crate) mod keybinds;
pub(crate) mod plain;
pub(crate) mod prompt_history;
/// `Report` 类命令的文本（两种模式共用一份，见技术方案 contract-v3）
pub(crate) mod report;
/// `--tui-selftest`：无 TTY 的帧断言（技术方案 contract-v6）
pub(crate) mod selftest;
pub(crate) mod sink;
pub(crate) mod state;
pub(crate) mod term;
pub(crate) mod theme;
pub(crate) mod view;

use crate::session_rt::{RunOptions, SessionRuntime};
use crate::{EXIT_ERROR, EXIT_OK};
use std::io::{BufRead, IsTerminal, Write};
use std::sync::Arc;
use virlen_core::agent::host::HostEnv;

use std::time::Duration;

/// 输入轮询间隔（也是 spinner / 计时的节拍）
const POLL: Duration = Duration::from_millis(60);
/// 运行中重绘的最小间隔（spinner 与用时；不去抖的话每轮都画）
const REDRAW_EVERY: Duration = Duration::from_millis(100);

// glob 再导出：入口留在本文件、实现分散到子模块 —— `lib.rs` 与本文件 `mod tests` 的调用点
// **一行都不用改**。（`sink` / `history` 不在这里再导出：它们只有使用方直接 `use super::sink::…`
// / `use super::history::…`，无脑 glob 会带来「lib 目标下没人用」的警告。）
pub(crate) use self::app::*;
pub(crate) use self::plain::*;

// ==================== 参数 ====================

/// `chat` 的选项
#[derive(Debug, PartialEq, Eq, Default)]
pub(crate) struct ChatOptions {
    /// 续用已有会话
    pub session_id: Option<String>,
    pub workspace: Option<String>,
    /// 指定 Provider 配置 id（与 `run --provider` 同义；不传则沿用会话自身）
    pub provider_id: Option<String>,
    /// 指定模型 id（与 `run --model` 同义；运行中也可用 `/model` 换）
    pub model_id: Option<String>,
    /// 不启用工具（纯问答；与 `run --no-tools` 同义）
    pub no_tools: bool,
    /// 不启用 MCP 工具（与 `run --no-mcp` 同义）
    pub no_mcp: bool,
    /// 强制顺序输出模式（不打终端界面的主意）
    pub no_tui: bool,
    /// `--tui-selftest <script.json>`：无 TTY 跑一份帧断言脚本（不进 TUI、不装配运行时）
    pub selftest: Option<String>,
}

/// 解析结果
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ChatCmd {
    Help,
    Chat(ChatOptions),
}

/// `chat` 的帮助文本（`chat --help` / `chat -h`）
pub const USAGE_CHAT: &str = "\
virlen-cli chat —— 交互式会话（与桌面端共用同一份配置与会话库）

用法:
  virlen-cli chat [选项]

选项:
  --session <id>        续用已有会话（默认新建；会话必须已存在）
  --workspace <path>    工作目录（默认当前目录；相对路径按当前目录解析）
                        ⚠️ 续用 --session 时以**会话记录**为准：记录非空且与本值不同会直接报错
                        （会话的工作目录创建后不可变更）；记录为空时依次回退「设置里的默认
                        工作目录」→ 当前目录，且**不写回会话**
  --provider <id>       指定 Provider 配置 id（默认沿用会话自身 / 设置的默认值）
  --model <id>          指定模型 id（默认沿用会话自身 / 设置的默认值；
                        运行中也可用 `/model` 切换，会话内切换会落库）
  --no-tools            不启用工具（纯问答；与 `run --no-tools` 同义）
  --no-mcp              不启用 MCP 工具（与 `run --no-mcp` 同义）
  --no-tui              强制「顺序输出模式」（纯文本 + 行输入；管道 / CI / 排障时用）
  --tui-selftest <脚本>  无 TTY 跑帧断言脚本（格式见 docs/cli-tui-tech-plan.md §4.6；
                        每一帧会 dump 到临时目录，失败时按输出里的路径去翻）
  -h, --help            显示本帮助

界面内的命令:
  /help  /status  /new  /sessions  /model  /effort  /compress  /usage  /copy  /settings  /theme  /queue  /retry  /edit  /rename  /export  /delete  /bell  /exit（见 `chat` 内的 /help）
  /sessions 不带参数会弹出「最近使用的会话」面板（↑↓ 选 · Enter 切换 · Esc 取消）；
            /sessions <会话id> 直接切（id 可从清单或 `list-session` 复制）。切会话会把消息区
            整块换成新会话的历史预览，工作目录 / 安全策略 / 工具也跟着重算。
  /model  不带参数弹出模型面板（按 **Provider 分组**，顶部可直接输入筛选，点分组头或 ←/→ 折叠）；
          跨供应商也能切（连接跟着换）。/model <id> 只按当前 Provider 解释。
  /effort 查看 / 切换推理强度（模型思考档位）：不带参数弹面板，/effort high 直接设，
          /effort default 恢复跟随 Provider。TUI 里也可直接点输入块元信息行的「强度」。
  /usage  用量账本：默认只看本会话（按类型分桶），/usage all = 全部会话最近 14 天（按天）。
  /copy   复制到系统剪贴板（OSC52）：/copy = 最后一条回复，/copy id = 会话 id，/copy all = 全文。
          ⚠️ 需要终端支持 OSC52（Windows Terminal / iTerm2 / kitty / WezTerm 等）；
             不支持的终端不会报错，但剪贴板里不会有东西。
  /settings  查看 / 修改与桌面端**共享**的配置（同写 app_settings）：不带参数弹出设置面板
             （↑↓ 选 · Enter 改 · Esc 关闭），/settings <键> <值> 直接写（值不合法会报错）。
             可改项: contextWindowTokens / contextThresholdPercent / contextCompressMode /
                     sandboxMode / maxToolRounds /
                     maxIterations / maxTokens / modelRequestRetryCount / memoryNormalTopK /
                     allowEnvPrompt —— 除最后一项（新建会话生效）外都立即生效。
  按键: Enter 提交（回合进行中 = 排队，结束后自动发）· Shift+Enter 换行 · Esc 取消当前回合
        ↑↓ 历史（跨进程保留）· PgUp/PgDn/滚轮 翻页 · Ctrl+C 清空输入 / 取消 / 退出 · Ctrl+D 退出
        敲 `/` 弹命令补全，敲 `@` 弹工程文件补全（↑↓ 选 · Tab 采纳 · Esc 关掉）
  鼠标: 在消息区拖动 = 选中一段（高亮），**松开即复制**（OSC52，与 /copy 同一条通道）；
        Esc 取消选区（有选区时 Ctrl+C 也是复制）；滑上去之后点输入块上方右边的「跳转到底部」回到底部
  授权面板（命令需授权时弹出）: ←/→（或 ↑/↓）选择「拒绝 / 允许」· Enter 确认
                               默认选中「拒绝」—— 不动就回车 = 拒绝

运行模式:
  默认是全屏（alt-screen）TUI：无会话时是首页（字标 + 居中输入块 + 按键提示 + 版本号），
  发出第一句话后换成常规布局（顶部 header、可滚动消息区、底部输入块与状态栏）。
  终端宽度 ≥ 89 列时左侧常驻会话侧边栏（点标题切会话、滚轮翻清单、点 + 新建会话），窄了自动隐藏。
  以下情况自动改用**顺序输出模式**：stdout / stdin 不是终端（重定向 / 管道 / CI）、
  指定了 --no-tui、或终端连续绘制失败超过 5 秒（降级，并在 stderr 说明原因）。
  ⚠️ 全屏模式退出后终端里不留正文（终端回到进入前的屏幕）；需要留下记录请用 --no-tui
     或 `virlen-cli run`。

配色:
  VIRLEN_CLI_THEME=dark|light|mono（默认 dark）· NO_COLOR=1 等同 mono
  界面里也能换：`/theme`（不带参数弹面板）或 `/theme light`
  外置主题：<数据根>/cli-theme.json 或 <数据根>/cli-themes/*.json（自动出现在 /theme 列表里）
  键位忘了就按 F1（帮助浮层；Esc / F1 关闭）

⚠️ 已知限制:
  - Provider 需与 `run` 一致：CLI 只支持 openai / openai responses / anthropic（Gemini 等需前端 JS 桥）。
  - 白名单 / 黑名单 / 跳过目录在桌面端 localStorage，CLI 读不到（按空处理）。
  - 退出即结束：当前回合会被取消（会话与消息已落库，可随时续跑）。退出时会打印
    会话 id 与续连命令（`virlen-cli chat --session <id>`）；用 `--session <id>` 重连时
    会先显示最近 5 条历史，方便预览上次说到哪。
";

/// 解析 `chat` 之后的参数。纯函数 —— 单测直接断言。
pub(crate) fn parse(args: Vec<&str>) -> Result<ChatCmd, String> {
    let mut opts = ChatOptions::default();
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        match arg {
            "-h" | "--help" => return Ok(ChatCmd::Help),
            "--no-tui" => opts.no_tui = true,
            "--no-tools" => opts.no_tools = true,
            "--no-mcp" => opts.no_mcp = true,
            "--session" | "--workspace" | "--provider" | "--model" | "--tui-selftest" => {
                let value = it
                    .next()
                    .ok_or_else(|| format!("选项 {} 缺少取值", arg))?
                    .to_string();
                if value.is_empty() {
                    return Err(format!("选项 {} 的取值不能为空", arg));
                }
                match arg {
                    "--session" => opts.session_id = Some(value),
                    "--workspace" => opts.workspace = Some(value),
                    "--provider" => opts.provider_id = Some(value),
                    "--model" => opts.model_id = Some(value),
                    "--tui-selftest" => opts.selftest = Some(value),
                    _ => unreachable!("选项已在 match 中穷举"),
                }
            }
            other if other.starts_with('-') => {
                return Err(format!(
                    "未知选项: {}（见 `virlen-cli chat --help`）",
                    other
                ));
            }
            other => {
                return Err(format!(
                    "`chat` 不接受位置参数: {}（交互式会话的提问在界面里输入；一次性提问请用 `virlen-cli run`）",
                    other
                ));
            }
        }
    }
    Ok(ChatCmd::Chat(opts))
}

// ==================== 输入来源 ====================

/// 顺序输出模式的输入来源。
///
/// 生产走 `Stdin`（**不长期持锁**：交互应答也读 stdin，持锁会死锁）；
/// 单测走 `Buf`（`Cursor`），因此「多轮 + 斜杠命令 + 退出」这条链是**可测**的。
pub(crate) enum Input<'a> {
    Stdin,
    /// 单测注入用（生产只走 `Stdin`）—— 保留它才知道「生产不持 stdin 锁」这条约束
    #[allow(dead_code)]
    Buf(&'a mut dyn BufRead),
}

impl Input<'_> {
    /// 读一行；返回读到的字节数（0 = EOF）
    pub(crate) fn read_line(&mut self, out: &mut String) -> usize {
        match self {
            Input::Stdin => std::io::stdin().lock().read_line(out).unwrap_or(0),
            Input::Buf(r) => r.read_line(out).unwrap_or(0),
        }
    }
}

// ==================== 入口 ====================

/// `chat` 子命令入口（生产路径：输入走 stdin）。返回进程退出码。
pub(crate) async fn run(
    host: &Arc<dyn HostEnv>,
    cmd: ChatCmd,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let mut input = Input::Stdin;
    run_with(host, cmd, out, err, &mut input).await
}

/// 入口的可测版本（输入可注入）
pub(crate) async fn run_with(
    host: &Arc<dyn HostEnv>,
    cmd: ChatCmd,
    out: &mut dyn Write,
    err: &mut dyn Write,
    input: &mut Input<'_>,
) -> i32 {
    let opts = match cmd {
        ChatCmd::Help => {
            let _ = write!(out, "{}", USAGE_CHAT);
            return EXIT_OK;
        }
        ChatCmd::Chat(o) => o,
    };

    // 无 TTY 的自动化验收（contract-v6）：不装配运行时（不需要库 / Provider / 引擎）
    if let Some(path) = opts.selftest.clone() {
        return selftest::run(std::path::Path::new(&path), out, err);
    }

    // 装配：与 `run` 同一条链（顺序敏感：先读会话记录的工作目录、再装配资源）
    let run_opts = RunOptions {
        session_id: opts.session_id.clone(),
        workspace: opts.workspace.clone(),
        provider_id: opts.provider_id.clone(),
        model_id: opts.model_id.clone(),
        no_tools: opts.no_tools,
        no_mcp: opts.no_mcp,
        ..Default::default()
    };
    let rt = match SessionRuntime::bootstrap_chat(host, run_opts).await {
        Ok(rt) => rt,
        Err(e) => {
            let _ = writeln!(err, "错误: {}", e);
            return EXIT_ERROR;
        }
    };
    if rt.workspace_inferred {
        let _ = writeln!(
            err,
            "[chat] 该会话没有记录工作目录 → 使用 {}（不写回会话）",
            rt.resources.workspace
        );
    }

    let tui_ok = !opts.no_tui && std::io::stdout().is_terminal() && std::io::stdin().is_terminal();
    if tui_ok {
        run_tui(host, rt, out, err, input).await
    } else {
        let reason = if opts.no_tui {
            "--no-tui".to_string()
        } else {
            "stdout / stdin 不是终端（被重定向、包在管道里，或来自 CI）".to_string()
        };
        run_plain(host, rt, out, err, input, Some(reason)).await
    }
}

#[cfg(test)]
mod tests;
