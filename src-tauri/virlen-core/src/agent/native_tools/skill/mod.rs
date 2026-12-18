//! skill — 技能分类（分类 id: skill）
//!
//! 一个工具一个文件：`list_skills`（列出本 agent 启用的技能元信息）、`read_skill_source`（技能源码目录
//! 结构 + SKILL.md 全文）。`common.rs` 为分类内公共：SKILL.md 元信息解析 / 技能目录扫描 / 文件树渲染。
//!
//! 元信息解析规则与 `src/skill/*` + `src/utils/mdYamlFrontmatter.ts`（前端导入 / 注册表）一致。原生侧
//! 自己扫盘（不复用前端的 localStorage 注册表）的原因：CLI / headless 没有 WebView。技能目录来自
//! `NativeToolSecurity.skills_dir`。

pub(crate) mod common;
mod list_skills;
mod read_skill_source;

pub(crate) use list_skills::list_skills_tool;
pub(crate) use list_skills::ListSkills;
pub(crate) use read_skill_source::read_skill_source_tool;
pub(crate) use read_skill_source::ReadSkillSource;
