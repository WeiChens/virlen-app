//! 「未发布提交数」—— 面板头部「发布分支」按钮上的那个数字。
//!
//! 它回答的是**发布这一下会送出多少条提交**：`git rev-list --count HEAD --not --remotes`
//! = 从 HEAD 往回走、但**任何一个远程跟踪分支都到不了**的提交数。
//!
//! 四条口径（少一条就会给出错数字，或者干脆报错）：
//!
//! 1. **不用 `@{u}`**：这颗按钮偏偏出现在「还没有上游」的时候 —— 那时 `HEAD@{u}` 根本不存在，
//!    用它会直接失败。`--not --remotes` 不依赖上游，只问「这些提交远程有没有」。
//! 2. **从没 fetch 过的仓库没有 `refs/remotes/*`**：`--remotes` 展开成空集，结果退化成
//!    「HEAD 上的全部提交数」—— 这正是对的：这些提交远程上一条都没有（代价是首次发布前会把
//!    整条历史一起算进去；发布之后有了上游，这颗按钮本来就不再出现）。
//! 3. **unborn HEAD（还没有提交）不是错误**：`rev-list` 以 128 退出，这里回 `0`；
//!    但要先确认 HEAD 真的不存在，别把「仓库损坏 / 引用异常」也吞成 0（与 `log` 同一口径）。
//! 4. **只读**：走 `GitCmd::read`（不进写锁），与 `status` / `log` 同级 —— 它不改任何 ref。

use super::cli::{GitCmd, GitError};
use super::log::has_head;
use super::repo::root_of;

/// 当前 HEAD 上「远程还没有」的提交数。
///
/// `0` = 要么这些提交远程上都有了（例如 `origin/dev` 早就存在，只是没设跟踪关系），
/// 要么仓库里还没有提交。两种情况下界面都不显示数字（只剩图标）。
pub fn unpublished_count(dir: &str) -> Result<u32, GitError> {
    let root = root_of(dir)?;
    let out = GitCmd::read(&root)
        .arg("rev-list")
        // 数的是**提交条数**（merge 也各算一条），不是改动行数
        .arg("--count")
        .arg("HEAD")
        // 排除「所有远程跟踪分支能走到的提交」（口径见模块头第 1、2 条）
        .arg("--not")
        .arg("--remotes")
        .run()?;
    if !out.ok() {
        return if has_head(&root)? {
            Err(out.into_result("rev-list --count").expect_err("退出码非 0"))
        } else {
            Ok(0)
        };
    }
    // 形如 "3\n"；解析不出来按 0 处理（数字只是按钮上的装饰，不该因为它报错打断面板）
    Ok(out.stdout_str().trim().parse().unwrap_or(0))
}
