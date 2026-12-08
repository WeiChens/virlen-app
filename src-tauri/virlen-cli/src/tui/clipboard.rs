//! 写系统剪贴板：Windows 走原生（`CF_UNICODETEXT`），其余平台交回 OSC52。
//!
//! 为什么必须原生优先：**conhost 不实现 OSC 52**（Windows Terminal 才实现）—— 而 Windows 10
//! 的默认终端正是 conhost。只发 OSC52 的话，拖选复制会**静默无效**，界面却报「已复制」。
//!
//! 只做写，不做读：粘贴走终端的 bracketed paste（`EnableBracketedPaste` 已开），不需要 API。
//!
//! ⚠️ 只该由 TUI 线程调用：Win32 剪贴板要求 `OpenClipboard` / `CloseClipboard` 在同一线程。

use crate::tui::state::CopyOutcome;

/// 把文本写进系统剪贴板（原生失败就退 OSC52）
///
/// 返回的结果会经 [`crate::tui::state::UiEvent::CopyResult`] 回灌状态机 —— 状态机排队时
/// 不知道成败，回显文案只能由这里给。
pub(crate) fn copy(text: &str) -> CopyOutcome {
    #[cfg(windows)]
    match native::copy(text) {
        Ok(()) => return CopyOutcome::Native,
        // 失败只记日志：换一条路（OSC52）继续试，不打断会话
        Err(e) => {
            crate::tui::term::log(&format!("原生剪贴板写入失败（改用 OSC52）: {e}"));
        }
    }
    // Linux / macOS：保持现状 —— 叫终端自己写（不支持时静默无效，所以回执只说「已发送」）
    if crate::tui::term::osc52_copy(text) {
        CopyOutcome::Osc52
    } else {
        // 连序列都没写出去（stdout 坏了）：这才是**确定**的失败
        CopyOutcome::Failed("OSC52 写入失败".to_string())
    }
}

#[cfg(windows)]
mod native {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

    /// `CF_UNICODETEXT`：剪贴板里的 UTF-16 文本（「复制文本」的标准格式）
    const CF_UNICODETEXT: u32 = 13;
    /// 剪贴板被别的进程占着时的重试次数 × 间隔（粘贴这一刻输入法 / 别的程序可能正开着它）
    const OPEN_RETRIES: u32 = 3;
    const OPEN_RETRY_INTERVAL: std::time::Duration = std::time::Duration::from_millis(20);

    /// 写一段文本进系统剪贴板
    ///
    /// 三类易错点（与 `src-tauri/src/clipboard_files/windows.rs` 同口径）：
    /// ① 必须先 `EmptyClipboard`，否则 `SetClipboardData` 直接失败；
    /// ② 缓冲区要 `GMEM_MOVEABLE`；
    /// ③ **成功后句柄归系统**，只能在失败分支 `GlobalFree`。
    pub(super) fn copy(text: &str) -> Result<(), String> {
        // UTF-16LE + 结尾 NUL（少了 NUL，记事本会把上一段内存也粘出来）
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = wide.len() * std::mem::size_of::<u16>();
        let mut opened = false;
        for _ in 0..OPEN_RETRIES {
            // hwnd 传 null：本进程没有窗口句柄，也不需要被通知剪贴板变化
            if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
                opened = true;
                break;
            }
            std::thread::sleep(OPEN_RETRY_INTERVAL);
        }
        if !opened {
            return Err("剪贴板被其它程序占用".to_string());
        }
        // 从这里开始无论怎么返回都要关掉剪贴板（否则整个系统都粘不了东西）
        let result = unsafe {
            if EmptyClipboard() == 0 {
                Err("清空剪贴板失败".to_string())
            } else {
                let handle = GlobalAlloc(GMEM_MOVEABLE, bytes);
                if handle.is_null() {
                    Err("分配剪贴板内存失败".to_string())
                } else {
                    let ptr = GlobalLock(handle) as *mut u16;
                    if ptr.is_null() {
                        GlobalFree(handle);
                        Err("锁定剪贴板内存失败".to_string())
                    } else {
                        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
                        GlobalUnlock(handle);
                        if SetClipboardData(CF_UNICODETEXT, handle).is_null() {
                            GlobalFree(handle);
                            Err("写入剪贴板失败".to_string())
                        } else {
                            // 成功后句柄归系统所有，不能再释放
                            Ok(())
                        }
                    }
                }
            }
        };
        unsafe { CloseClipboard() };
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 非 Windows 平台上 `copy` 只能走 OSC52（真写终端，不给单测断言）；这里只钉住「不会 panic」
    #[cfg(not(windows))]
    #[test]
    fn copy_falls_back_to_osc52() {
        assert_eq!(copy("你好"), CopyOutcome::Osc52);
    }

    /// 真写系统剪贴板：**不进 CI**（会动用户剪贴板）。
    /// 本地手跑：`cargo test -p virlen-cli --lib native_copy_roundtrip -- --ignored`
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn native_copy_roundtrip() {
        assert_eq!(copy("virlen 复制自检"), CopyOutcome::Native);
    }
}
