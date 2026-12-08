use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::AppHandle;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

use virlen_core::host::HostEnv;

#[derive(Serialize)]
pub struct EnvInfo {
    pub os: String,
    pub os_version: String,
    pub cwd: String,
    pub tools: Vec<ToolVersion>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct ToolVersion {
    pub name: String,
    pub version: String,
}

/// 单条版本探测的超时。
///
/// 探测的就是 `<tool> --version`，正常几十毫秒；超过这个值一定是挂住了（包管理器在等锁、
/// 首次运行要解压 / 编译）。**宁可当作「没有这个工具」也不能把调用方挂死** —— 这条链路的
/// 消费方是「建会话时组装系统提示词」，不是后台任务。
const PROBE_TIMEOUT: Duration = Duration::from_secs(8);

/// 环境信息落盘缓存的有效期。工具版本是慢变量，一天一次足够。
const CACHE_TTL_MS: u64 = 24 * 60 * 60 * 1000;

/// 缓存文件名（落在宿主数据目录，与 `phone-identity.json` 等同一处）。
const CACHE_FILE: &str = "env-info.json";

/// 落盘缓存：**只存 os / 版本 / 工具表**。
///
/// `cwd` 刻意不缓存 —— 它是「当前进程的工作目录」这一运行态事实，跨启动可能变，
/// 缓存下来就会把旧的目录写进系统提示词。
#[derive(Serialize, Deserialize, Clone)]
struct EnvInfoCache {
    os: String,
    os_version: String,
    tools: Vec<ToolVersion>,
    fetched_at: u64,
}

fn data_dir(app: &AppHandle) -> PathBuf {
    crate::host::TauriHost::new(app.clone()).data_dir()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 获取 OS 版本字符串
fn get_os_version() -> String {
    #[cfg(target_os = "windows")]
    {
        let mut command = Command::new("cmd");
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
        command.args(["/c", "ver"]);
        spawn_with_timeout(&mut command, PROBE_TIMEOUT)
            .and_then(|o| {
                if o.status.success() {
                    let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
                    if s.is_empty() { None } else { Some(s) }
                } else {
                    None
                }
            })
            .unwrap_or_default()
    }

    #[cfg(target_os = "macos")]
    {
        let mut command = Command::new("sw_vers");
        command.arg("-productVersion");
        spawn_with_timeout(&mut command, PROBE_TIMEOUT)
            .and_then(|o| {
                if o.status.success() {
                    let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
                    if s.is_empty() { None } else { Some(s) }
                } else {
                    None
                }
            })
            .unwrap_or_default()
    }

    #[cfg(target_os = "linux")]
    {
        std::fs::read_to_string("/etc/os-release")
            .ok()
            .and_then(|content| {
                for line in content.lines() {
                    if line.starts_with("PRETTY_NAME=") {
                        return Some(
                            line.trim_start_matches("PRETTY_NAME=")
                                .trim_matches('"')
                                .to_string(),
                        );
                    }
                }
                None
            })
            .unwrap_or_else(|| "Linux".to_string())
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        String::new()
    }
}

/// 起子进程并在 `timeout` 内等它结束；超时就杀掉，按「没有这个工具」处理。
///
/// 不用 `Command::output()`：它**没有超时**，一条挂住的 `pnpm --version`（等锁 / 首次运行）
/// 会把调用方一起挂住。std 没有免费的「带超时等待」，所以自己轮询 `try_wait`（探测是 IO 等待，
/// 5ms 一次的轮询成本可以忽略）。
fn spawn_with_timeout(cmd: &mut Command, timeout: Duration) -> Option<std::process::Output> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            // 已退出：把两个管道读干净拿输出（对已回收的子进程再 wait 一次是幂等的）
            Ok(Some(_)) => return child.wait_with_output().ok(),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(_) => {
                let _ = child.kill();
                return None;
            }
        }
    }
}

/// 执行命令并取第一行非空输出（先 stdout，失败则 stderr）。
/// Windows 上 npm / pnpm / yarn 本质是 .cmd，`Command::new("npm")` 可能找不到 → 统一走 `cmd /c`。
fn get_tool_version(cmd: &str, args: &[&str]) -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        // Windows: 通过 cmd /c 执行，确保 .cmd/.bat 能被 PATH 找到
        let full_cmd = format!("{} {}", cmd, args.join(" "));
        let mut command = Command::new("cmd");
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
        command.args(["/c", &full_cmd]);
        capture_output(spawn_with_timeout(&mut command, PROBE_TIMEOUT)?)
    }

    #[cfg(not(target_os = "windows"))]
    {
        // macOS/Linux: 直接执行（脚本文件有 shebang，PATH 解析正常）
        let mut command = Command::new(cmd);
        command.args(args);
        capture_output(spawn_with_timeout(&mut command, PROBE_TIMEOUT)?)
    }
}

/// 取版本号第一行：非零退出视为无效；stdout 为空再读 stderr（`java -version` 写 stderr）。
fn capture_output(output: std::process::Output) -> Option<String> {
    // 命令执行失败（找不到命令、退出码非零），不纳入结果
    if !output.status.success() {
        return None;
    }

    let s = {
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !stdout.is_empty() {
            stdout
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            if stderr.is_empty() {
                return None;
            }
            stderr
        }
    };

    // 只取第一行
    Some(s.lines().next()?.trim().to_string())
}

fn os_platform() -> &'static str {
    if cfg!(target_os = "windows") {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "macOS"
    } else if cfg!(target_os = "linux") {
        "Linux"
    } else {
        std::env::consts::OS
    }
}

fn current_dir_string() -> String {
    std::env::current_dir()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default()
}

/// 常见工具检测列表：(显示名称, 执行命令, 参数)。
///
/// ⚠️ **数组顺序就是提示词里的行顺序**（前端 `formatEnvInfo` 逐行输出）：增删 / 重排会改变
/// 系统提示词，进而影响 prompt cache 命中。所以并发探测后必须**按下标回填**（见 `probe_tools`）。
const CHECKS: &[(&str, &str, &[&str])] = &[
    ("Node.js", "node", &["--version"]),
    ("npm", "npm", &["--version"]),
    ("pnpm", "pnpm", &["--version"]),
    ("Yarn", "yarn", &["--version"]),
    ("Rustc", "rustc", &["--version"]),
    ("Cargo", "cargo", &["--version"]),
    ("Python", "python", &["--version"]),
    ("Python3", "python3", &["--version"]),
    ("Go", "go", &["version"]),
    ("Git", "git", &["--version"]),
    ("Java", "java", &["-version"]),
    ("Deno", "deno", &["--version"]),
    ("Bun", "bun", &["--version"]),
];

/// 并发探测全部工具；结果顺序 = `CHECKS` 顺序（join 顺序与 spawn 顺序一致）。
///
/// 为什么要并发：本机实测 13 条**串行** ≈ 1.6s（`python --version` 单条 280ms，Windows 上
/// 每条还要多套一层 `cmd /c`）；并发后墙钟 = 其中最慢的一条。
fn probe_tools() -> Vec<ToolVersion> {
    let handles: Vec<_> = CHECKS
        .iter()
        .map(|&(name, cmd, args)| {
            std::thread::spawn(move || {
                get_tool_version(cmd, args).map(|version| ToolVersion {
                    name: name.to_string(),
                    version,
                })
            })
        })
        .collect();
    handles
        .into_iter()
        .filter_map(|handle| handle.join().ok().flatten())
        .collect()
}

fn cache_path(app: &AppHandle) -> PathBuf {
    data_dir(app).join(CACHE_FILE)
}

fn read_cache(app: &AppHandle) -> Option<EnvInfoCache> {
    let raw = std::fs::read_to_string(cache_path(app)).ok()?;
    serde_json::from_str(&raw).ok()
}

/// 原子写（临时文件 + rename）：与 `commands::phone_device` 同一口径，避免半截 JSON。
/// 任何一步失败都只放弃缓存 —— 缓存丢了最多多探一次，不能影响正确性。
fn write_cache(app: &AppHandle, cache: &EnvInfoCache) {
    let path = cache_path(app);
    let Some(parent) = path.parent() else { return };
    if std::fs::create_dir_all(parent).is_err() {
        return;
    }
    let Ok(json) = serde_json::to_string_pretty(cache) else {
        return;
    };
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, json).is_err() {
        return;
    }
    if std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// 组装环境信息（**阻塞**：会 spawn 十来个进程）。
fn build_env_info(app: &AppHandle) -> EnvInfo {
    let cwd = current_dir_string();
    let cached = read_cache(app);
    // 新鲜缓存：一次子进程都不起（首启动之后的所有冷启动都走这一支）
    if let Some(hit) = cached
        .as_ref()
        .filter(|c| now_ms().saturating_sub(c.fetched_at) <= CACHE_TTL_MS)
    {
        return EnvInfo {
            os: hit.os.clone(),
            os_version: hit.os_version.clone(),
            cwd,
            tools: hit.tools.clone(),
        };
    }

    let os_version = get_os_version();
    let mut tools = probe_tools();
    // 一个都没探到（PATH 里确实没有 / 被杀软挡住 / 全部超时）：沿用旧缓存里的工具表，
    // 比「突然说这台机器什么工具都没有」更接近事实
    if tools.is_empty() {
        if let Some(old) = &cached {
            tools = old.tools.clone();
        }
    }

    let cache = EnvInfoCache {
        os: os_platform().to_string(),
        os_version,
        tools,
        fetched_at: now_ms(),
    };
    write_cache(app, &cache);
    let EnvInfoCache {
        os,
        os_version,
        tools,
        ..
    } = cache;
    EnvInfo {
        os,
        os_version,
        cwd,
        tools,
    }
}

/// 兜底：阻塞任务 panic / 被运行时丢弃时也要给前端一份能用的结构。
fn fallback_env_info() -> EnvInfo {
    EnvInfo {
        os: os_platform().to_string(),
        os_version: String::new(),
        cwd: current_dir_string(),
        tools: Vec::new(),
    }
}

/// 系统环境信息（OS / cwd / 常见工具版本）—— 组装系统提示词时用，24h 内复用落盘缓存。
///
/// ⚠️ 两条性能口径（改动前这一步占启动链路的大头）：
/// 1. **必须 `async` + `spawn_blocking`**：非 async 的 `#[tauri::command]` 会占住 IPC 线程，
///    而这里要 spawn 十几个子进程；
/// 2. **前端不要 await 它**（`services/env-service.ts::initEvnService` 只做预热）：
///    首次建会话之前拿到就行，不该挡住首帧（见 `main.ts`）。
#[tauri::command]
pub async fn get_env_info(app: AppHandle) -> EnvInfo {
    tauri::async_runtime::spawn_blocking(move || build_env_info(&app))
        .await
        .unwrap_or_else(|_| fallback_env_info())
}
