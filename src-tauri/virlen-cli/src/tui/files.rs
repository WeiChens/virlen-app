//! 工程文件索引 —— `@` 文件补全的候选集。
//!
//! 为什么启动时扫一次而不是每次按键去 walk：补全要在**每次按键**上算候选，逐个键扫目录在大仓库
//! （几十万文件）里会直接把输入卡住。扫描一次、把路径表交给状态机（`UiEvent::FileIndex`），
//! 之后只做内存过滤（`commands::match_files`）。
//!
//! 四条上限（都是「大仓库也不卡」的保险，不是偷懒）：
//! 1. 跳过 `.git` / `node_modules` / `target` 这类**永远不该被引用**的目录；
//! 2. 跳过二进制后缀（图片 / 压缩包 / 可执行文件）—— 模型拿到路径也读不出内容；
//! 3. 最多 [`MAX_FILES`] 个文件，够了就停（`@` 补全本来就只显示几条）；
//! 4. 深度上限 [`MAX_DEPTH`]（防符号链接环 / 病态深目录）。

use std::collections::HashSet;
use std::path::Path;

/// 最多索引多少个文件（超过就停：补全只显示前 8 条，没必要把整个盘都读完）
pub(crate) const MAX_FILES: usize = 20_000;
/// 最多下钻几层
const MAX_DEPTH: usize = 12;

/// 不进去的目录名（小写比较）
const SKIP_DIRS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    ".idea",
    ".vscode",
    ".vs",
    ".next",
    ".nuxt",
    ".turbo",
    ".cache",
    ".venv",
    "venv",
    "node_modules",
    "target",
    "dist",
    "build",
    "out",
    "coverage",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".gradle",
    ".cargo",
    "obj",
    "bin",
    "vendor",
    "Pods",
    "DerivedData",
];

/// 不索引的文件后缀（小写比较）：二进制 / 媒体 / 归档 —— 引用了也读不出东西
const SKIP_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "tif", "tiff", "psd", "svgz", "pdf", "zip",
    "tar", "gz", "tgz", "bz2", "xz", "7z", "rar", "exe", "dll", "so", "dylib", "a", "o", "obj",
    "lib", "pdb", "class", "jar", "pyc", "pyo", "wasm", "woff", "woff2", "ttf", "otf", "eot",
    "mp3", "mp4", "mov", "avi", "mkv", "webm", "wav", "flac", "ogg", "sqlite", "db", "db-wal",
    "db-shm", "mmap", "node",
];

/// 扫一棵目录树，返回**相对路径**（`/` 分隔，已排序）。
///
/// 读不了的目录 / 条目一律跳过：索引是便利功能，不该因为一个权限问题让 `chat` 起不来。
pub(crate) fn scan(root: &Path) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: HashSet<std::path::PathBuf> = HashSet::new();
    let mut stack: Vec<(std::path::PathBuf, String, usize)> =
        vec![(root.to_path_buf(), String::new(), 0)];
    while let Some((dir, prefix, depth)) = stack.pop() {
        if out.len() >= MAX_FILES {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let rel = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_dir() {
                if depth + 1 > MAX_DEPTH || skip_dir(&name) {
                    continue;
                }
                // 符号链接环：`canonicalize` 后去重（失败就按原路径继续，不影响正确性）
                let path = entry.path();
                if let Ok(canon) = path.canonicalize() {
                    if !seen.insert(canon) {
                        continue;
                    }
                }
                stack.push((path, rel, depth + 1));
            } else if ft.is_file() && !skip_file(&name) {
                out.push(rel);
                if out.len() >= MAX_FILES {
                    break;
                }
            }
        }
    }
    out.sort();
    out
}

fn skip_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SKIP_DIRS.iter().any(|d| d.eq_ignore_ascii_case(&lower))
}

fn skip_file(name: &str) -> bool {
    match name.rsplit_once('.') {
        Some((_, ext)) => SKIP_EXTS.iter().any(|e| e.eq_ignore_ascii_case(ext)),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// 造一棵临时树，返回根目录（调用方负责清理）
    fn tree(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("virlen_files_{}_{}", name, uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn finds_nested_files_with_forward_slashes() {
        let root = tree("nested");
        std::fs::create_dir_all(root.join("src/tui")).unwrap();
        std::fs::write(root.join("src/tui/app.rs"), "x").unwrap();
        std::fs::write(root.join("README.md"), "x").unwrap();
        let got = scan(&root);
        assert_eq!(got, vec!["README.md", "src/tui/app.rs"]);
        std::fs::remove_dir_all(&root).ok();
    }

    /// 依赖目录与二进制后缀都不进索引（否则补全会被噪声淹没）
    #[test]
    fn skips_noise_directories_and_binaries() {
        let root = tree("skip");
        std::fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
        std::fs::write(root.join("node_modules/pkg/index.js"), "x").unwrap();
        std::fs::create_dir_all(root.join("target/debug")).unwrap();
        std::fs::write(root.join("target/debug/a.rs"), "x").unwrap();
        std::fs::write(root.join("logo.png"), "x").unwrap();
        std::fs::write(root.join("main.rs"), "x").unwrap();
        let got = scan(&root);
        assert_eq!(got, vec!["main.rs"], "{got:?}");
        std::fs::remove_dir_all(&root).ok();
    }

    /// 空目录 / 只剩噪声目录时给空表（`@` 就不会弹空浮层）
    #[test]
    fn empty_tree_yields_nothing() {
        let root = tree("empty");
        assert!(scan(&root).is_empty());
        std::fs::remove_dir_all(&root).ok();
    }
}
