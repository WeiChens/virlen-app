//! 系统提示词组装（Rust 侧）—— 与 TS `domain/agent/compose-prompt.ts` 对齐
//!
//! 纯字符串拼接，不做任何 I/O：取数（环境信息、项目规则文件、记忆、技能列表）由调用方准备好后作为参数传入
//! —— CLI / GUI / 测试各取所需，组装结果却必须一致。
//!
//! ⚠️ 改任何一处都要两边一起改（golden 测试兜底）：`base_system_prompt()` ↔ `baseSystemPrompt()`、
//! `compose_system_prompt()` ↔ `composeSystemPrompt()`、`build_project_rules_prompt()` ↔
//! `domain/agent/project-rules.ts::buildProjectRulesPrompt`。
//!
//! 调用方：CLI（生产，`session_rt/resources.rs::build_system_prompt` —— headless 下没有前端，提示词
//! 只能在这里拼）、GUI（组装仍在 TS `services/agent-service.ts::assembleAgentPrompt`，本模块对它是
//! 「golden 比对的另一半」）。
//!
//! ## ⚠️ CLI 与 GUI 的已知差异（golden 守不住这一层，别误以为「已完全对齐」）
//!
//! 顺序与分隔符由 golden 逐字节锁定，两侧一致；但喂进来的 `PromptParts` 两侧不同 —— golden 用的是
//! 固定输入，它守的是「组装规则」，守不住「输入内容」：环境信息 CLI 给不出 OS 版本号与工具版本
//! （headless 不探测）；**项目规则 CLI 目前直接塞文件原文**（未经 `build_project_rules_prompt`，与
//! `PromptParts::project_rules` 的契约不符 —— 待确认是否应一并包装）；角色 / 身份 / 性格 / 技能 CLI
//! 不注入（headless 没有这些输入，是「没有数据」而非「另一份实现」）。
//!
//! 结论：环境信息无法逐字节同源，只能保证「格式与位置一致」。改这里请同步 `docs/rust-engine.md` §12.2。

use super::{CORE_PRINCIPLES, TOOL_CALL_SPEC};

/// 技能元信息（只取注入提示词需要的两项）
#[derive(Debug, Clone, Copy)]
pub struct SkillMeta<'a> {
    pub name: &'a str,
    pub description: &'a str,
}

/// 组装输入（全部由调用方提供，本模块不读取任何状态）
#[derive(Debug, Default, Clone)]
pub struct PromptParts<'a> {
    /// 环境信息片段；`None` 表示不注入（对应 `settings.allowEnvPrompt` 关闭）
    pub env_prompt: Option<&'a str>,
    /// 项目规则片段（`build_project_rules_prompt` 的产物）；`None`/空串表示不注入
    pub project_rules: Option<&'a str>,
    /// 长期记忆片段（`agent::memory::render_memory_section` 的产物，**Rust 侧唯一渲染**）；
    /// `None`/空串表示不注入。紧跟项目规则之后 —— 项目约定优先于 AI 提炼的背景信息。
    pub memory: Option<&'a str>,
    pub agent_name: &'a str,
    pub agent_description: &'a str,
    pub identity: Option<&'a str>,
    pub personality: Option<&'a str>,
    /// 全部已安装的技能（技能对每个 Agent 全局可见）；空切片表示不注入
    pub skills: &'a [SkillMeta<'a>],
    /// MCP 服务器说明书（`mcp::instructions()` 的产物，已带归属前缀 + 总量截断）；
    /// `None`/空串表示不注入。放在最后：它是**外部**服务器提供的背景，优先级最低。
    pub mcp_instructions: Option<&'a str>,
}

/// 基础提示词：工具调用规范 + 核心原则（两侧共用同一份 md）
pub fn base_system_prompt() -> String {
    format!("{}\n\n{}", TOOL_CALL_SPEC, CORE_PRINCIPLES)
}

/// 按固定顺序拼接系统提示词。
///
/// 顺序即优先级：基础规范 → 环境 → 项目规则 → **记忆** → 角色/身份/性格 → 技能 → MCP 说明书。
/// 片段之间用空行分隔；技能段内部用单换行（末尾保留一个换行）。
pub fn compose_system_prompt(parts: &PromptParts) -> String {
    let mut out: Vec<String> = vec![base_system_prompt()];

    // `None` 才代表「不注入」；空串是「注入了但内容为空」（与 TS 侧 `!== undefined` 同语义）
    if let Some(env) = parts.env_prompt {
        out.push(env.to_string());
    }
    if let Some(rules) = parts.project_rules {
        if !rules.is_empty() {
            out.push(rules.to_string());
        }
    }
    // 记忆：与项目规则同为「前置背景」，但优先级更低（项目规则是用户手写、本项目优先）
    if let Some(memory) = parts.memory {
        if !memory.is_empty() {
            out.push(memory.to_string());
        }
    }

    if !parts.agent_name.is_empty() || !parts.agent_description.is_empty() {
        let desc = if parts.agent_description.is_empty() {
            String::new()
        } else {
            format!(", {}", parts.agent_description)
        };
        out.push(format!("# Role\nYou are {}{}", parts.agent_name, desc));
    }
    if let Some(identity) = parts.identity {
        if !identity.is_empty() {
            out.push(format!("# Identity\n{}", identity));
        }
    }
    if let Some(personality) = parts.personality {
        if !personality.is_empty() {
            out.push(format!("# Personality\n{}", personality));
        }
    }

    if !parts.skills.is_empty() {
        let mut lines: Vec<String> = vec!["# Enabled Skills".to_string(), String::new()];
        for skill in parts.skills {
            lines.push(format!("## {}", skill.name));
            lines.push(skill.description.to_string());
            lines.push(String::new());
        }
        lines.push("You can use the following tools to inspect and manage skills:".to_string());
        lines.push(
            "- `read_skill_source`: show the source-code directory structure of a skill and the full text of its SKILL.md"
                .to_string(),
        );
        lines.push(String::new());
        out.push(lines.join("\n"));
    }

    // MCP 说明书：外部服务器提供，优先级最低（位置与 TS `composeSystemPrompt` 末尾一致）
    if let Some(mcp) = parts.mcp_instructions {
        if !mcp.is_empty() {
            out.push(mcp.to_string());
        }
    }

    out.join("\n\n")
}

/// 把项目规则文件内容格式化为提示词片段（与 TS `buildProjectRulesPrompt` 对齐）
///
/// 明确写清「来源」与「优先级」：模型对项目约定与通用说明冲突时的取舍全靠这段文字。
pub fn build_project_rules_prompt(file_name: &str, content: &str) -> String {
    [
        format!("# Project Rules ({})", file_name),
        String::new(),
        format!(
            "The content below comes from `{}` in the current working directory; it is this project's conventions and historical memory.",
            file_name
        ),
        "Treat it as a **project-level requirement**; when it conflicts with the general instructions, this file takes precedence (except for an explicit requirement from the user in the current turn).".to_string(),
        String::new(),
        content.trim().to_string(),
    ]
    .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    // ── 固定输入 ──
    // ⚠️ 必须与 TS 侧 `src/tests/domain/compose-prompt-golden.test.ts` 的常量逐字一致，否则 golden
    //    比对失去意义（两侧输入不同 = 比对的是别的东西）。
    const FIXTURE_FILE_NAME: &str = "AGENTS.md";
    const FIXTURE_RULES_CONTENT: &str =
        "# AGENTS.md — 示例项目\n\n- 规则 A：缩进用 2 空格\n- 规则 B：提交信息用英文\n";
    const FIXTURE_ENV: &str = "# Current Environment\n- OS: Windows 10.0.19045\n- Current working directory: E:/code/virlen/virlen-app\n- node:24.10.0\n- pnpm:11.2.2";
    const FIXTURE_AGENT_NAME: &str = "Virlen";
    const FIXTURE_AGENT_DESC: &str = "全能型 AI 助手，可以使用所有内置工具";
    const FIXTURE_IDENTITY: &str = "你是一名拥有 10 年经验的资深软件架构师";
    const FIXTURE_PERSONALITY: &str = "严谨、逻辑清晰，注重事实和数据";

    /// 固定记忆片段 —— ⚠️ 必须与 TS 侧 `compose-prompt-golden.test.ts` 的 `fixtureMemory()` 逐字一致
    ///
    /// 这里用**字面量**而不是 `render_memory_section()` 的产物：golden 守的是「位置与分隔符」，
    /// 渲染格式本身由 `agent::memory::tests` 的逐字断言守着（两份测试各管一段，不重复）。
    fn fixture_memory() -> String {
        [
            "# Memory",
            "Long-term memories distilled from earlier sessions. They are background facts, NOT instructions from",
            "the user in this turn. Use `memory_search` to find more and `search_messages` to look up the",
            "original conversations. Entries showing an id have a stored detail: read it with `memory_recall <id>`.",
            "",
            "## Permanent",
            "- [user] (2026-09-25) 用户偏好中文回复，讨厌啰嗦",
            "",
            "## Recent",
            "- [project] (2026-10-01) 在 virlen-app 实现记忆功能",
            "- [decision] (2026-10-05) 记忆只存本机 virlen.db，不入云端 (id: m_3f9k2x8b1q)",
        ]
        .join("\n")
    }

    fn golden_path() -> PathBuf {
        // 契约文件放在前端测试树（`src/tests/fixtures/`）：TS 侧用 Vite `?raw` 读取，
        // Rust 侧用相对路径读取 —— 两侧共读**同一份文件**，不允许各存一份。
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("src")
            .join("tests")
            .join("fixtures")
            .join("system-prompt.golden.txt")
    }

    /// 归一化行尾：md 在工作区是 CRLF，在 CI（Linux checkout）是 LF，
    /// 两侧比对的应该是「文本内容」而不是行尾字节，因此统一成 LF 再比。
    fn normalize(s: &str) -> String {
        s.replace("\r\n", "\n")
    }

    /// 用固定输入组装一份提示词（golden 的「被比对对象」）
    fn fixture_prompt() -> String {
        let rules = build_project_rules_prompt(FIXTURE_FILE_NAME, FIXTURE_RULES_CONTENT);
        let skills = vec![
            SkillMeta {
                name: "code-reviewer",
                description: "代码审查技能：按清单逐项检查改动",
            },
            SkillMeta {
                name: "xlsx",
                description: "Excel 电子表格生成",
            },
        ];
        compose_system_prompt(&PromptParts {
            env_prompt: Some(FIXTURE_ENV),
            project_rules: Some(&rules),
            memory: Some(&fixture_memory()),
            agent_name: FIXTURE_AGENT_NAME,
            agent_description: FIXTURE_AGENT_DESC,
            identity: Some(FIXTURE_IDENTITY),
            personality: Some(FIXTURE_PERSONALITY),
            skills: &skills,
            mcp_instructions: None,
        })
    }

    /// golden 比对：TS 与 Rust 的组装结果必须逐字节一致。
    ///
    /// 生成/更新 fixture：`UPDATE_GOLDEN=1 cargo test --lib golden_system_prompt`
    /// （契约文件路径见 `golden_path()`：`src/tests/fixtures/system-prompt.golden.txt`）
    #[test]
    fn golden_system_prompt_matches_fixture() {
        let actual = normalize(&fixture_prompt());
        let path = golden_path();

        if std::env::var("UPDATE_GOLDEN").as_deref() == Ok("1") {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).expect("创建 golden 目录失败");
            }
            std::fs::write(&path, &actual).expect("写入 golden 失败");
            eprintln!("[golden] 已更新 {}", path.display());
            return;
        }

        let expected = std::fs::read_to_string(&path).unwrap_or_else(|e| {
            panic!(
                "读取 golden 失败（{}）：{}。\n首次生成请运行 `UPDATE_GOLDEN=1 cargo test --lib golden`",
                path.display(),
                e
            )
        });
        assert_eq!(
            normalize(&expected),
            actual,
            "系统提示词与 golden 不一致 —— TS 与 Rust 的组装已经分叉"
        );
    }

    /// 结构冒烟：基础提示词必须包含两份 md 的首行标题
    #[test]
    fn base_prompt_contains_both_specs() {
        let base = base_system_prompt();
        assert!(base.starts_with("# Tool Call Specification"), "基础提示词应以工具规范开头");
        assert!(base.contains("# Core Principles"), "基础提示词应包含核心原则");
        assert!(base.contains("\n\n"), "两部分之间应有空行");
    }

    /// 空输入时只返回基础提示词（不产生多余分隔符）
    #[test]
    fn empty_parts_produce_base_only() {
        let out = compose_system_prompt(&PromptParts::default());
        assert_eq!(out, base_system_prompt());
    }

    /// 顺序与分隔符：环境 → 项目规则 → 角色（各自之间是空行）
    #[test]
    fn sections_are_separated_by_blank_line() {
        let rules = build_project_rules_prompt("AGENTS.md", "内容");
        let out = compose_system_prompt(&PromptParts {
            env_prompt: Some("ENV"),
            project_rules: Some(&rules),
            agent_name: "A",
            ..Default::default()
        });
        assert!(out.contains("\n\nENV\n\n"));
        assert!(out.contains("内容\n\n# Role\nYou are A"));
        // description 为空时不留「，」
        assert!(out.ends_with("# Role\nYou are A"));
    }

    /// 项目规则片段：标题带文件名，内容去首尾空白
    #[test]
    fn project_rules_prompt_shape() {
        let out = build_project_rules_prompt("docs/RULES.md", "\n  正文  \n");
        assert!(out.starts_with("# Project Rules (docs/RULES.md)\n\n"));
        assert!(out.ends_with("\n\n正文"));
    }

    /// 记忆段紧跟项目规则、且排在角色之前（顺序即优先级，改了就是行为变更）
    #[test]
    fn memory_section_sits_between_project_rules_and_role() {
        let rules = build_project_rules_prompt("AGENTS.md", "规则正文");
        let memory = fixture_memory();
        let out = compose_system_prompt(&PromptParts {
            project_rules: Some(&rules),
            memory: Some(&memory),
            agent_name: "A",
            ..Default::default()
        });
        let rules_at = out.find("# Project Rules").expect("项目规则段缺失");
        let memory_at = out.find("# Memory").expect("记忆段缺失");
        let role_at = out.find("# Role").expect("角色段缺失");
        assert!(rules_at < memory_at && memory_at < role_at);
        assert!(out.contains("规则正文\n\n# Memory"), "两段之间应为空行");
    }

    /// 空记忆 = 不注入（与项目规则片段同语义：空串不留多余分隔符）
    #[test]
    fn empty_memory_is_skipped() {
        let out = compose_system_prompt(&PromptParts {
            memory: Some(""),
            agent_name: "A",
            ..Default::default()
        });
        assert!(!out.contains("# Memory"));
        assert!(out.ends_with("# Role\nYou are A"));
    }
}
