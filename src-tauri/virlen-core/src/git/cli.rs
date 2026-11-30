//! git 子进程的**唯一封装**。
//!
//! ⚠️ 全项目只允许经 [`GitCmd`] 起 git，不得在别处 `Command::new("git")` —— 下面这些姿势
//! 少一样就是一个线上坑（见 `docs/git-management-plan.md` §6 / §7）：
//!
//! | 姿势 | 不做会怎样 |
//! |---|---|
//! | `GIT_TERMINAL_PROMPT=0` + `stdin(null)` | git 在**没人看得见的地方等输入**（要凭据时），界面表现为永久卡住 |
//! | Windows `CREATE_NO_WINDOW` | 每次调用闪一个黑框（GUI 进程起控制台程序） |
//! | 另开线程读走 stdout/stderr | 输出超过管道缓冲（64KB）时子进程写满即阻塞，我们又等它退出 → 死锁 |
//! | 超时 + cancel flag + 进程树回收 | 卡住的 git 收不回来；hook / credential helper 等**子进程**会残留 |
//! | 逐参数 `args([...])` + `--` 分隔 | 参数注入（分支名 / 路径以 `-` 开头会被当成选项） |
//! | 写操作用 [`GitCmd::write`] | 同一仓库并发写 → `index.lock exists` |
//! | 网络操作用 [`GitCmd::network`] | 等凭据的 `ssh` / `git` 会在无人可见处挂住；10 分钟超时才是它的量级 |
//!
//! 另外两条与「读输出」有关的口径：
//! - stdout 保留**原始字节**（[`GitOutput::stdout`]），解码由调用方决定（[`GitOutput::stdout_str`]）；
//! - stderr **原样透传**给用户，不解析它做分支判断（分类靠前置探测 + 退出码，见方案 §7 第 3 条）。

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// 只读命令的默认超时（与 `search_files_by_name` 等既有命令的 30s 口径一致）。
/// 超大仓库的 `status` 是这条超时为谁而设的：宁可失败并报「超时」，也不把界面挂死。
pub const READ_TIMEOUT: Duration = Duration::from_secs(30);

/// 写命令的默认超时（`add` / `commit` / `switch` 在大仓库上会明显更慢；commit 还要跑 hooks）。
pub const WRITE_TIMEOUT: Duration = Duration::from_secs(60);

/// 网络命令（fetch / pull / push / ls-remote）的超时。
///
/// ⚠️ 网络延迟没有上界：大仓库首次 clone 级 fetch、或者一条慢链路，60s 会**误杀**正常运行的操作。
/// 取 10 分钟 —— 它只防「永远等下去」，用户的真实退出手段是面板关闭时的 cancel（`task_manager`）。
pub const NETWORK_TIMEOUT: Duration = Duration::from_secs(600);

/// 轮询间隔：等子进程退出时的检查粒度，也是 cancel / 超时的响应精度。
const POLL_INTERVAL: Duration = Duration::from_millis(40);

/// git 调用失败（含超时 / 取消 / git 不存在）。
#[derive(Debug, Clone)]
pub struct GitError {
    /// 面向用户的简述（不含 stderr 原文）
    pub message: String,
    /// git 的原始 stderr（可能是空；**不加工、不翻译**）
    pub stderr: String,
    /// 退出码（超时 / 取消 / 未启动为 -1）
    pub code: i32,
}

impl std::fmt::Display for GitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)?;
        if !self.stderr.trim().is_empty() {
            write!(f, "\n{}", self.stderr.trim())?;
        }
        Ok(())
    }
}

impl std::error::Error for GitError {}

impl GitError {
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), stderr: String::new(), code: -1 }
    }
}

/// 单次 git 调用的结果。
#[derive(Debug)]
pub struct GitOutput {
    pub code: i32,
    /// 原始 stdout 字节（porcelain 输出是 UTF-8；**别按平台代码页解**，§11.1 的坑）
    pub stdout: Vec<u8>,
    /// stderr 已按 lossy UTF-8 解码（给用户看的）
    pub stderr: String,
}

impl GitOutput {
    pub fn ok(&self) -> bool {
        self.code == 0
    }

    /// stdout 按 UTF-8 解码（非法序列用替换字符，**不猜 GBK** —— 猜错会把路径写坏）
    pub fn stdout_str(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    /// stdout + stderr 合成一段可直接给用户看的文本（**唯一实现**：合并 / 挑选 / 还原共用）。
    ///
    /// ⚠️ git 把**有用的话放在哪一路是不固定的**：`merge` / `cherry-pick` 的冲突清单在 **stdout**
    ///（`CONFLICT (content): …`），警告与凭据提示在 stderr。只回一路就是「用户看不到唯一有用的信息」。
    pub fn joined_text(&self) -> String {
        let mut text = self.stdout_str();
        let stderr = self.stderr.trim_end();
        if !stderr.is_empty() {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(stderr);
        }
        text.trim().to_string()
    }

    /// 退出码非 0 时转成错误（stderr 原文带上）
    pub fn into_result(self, what: &str) -> Result<Self, GitError> {
        if self.ok() {
            Ok(self)
        } else {
            Err(GitError {
                message: format!("git {} 失败（退出码 {}）", what, self.code),
                stderr: self.stderr,
                code: self.code,
            })
        }
    }
}

/// 一条 git 命令（构建器）。用法：
/// ```ignore
/// GitCmd::read(repo).arg("status").arg("--porcelain=v2").run()?;
/// ```
pub struct GitCmd {
    dir: String,
    /// 子命令与它自己的参数（全局选项已由构造器放好）
    args: Vec<String>,
    timeout: Duration,
    /// 运行中随时被置位即中断（由 Tauri 命令壳接 `task_manager` 的 cancel flag）
    cancel: Option<std::sync::Arc<AtomicBool>>,
    /// 写操作 → 走 per-repo 串行队列（见 [`super::lock`]）
    write: bool,
    /// 要喂给 git 标准输入的内容（目前只有提交信息用它：走 stdin 避开 argv 的编码 / 换行差异）
    input: Option<Vec<u8>>,
    /// 额外环境变量（目前只有网络操作设 `GIT_SSH_COMMAND`，见 [`super::remote`]）
    envs: Vec<(String, String)>,
    /// 网络操作 → 额外关掉一切「问凭据」的通道
    network: bool,
}
impl GitCmd {
    /// 只读命令：带 `--no-optional-locks`（读的时候不去抢 index 锁，避免干扰用户在编辑器 / 终端里的 git）
    pub fn read(dir: &str) -> Self {
        Self {
            dir: dir.to_string(),
            args: vec![
                "-c".into(),
                "core.quotepath=false".into(),
                "--no-optional-locks".into(),
            ],
            timeout: READ_TIMEOUT,
            cancel: None,
            write: false,
            input: None,
            envs: Vec::new(),
            network: false,
        }
    }

    /// 写命令：**不**带 `--no-optional-locks`（写操作本来就该拿锁），并走 per-repo 串行队列
    pub fn write(dir: &str) -> Self {
        Self {
            dir: dir.to_string(),
            args: vec!["-c".into(), "core.quotepath=false".into()],
            timeout: WRITE_TIMEOUT,
            cancel: None,
            write: true,
            input: None,
            envs: Vec::new(),
            network: false,
        }
    }
    pub fn arg(mut self, a: impl Into<String>) -> Self {
        self.args.push(a.into());
        self
    }

    /// 追加一组位置参数（**每个元素逐个传参**，不是拼成一行给 shell）
    pub fn args<I, S>(mut self, list: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args.extend(list.into_iter().map(Into::into));
        self
    }

    /// 路径参数：先补 `--` 再逐个追加，杜绝「路径以 `-` 开头被当成选项」
    pub fn paths<I, S>(mut self, list: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args.push("--".into());
        self.args.extend(list.into_iter().map(Into::into));
        self
    }

    pub fn timeout(mut self, t: Duration) -> Self {
        self.timeout = t;
        self
    }

    pub fn cancel(mut self, flag: &std::sync::Arc<AtomicBool>) -> Self {
        self.cancel = Some(flag.clone());
        self
    }

    /// `Option` 形式（命令壳把 `task_manager` 的 cancel flag 一路带下来时用）
    pub fn cancel_opt(mut self, flag: Option<&std::sync::Arc<AtomicBool>>) -> Self {
        self.cancel = flag.cloned();
        self
    }

    /// 追加一个环境变量（**只覆盖这一次调用**，不污染进程环境）
    pub fn env(mut self, key: &str, value: impl Into<String>) -> Self {
        self.envs.push((key.to_string(), value.into()));
        self
    }

    /// 标记为**网络操作**：超时放宽到 [`NETWORK_TIMEOUT`]，并关掉一切「在终端里等输入」的通道。
    ///
    /// ⚠️ 关的是**终端交互**，不是凭据助手（见 [`super::remote`] 模块头）：应用内没有任何输入框，
    /// 任何「等输入」在这里都等于永久卡住 —— 所以 `GIT_TERMINAL_PROMPT=0` + 摘掉 askpass
    /// （见 `run_inner`）。HTTPS 的真凭据由系统 git 凭据助手在应用之外取好，git 子进程只管发请求。
    pub fn network(mut self) -> Self {
        self.timeout = NETWORK_TIMEOUT;
        self.network = true;
        self
    }

    /// 喂标准输入（内容写完即关管道 —— 不能只写不关，git 会一直等 EOF）
    pub fn stdin_bytes(mut self, data: Vec<u8>) -> Self {
        self.input = Some(data);
        self
    }

    /// 测试专用：看清楚最终会传给 git 的参数。
    ///
    /// 存在的理由：有几条口径是「**没有**某个参数」才算对（典型：网络命令不得塞
    /// `-c credential.helper=`），只能从参数表上反向钉。
    #[cfg(test)]
    pub(crate) fn debug_args(&self) -> &[String] {
        &self.args
    }

    /// 执行（写命令持 per-repo 锁）。
    pub fn run(self) -> Result<GitOutput, GitError> {
        if self.write {
            let key = self.dir.clone();
            crate::git::lock::with_repo_lock(&key, || self.run_inner())
        } else {
            self.run_inner()
        }
    }

    /// 在**已持有仓库锁**的闭包里执行（跳过 [`with_repo_lock`]）。
    ///
    /// ⚠️ 只给「先读后写、必须原子」的复合操作（如 stash 先按 oid 解析 `stash@{n}` 再 drop）：
    /// 锁是 `std::sync::Mutex`，**不可重入** —— 在 `with_repo_lock` 里再调 [`Self::run`] 会死锁。
    pub(crate) fn run_in_lock(self) -> Result<GitOutput, GitError> {
        self.run_inner()
    }

    fn run_inner(self) -> Result<GitOutput, GitError> {
        let mut cmd = Command::new("git");
        cmd.current_dir(&self.dir).args(&self.args);
        for (k, v) in &self.envs {
            cmd.env(k, v);
        }
        if self.network {
            // ⚠️ 只关「在终端里问」的通道（凭据策略见 `git::remote` 模块头）：界面没有地方能回答它，
            //    等下去就是永久卡住。askpass 一律**移除**（置空串比不置更坏：git 会去 exec 一个空命令，
            //    报出一个更难懂的错）。⚠️ 这里**不动** `credential.helper`：HTTPS 的令牌由用户自己的
            //    凭据助手（GCM / store / 钥匙串）提供，应用不保存任何凭据。
            cmd.env_remove("GIT_ASKPASS").env_remove("SSH_ASKPASS");
        }
        exec(cmd, self.timeout, self.cancel.as_deref(), self.input)
    }
}

/// 直接跑一条 git（用于 `--version` 这种没有仓库上下文的场景）。
pub fn run_bare(args: &[&str], timeout: Duration) -> Result<GitOutput, GitError> {
    let mut cmd = Command::new("git");
    cmd.args(args);
    exec(cmd, timeout, None, None)
}

/// 统一的 spawn + 读管道 + 超时/取消 + 收尸。
fn exec(
    mut cmd: Command,
    timeout: Duration,
    cancel: Option<&AtomicBool>,
    input: Option<Vec<u8>>,
) -> Result<GitOutput, GitError> {
    cmd.stdin(if input.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    })
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
        // 要凭据时立刻失败，而不是在无人可见处等输入（fail-closed）
        .env("GIT_TERMINAL_PROMPT", "0")
        // 这三个变量若从父进程漏进来，`-C <dir>` 会被无视（git 会去操作另一个仓库）
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE");

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            GitError::new("未检测到 git：请先安装 Git 并确保它在 PATH 中")
        } else {
            GitError {
                message: format!("无法启动 git: {}", e),
                stderr: String::new(),
                code: -1,
            }
        }
    })?;

    let pid = child.id();
    let mut in_pipe = child.stdin.take();
    let mut out_pipe = child.stdout.take();
    let mut err_pipe = child.stderr.take();

    // 标准输入另开一线程写完即 drop（关管道）—— git 读到 EOF 才会开始干活；
    // 内容通常只有一条提交信息，写不完也绝不会卡住（管道有缓冲）。
    if let Some(data) = input {
        std::thread::spawn(move || {
            if let Some(p) = in_pipe.as_mut() {
                let _ = p.write_all(&data);
            }
            drop(in_pipe.take());
        });
    }

    // ⚠️ 必须另开线程持续读走管道：输出超过管道缓冲会写满，子进程随之阻塞，
    //    而我们正等着它退出 —— 那就是死锁（超大仓库的 status / checkout 输出很容易超 64KB）。
    let out_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(p) = out_pipe.as_mut() {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });
    let err_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(p) = err_pipe.as_mut() {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });

    let deadline = Instant::now() + timeout;
    let mut cancelled = false;
    let mut timed_out = false;
    let code: Option<i32> = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) => {}
            Err(_) => break None,
        }
        if cancel.map(|c| c.load(Ordering::SeqCst)).unwrap_or(false) {
            cancelled = true;
        } else if Instant::now() >= deadline {
            timed_out = true;
        }
        if cancelled || timed_out {
            // 先收进程树再收本体：hook / credential helper 这些**子进程**也持有管道，
            // 只 kill 本体的话下面的 join 会一直等它们松手。
            crate::agent::process_tree::kill_process_tree(pid);
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(POLL_INTERVAL);
    };

    let stdout = out_handle.join().unwrap_or_default();
    let stderr_bytes = err_handle.join().unwrap_or_default();
    let stderr = String::from_utf8_lossy(&stderr_bytes).into_owned();

    if cancelled {
        return Err(GitError {
            message: "git 操作已取消".into(),
            stderr: String::new(),
            code: -1,
        });
    }
    if timed_out {
        return Err(GitError {
            message: format!("git 操作超时（{}s）", timeout.as_secs()),
            stderr: String::new(),
            code: -1,
        });
    }

    Ok(GitOutput {
        // 信号终止（如被杀）时为 None —— 报成 -1，交由调用方按失败处理
        code: code.unwrap_or(-1),
        stdout,
        stderr,
    })
}
