//! 会话工作目录切换 —— 校验 / 规范化 / 落库，以及系统提示词里那段「当前工作目录」的同步。
//!
//! 为什么放在 core 而不是 CLI：工作目录同时决定**三件事**（工具 cwd 与沙盒可写根、系统提示词里的
//! 环境说明、项目规则文件从哪读）。桌面端与 CLI 都有切换入口（桌面端右键菜单、CLI `/cd`），
//! 两侧必须走同一套校验与同一条写回路径 —— 两份实现在「什么算合法目录」「提示词要不要跟着改」
//! 上迟早分叉。
//!
//! ## 与「工作目录不可变」的关系（别误读）
//!
//! CLI `session_rt::resolve_workspace` 拒绝的是**隐式覆盖**：续跑时 `--workspace` 与记录不同就报错，
//! 因为当年那个 bug 是「cwd 顶掉会话记录 → 模型在另一个项目里读写文件，脏值还写回桌面端可见的会话」。
//! 本模块是**用户显式要求换目录**：校验通过后写回会话，于是记录仍是唯一权威值，
//! 桌面端 / CLI / 引擎看到的是同一个目录。

use std::path::{Path, PathBuf};

use crate::agent::types::Session;
use crate::sandbox::paths::{expand_user_path, same_path_key};
use crate::session_db::SessionRepo;

/// 系统提示词里「当前工作目录」那一行的前缀（与 TS `services/env-service.ts::formatEnvInfo`、
/// CLI `session_rt/resources.rs` 的环境段同一口径）
pub const WORKDIR_LINE_PREFIX: &str = "- Current working directory:";

/// 一次成功切换的结果
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceSwitch {
    /// 切换前的目录（会话原本没有记录时为 `None`）
    pub from: Option<String>,
    /// 切换后的目录（已规范化）
    pub to: String,
}

impl WorkspaceSwitch {
    /// 这次调用是不是真的换了目录（同目录 → 只是一次确认）
    pub fn changed(&self) -> bool {
        self.from.as_deref() != Some(self.to.as_str())
    }
}

/// 规范化并校验一个工作目录。
///
/// - `~` / `%USERPROFILE%` 用 `sandbox::paths::expand_user_path` 展开（与工具侧的路径展开**同一份**
///   实现，禁止在别处另写一份）；
/// - 相对路径按 `base` 解析（CLI 传当前会话的工作目录，于是 `/cd ..` 是「上一级」而不是「进程 cwd 的上一级」）；
/// - 必须**存在且是目录**，再 canonicalize（换到一个不存在的目录，接下来每一次工具调用都会失败）。
///
/// 不写回会话：调用方决定（它才知道还要重建哪些内存快照）。
pub fn normalize_workspace(raw: &str, base: &Path) -> Result<String, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("工作目录不能为空".to_string());
    }
    let expanded = expand_user_path(raw);
    let p = PathBuf::from(&expanded);
    let abs = if p.is_absolute() { p } else { base.join(p) };
    if !abs.exists() {
        return Err(format!("目录不存在: {}", abs.display()));
    }
    if !abs.is_dir() {
        return Err(format!("不是目录: {}", abs.display()));
    }
    let canon = dunce::canonicalize(&abs)
        .map_err(|e| format!("目录不可用 ({}): {}", abs.display(), e))?;
    Ok(canon.to_string_lossy().to_string())
}

/// 把系统提示词里的「当前工作目录」换成新值（找不到那一行就原样返回）。
///
/// 只改这一行、不动别的段落：提示词是**快照**（会话创建时组装一次）。调用方若要重读项目规则 /
/// 角色段，应自己整体重建（CLI 就是这么做的，见 `session_rt::rebuild_prompt`）。
///
/// 若提示词里没有环境段（`allowEnvPrompt` 关掉了），本函数什么都不做 —— 不能凭一次目录切换
/// 就凭空塞回一段用户明确关掉的环境信息。
pub fn rebase_system_prompt(prompt: &str, workspace: &str) -> String {
    let replacement = format!("{} {}", WORKDIR_LINE_PREFIX, workspace);
    let mut hit = false;
    let mut out = String::with_capacity(prompt.len() + workspace.len());
    for (i, line) in prompt.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let trimmed = line.trim_start();
        if trimmed.starts_with(WORKDIR_LINE_PREFIX) {
            hit = true;
            // 保留原缩进（正常是顶格）
            out.push_str(&line[..line.len() - trimmed.len()]);
            out.push_str(&replacement);
        } else {
            out.push_str(line);
        }
    }
    if hit {
        out
    } else {
        prompt.to_string()
    }
}

/// 切换**会话**的工作目录：校验 → 改会话（含提示词那一行）→ 落库。
///
/// 写库失败会把内存字段回滚 —— 「内存里改了、库里没改」会让下一次续连回到旧目录，
/// 而用户完全看不出发生过什么。
///
/// ⚠️ 只改会话记录与提示词快照，**不动**安全策略 / 工具定义 / 文件索引：那些属于调用方的运行时
/// 装配（CLI 在 `SessionRuntime` 里重建，见 `tui/app/ops.rs::set_workspace`）。
pub async fn switch_session_workspace(
    repo: &dyn SessionRepo,
    session: &mut Session,
    raw: &str,
    base: &Path,
) -> Result<WorkspaceSwitch, String> {
    let to = normalize_workspace(raw, base)?;
    let from = session.workspace.clone();
    if let Some(old) = from.clone() {
        if same_path_key(Path::new(&old), Path::new(&to)) {
            return Ok(WorkspaceSwitch { from, to: old });
        }
    }

    let old_workspace = session.workspace.clone();
    let old_prompt = session.system_prompt.clone();
    session.workspace = Some(to.clone());
    session.system_prompt = rebase_system_prompt(&session.system_prompt, &to);

    // 不刷新 `updated_at`：换目录是会话元数据（与桌面端 `sessionStore.updateSession` 同口径 ——
    // 只有发消息才算「活跃」）。两侧都写这个字段时口径必须一致，否则后写的那个会把前一个顶掉。
    if let Err(e) = repo.upsert_session(session).await {
        session.workspace = old_workspace;
        session.system_prompt = old_prompt;
        return Err(format!("切换工作目录后落库失败（已回滚内存）: {}", e));
    }
    Ok(WorkspaceSwitch { from, to })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::types::SessionParams;
    use crate::host::CliHost;
    use crate::session_db::{open_session_db, SessionDb};

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("virlen_ws_{}_{}", tag, uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// 真 SQLite（复用生产那条 `open_session_db`）—— 落库语义只有真库能验
    fn temp_db(tag: &str) -> (SessionDb, PathBuf) {
        let dir = temp_dir(tag);
        let host = CliHost::new(vec![], dir.clone());
        let db = open_session_db(&host, &|fut| {
            tokio::spawn(fut);
        })
        .unwrap();
        (db, dir)
    }

    fn session(workspace: Option<&str>, prompt: &str) -> Session {
        Session {
            id: "s1".into(),
            title: "t".into(),
            messages: Vec::new(),
            provider_config_id: "p".into(),
            model_id: "m".into(),
            system_prompt: prompt.to_string(),
            params: SessionParams {
                temperature: 0.7,
                top_p: 1.0,
                max_tokens: 1024,
                stream: true,
                reasoning_effort: None,
            },
            created_at: 1,
            updated_at: 1,
            pinned: false,
            archived: false,
            tags: Vec::new(),
            workspace: workspace.map(String::from),
            agent_id: None,
            allowed_tools: None,
            skills: None,
            system_prompt_manually_edited: None,
            auto_continue: Default::default(),
        }
    }

    #[test]
    fn relative_path_resolves_against_the_given_base() {
        let base = temp_dir("base");
        let inner = base.join("inner");
        std::fs::create_dir_all(&inner).unwrap();

        let got = normalize_workspace("inner", &base).unwrap();
        assert_eq!(
            Path::new(&got),
            dunce::canonicalize(&inner).unwrap(),
            "相对路径必须按 base 解析，而不是进程 cwd"
        );
        assert_eq!(
            normalize_workspace("..", &inner).unwrap(),
            dunce::canonicalize(&base).unwrap().to_string_lossy(),
            "/cd .. 是「上一级」"
        );
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn missing_and_non_directory_are_rejected() {
        let base = temp_dir("reject");
        let file = base.join("a.txt");
        std::fs::write(&file, "x").unwrap();

        assert!(normalize_workspace("", &base)
            .unwrap_err()
            .contains("不能为空"));
        assert!(normalize_workspace("nope", &base)
            .unwrap_err()
            .contains("目录不存在"));
        assert!(normalize_workspace(file.to_str().unwrap(), &base)
            .unwrap_err()
            .contains("不是目录"));
        std::fs::remove_dir_all(&base).ok();
    }

    /// 只换那一行，别的段落（项目规则 / 角色）一个字不动
    #[test]
    fn only_the_workdir_line_is_rewritten() {
        let prompt = "# Tool Call Specification\n\nbody\n\n# Current Environment\n- OS: windows\n- Current working directory: E:/old\n- node:24.0.0\n\n# Project Rules (AGENTS.md)\n- 规则 A";
        let out = rebase_system_prompt(prompt, "E:/new");
        assert!(out.contains("- Current working directory: E:/new"));
        assert!(!out.contains("E:/old"));
        assert!(out.contains("- OS: windows"), "环境段其它行保持原样");
        assert!(out.contains("- node:24.0.0"));
        assert!(out.contains("# Project Rules (AGENTS.md)\n- 规则 A"));
        assert_eq!(out.lines().count(), prompt.lines().count(), "不得增删行");
    }

    /// 没有环境段（allowEnvPrompt 关掉）→ 不凭空塞一段
    #[test]
    fn prompt_without_env_section_is_untouched() {
        let prompt = "# Tool Call Specification\n\nbody";
        assert_eq!(rebase_system_prompt(prompt, "E:/new"), prompt);
    }

    #[tokio::test]
    async fn switching_writes_session_and_rewrites_the_prompt() {
        let (db, dir) = temp_db("switch");
        let base = temp_dir("switch_target");
        let mut s = session(Some("E:/old"), "- Current working directory: E:/old");
        db.repo.upsert_session(&s).await.unwrap();

        let got = switch_session_workspace(db.repo.as_ref(), &mut s, base.to_str().unwrap(), &base)
            .await
            .unwrap();
        assert_eq!(got.from.as_deref(), Some("E:/old"));
        assert!(got.changed());
        assert_eq!(s.workspace.as_deref(), Some(got.to.as_str()));
        assert!(s.system_prompt.contains(&got.to));

        let stored = db.repo.get_session("s1").await.unwrap().unwrap();
        assert_eq!(
            stored.workspace.as_deref(),
            Some(got.to.as_str()),
            "先落库再交给界面：续连必须看到新目录"
        );
        assert!(stored.system_prompt.contains(&got.to));

        std::fs::remove_dir_all(&base).ok();
        std::fs::remove_dir_all(&dir).ok();
    }

    /// 同一个目录（含大小写 / 结尾斜杠差异）不算切换
    #[tokio::test]
    async fn same_directory_is_a_noop() {
        let (db, dir) = temp_db("same");
        let canon = dunce::canonicalize(&dir).unwrap().to_string_lossy().to_string();
        let mut s = session(Some(&canon), "prompt");
        let got = switch_session_workspace(db.repo.as_ref(), &mut s, &canon, &dir)
            .await
            .unwrap();
        assert_eq!(got.to, canon);
        assert!(!got.changed(), "同目录不是切换");
        assert_eq!(s.updated_at, 1, "换目录不是「活跃」：updated_at 一个字都不动");
        std::fs::remove_dir_all(&dir).ok();
    }
}
