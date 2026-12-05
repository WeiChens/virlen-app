//! `virlen-cli` —— Virlen 的 headless 入口（命令实现本体，不是空壳）
//!
//! ```text
//! virlen-cli config get|set|path ...            读 / 写配置（与 GUI 同一份 `app_settings`）
//! virlen-cli run [选项] <prompt>                无界面跑一次 agent（headless 对话）
//! virlen-cli chat [选项]                        交互式会话（内联视口 TUI；非终端自动降级）
//! virlen-cli list-session | list-agent          列出会话 / Agent
//! virlen-cli provider <add|edit|rm|list|test>   交互式管理供应商配置
//! virlen-cli agent <add|edit|rm|list>           交互式管理 Agent 配置
//! virlen-cli memory <list|redistill|runs|export|integrity>  长期记忆（列出 / 再蒸馏 / 整理流水 / 导出 JSON / 引用完整性自检）
//! ```
//!
//! 命令实现住 lib 而非 bin：bin 目标无法被单测引用。三方分工（各只依赖内层）：`virlen-core`（引擎 /
//! 持久化 / 沙盒 / 安全 / RAG / 视觉，零 `tauri::`）← 本 crate（headless 命令 + TUI）← `virlen-app`（GUI 壳）。
//!
//! 与 GUI 同一份数据：库路径由 `HostEnv::data_dir()` 决定（`CliHost` 默认值与 Tauri `app_data_dir()` 同形），
//! 故 `config set` 改的就是桌面端读的那份 `app_settings`。输出文案用中文，JSON 输出保持原样可直接解析。

mod config;
// 工具结果的差异解析与 unified 排版（TUI 与顺序输出模式**共用一份**，见 `diff.rs` 文件头）
mod diff;
mod list;
mod memory;
mod run;
mod session;
mod session_rt;
mod tui;
mod usage;
// 配置向导：`provider` / `agent` 两个交互式子命令 + 共用设施
// （`wizard` 问答原语 / `settings_edit` 数组键的按 id 增删改）
mod agent;
mod provider;
mod settings_edit;
mod wizard;

use std::io::Write;
use std::sync::Arc;
use virlen_core::agent::host::HostEnv;
use virlen_core::host::CliHost;

/// 成功
pub const EXIT_OK: i32 = 0;
/// 运行期失败（键不存在 / 库打不开 / 读写失败）
pub const EXIT_ERROR: i32 = 1;
/// 用法错误（未知命令、参数个数不对）
pub const EXIT_USAGE: i32 = 2;

/// 解析后的命令
#[derive(Debug, PartialEq)]
pub(crate) enum Command {
    Help,
    Version,
    Config(config::ConfigCmd),
    Run(run::RunCmd),
    Chat(tui::ChatCmd),
    ListSessions(list::SessionsCmd),
    ListAgents(list::AgentsCmd),
    Session(session::SessionCmd),
    /// 长期记忆（查看 / 导出 JSON）
    Memory(memory::MemoryCmd),
    Usage(usage::UsageCmd),
    Provider(provider::ProvCmd),
    Agent(agent::AgentCmd),
}

/// 帮助文本（`help` / `--help` / 用法错误时一并打印）
pub const USAGE: &str = "\
Virlen CLI（headless）—— 与桌面端读写同一份配置（app_settings 表）

用法:
  virlen-cli config get [key ...]        读取配置；不指定 key 时输出全部（JSON）
  virlen-cli config set [--string] <key> <value>
                                         写入配置；value 优先按 JSON 解析
                                         （true / 123 / [\"a\"] / {\"k\":1}），
                                         --string 强制按字符串写入
  virlen-cli config path                 打印实际使用的库文件路径（应与 GUI 相同）
                                         库尚未创建时也返回 0，仅在 stderr 给出提示
  virlen-cli run [选项] <prompt>         无界面跑一次 agent（headless；`run --help` 看选项）
  virlen-cli chat [选项]                   交互式会话（与桌面端共用同一份会话库；
                                         内联视口 TUI，输入框钉在底部；`chat --help` 看选项）
                                         非终端（管道 / 重定向 / CI）或 `--no-tui` 时
                                         自动改用顺序输出模式；终端连续失败超 5s 也会降级
  virlen-cli list-session [-g agent|workdir] [--limit N] [--json]
                                         列出会话（与桌面端同一份库；`--help` 看说明）
  virlen-cli list-agent [--json]         列出 Agent（app_settings.agents）
  virlen-cli session <show|search|rm|purge>
                                         会话管理：查看一条会话 / 检索历史正文 /
                                         删除会话 / 回收孤儿消息（`session --help` 看说明）
  virlen-cli memory <list|redistill|runs|export|integrity>
                                         长期记忆：列出记忆 / 再蒸馏（把 AI 写下的合并成更少条目）/
                                         看整理流水 / 导出 JSON / 核验详情正文引用完整性
                                         （与桌面端同一份库与同一份 core 实现，`memory --help` 看说明）
  virlen-cli usage [选项]                用量账本（token 统计；`usage --help` 看选项）
                                         只统计 token，不显示费用（价目表在前端 TS）
  virlen-cli provider <add|edit|rm|list|test>
                                         交互式管理供应商配置（逐步录入 → 验证 → 写入）
  virlen-cli agent <add|edit|rm|list>   交互式管理 Agent 配置（逐步录入）
  virlen-cli help | --help | -h          显示本帮助
  virlen-cli version | --version | -V    显示版本

环境变量:
  VIRLEN_DATA_DIR      覆盖数据目录。默认 <平台数据根>/JianWeichen.virlen，与 GUI 一致
  VIRLEN_RESOURCE_DIR  覆盖资源目录（只影响需要资源文件的工具）

退出码:
  0 成功    1 失败（键不存在 / 库打不开 / 读写失败）    2 用法错误
";

/// 解析参数（`args` **不含**程序名本身）。纯函数 —— 单测直接断言它。
pub(crate) fn parse_args(args: &[String]) -> Result<Command, String> {
    let mut it = args.iter().map(String::as_str);
    let Some(first) = it.next() else {
        // 不带参数 = 看帮助（比静默退出更友好）
        return Ok(Command::Help);
    };
    match first {
        "help" | "--help" | "-h" => Ok(Command::Help),
        "version" | "--version" | "-V" => Ok(Command::Version),
        "config" => config::parse(it.collect()).map(Command::Config),
        "run" => run::parse(it.collect()).map(Command::Run),
        "chat" => tui::parse(it.collect()).map(Command::Chat),
        "list-session" | "list-sessions" => {
            list::parse_sessions(it.collect()).map(Command::ListSessions)
        }
        "list-agent" | "list-agents" => list::parse_agents(it.collect()).map(Command::ListAgents),
        "session" | "sessions" => session::parse(it.collect()).map(Command::Session),
        "memory" | "memories" => memory::parse(it.collect()).map(Command::Memory),
        "usage" | "usage-stats" => usage::parse(it.collect()).map(Command::Usage),
        "provider" => provider::parse(it.collect()).map(Command::Provider),
        "agent" => agent::parse(it.collect()).map(Command::Agent),
        other => Err(format!("未知命令: {}", other)),
    }
}

/// CLI 主入口。
///
/// `args` 为 `std::env::args()` 去掉程序名后的部分；输出走注入的 `out` / `err`
/// （不直接读全局流 → 单测可以用 `Vec<u8>` 断言输出）。
/// 返回进程退出码，由 bin 的 `main` 交给 `std::process::exit`。
///
/// ⚠️ **退出前收掉本进程起的后台服务**：`start_background_service` 起的进程寿命长于一次命令，
/// 若不管它们，`virlen-cli run` 结束后会留下孤儿 dev server（Job 的 KILL_ON_JOB_CLOSE 只是进程被
/// 强杀时的兜底，正常情况下应当显式终止并给个交代）。
pub async fn run(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let code = run_dispatch(args, out, err).await;
    let stopped = virlen_core::agent::native_tools::kill_all_services();
    if stopped > 0 {
        let _ = writeln!(err, "已终止 {stopped} 个后台服务");
    }
    // MCP 服务器同样是本进程起的：收尾时逐个关掉（stdio 子进程会连带杀掉进程树）；
    // Job 的 KILL_ON_JOB_CLOSE 只在进程被强杀时生效，正常退出要显式关。
    virlen_core::mcp::host().kill_all().await;
    code
}

/// 子命令分发（退出码由 [`run`] 收尾后返回）。
async fn run_dispatch(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    match parse_args(args) {
        Err(e) => {
            let _ = writeln!(err, "错误: {}\n\n{}", e, USAGE);
            EXIT_USAGE
        }
        Ok(Command::Help) => {
            let _ = write!(out, "{}", USAGE);
            EXIT_OK
        }
        Ok(Command::Version) => {
            let _ = writeln!(out, "virlen-cli {}", env!("CARGO_PKG_VERSION"));
            EXIT_OK
        }
        // 只有真正要读写的子命令才去推导宿主 / 打开库：
        // `help` / `version` 因此不会因为「数据目录不可用」而失败。
        Ok(Command::Config(cmd)) => {
            let host: Arc<dyn HostEnv> = Arc::new(CliHost::from_env());
            config::run(host.as_ref(), cmd, out, err).await
        }
        // `run` 需要把宿主**交给引擎**（`Arc<dyn HostEnv>`），故在此构造后按引用传入
        Ok(Command::Run(cmd)) => {
            let host: Arc<dyn HostEnv> = Arc::new(CliHost::from_env());
            run::run(&host, cmd, out, err).await
        }
        // `chat`（交互式）：同样把宿主交给引擎与（TUI / 顺序输出）两条实现
        Ok(Command::Chat(cmd)) => {
            let host: Arc<dyn HostEnv> = Arc::new(CliHost::from_env());
            tui::run(&host, cmd, out, err).await
        }
        // 列表类命令同样需要 `Arc<dyn HostEnv>`（打开会话库）
        Ok(Command::ListSessions(cmd)) => {
            let host: Arc<dyn HostEnv> = Arc::new(CliHost::from_env());
            list::run_sessions(&host, cmd, out, err).await
        }
        Ok(Command::ListAgents(cmd)) => {
            let host: Arc<dyn HostEnv> = Arc::new(CliHost::from_env());
            list::run_agents(&host, cmd, out, err).await
        }
        // 会话管理（查看 / 检索 / 删除 / 回收）：同样需要 `Arc<dyn HostEnv>`
        Ok(Command::Session(cmd)) => {
            let host: Arc<dyn HostEnv> = Arc::new(CliHost::from_env());
            session::run(&host, cmd, out, err).await
        }
        // 长期记忆（列表 / 导出）：需要宿主（库路径）
        Ok(Command::Memory(cmd)) => {
            let host: Arc<dyn HostEnv> = Arc::new(CliHost::from_env());
            memory::run(&host, cmd, out, err).await
        }
        // 用量账本（只读）：与桌面端同一份 `usage_ledger`
        Ok(Command::Usage(cmd)) => {
            let host: Arc<dyn HostEnv> = Arc::new(CliHost::from_env());
            usage::run(&host, cmd, out, err).await
        }
        // 配置向导：两条都是交互式命令（非终端时自己在入口给出用法错误，不会挂住）
        Ok(Command::Provider(cmd)) => {
            let host: Arc<dyn HostEnv> = Arc::new(CliHost::from_env());
            provider::run(&host, cmd, out, err).await
        }
        Ok(Command::Agent(cmd)) => {
            let host: Arc<dyn HostEnv> = Arc::new(CliHost::from_env());
            agent::run(&host, cmd, out, err).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn empty_args_show_help() {
        assert_eq!(parse_args(&[]), Ok(Command::Help));
        for a in ["help", "--help", "-h"] {
            assert_eq!(parse_args(&args(&[a])), Ok(Command::Help));
        }
        for a in ["version", "--version", "-V"] {
            assert_eq!(parse_args(&args(&[a])), Ok(Command::Version));
        }
    }

    /// `config set` 的值：能当 JSON 解析就当 JSON，否则当字符串（裸值不必手动加引号）
    #[test]
    fn set_parses_value_as_json_then_falls_back_to_string() {
        let cmd = parse_args(&args(&["config", "set", "maxTokens", "4096"])).unwrap();
        assert_eq!(
            cmd,
            Command::Config(config::ConfigCmd::Set {
                key: "maxTokens".into(),
                value: json!(4096),
            })
        );

        let cmd = parse_args(&args(&["config", "set", "defaultSelectModel", "gpt-4o"])).unwrap();
        assert_eq!(
            cmd,
            Command::Config(config::ConfigCmd::Set {
                key: "defaultSelectModel".into(),
                value: Value::String("gpt-4o".into()),
            })
        );

        let cmd = parse_args(&args(&["config", "set", "providers", r#"[{"id":"p1"}]"#])).unwrap();
        assert_eq!(
            cmd,
            Command::Config(config::ConfigCmd::Set {
                key: "providers".into(),
                value: json!([{ "id": "p1" }]),
            })
        );
    }

    /// `--string` 强制按字符串写入：`4096` 是数字，但加上开关就是字符串 "4096"
    #[test]
    fn set_string_flag_forces_string_value() {
        let cmd = parse_args(&args(&["config", "set", "--string", "someId", "4096"])).unwrap();
        assert_eq!(
            cmd,
            Command::Config(config::ConfigCmd::Set {
                key: "someId".into(),
                value: Value::String("4096".into()),
            })
        );
    }

    /// 用法错误必须是「可读的用法提示」而不是 panic
    #[test]
    fn usage_errors_are_reported() {
        assert!(parse_args(&args(&["nope"])).is_err());
        assert!(parse_args(&args(&["config"])).is_err());
        assert!(parse_args(&args(&["config", "nope"])).is_err());
        assert!(parse_args(&args(&["config", "set", "only-key"])).is_err());
        assert!(parse_args(&args(&["config", "set", "a", "b", "c"])).is_err());
        assert!(parse_args(&args(&["config", "set", "--string", "a"])).is_err());
    }

    #[tokio::test]
    async fn help_and_version_do_not_touch_the_database() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        assert_eq!(run(&[], &mut out, &mut err).await, EXIT_OK);
        assert!(String::from_utf8(out).unwrap().contains("用法:"));

        let mut out = Vec::new();
        assert_eq!(
            run(&args(&["version"]), &mut out, &mut err).await,
            EXIT_OK
        );
        assert!(String::from_utf8(out).unwrap().starts_with("virlen-cli "));
    }

    #[tokio::test]
    async fn unknown_command_exits_with_usage_code() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        assert_eq!(
            run(&args(&["nope"]), &mut out, &mut err).await,
            EXIT_USAGE
        );
        assert!(String::from_utf8(err).unwrap().contains("未知命令"));
    }
}
