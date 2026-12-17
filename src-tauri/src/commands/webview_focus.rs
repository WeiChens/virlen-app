//! 切窗回来把**键盘焦点**送回主 WebView（§11.131）。
//!
//! 现象：光标在聊天输入框里，切到别的窗口再切回来，敲字没落点，得重新点一下输入框。
//!
//! **真机实测（2026-12-15，这些数字决定了整套设计，别丢）**：
//! - 切回来时 OS 键盘焦点先落在**顶层窗口自己身上**（`hwndFocus == Tauri Window`），
//!   Windows 大槪 **~770ms 后**才交回 webview 子窗口（旧构建那次是 5.7s）。用户一切
//!   回来就开始敲字 —— 这段空窗里敲的字全落在顶层窗口上，**一个也不会到页面**；
//! - 这整段时间里前端看到的是「一切正常」：`document.activeElement` 还是 textarea、
//!   `document.hasFocus()` 还是 true、Chromium 也没派发 `window blur/focus`。
//!   所以**只能后端做**，不能指望前端自己发现；也不要再用 `hasFocus()` 当判据；
//! - ⚠️ **`WindowEvent::Focused(true)` 到得比那段空窗更晚**（事件到达时焦点往往已经在
//!   子窗口里了）：v4/v5 拿它当闸口，每一拍都读到「没丢」，一次也没动过手。所以真正的
//!   修复是 `watch_loop`：常驻 20ms 盯「我们是前台 + 键盘焦点不在子窗口里」；事件仍然
//!   参与（拿到焦点时把盯梢收紧到 3s），但**不再是唯一入口**；
//! - HWND 层级：`Tauri Window` → `WRY_WEBVIEW`（铺满客户区）→ `Chrome_WidgetWin_0` →
//!   `Chrome_WidgetWin_1`（键盘焦点最后落在这一层）。
//!
//! 动手就一件事：`SetFocus(主 webview 子窗口)` —— 把 OS 键盘焦点提前交给 webview 子窗口，
//! 把那段空窗压到 ~0（子窗口拿到 `WM_SETFOCUS` 后 Chromium 自己会恢复 DOM 焦点）。
//! ⚠️ **绝对不能顺手再调 `webview.set_focus()`**（`MoveFocus(PROGRAMMATIC)`）：那条异步落下来时
//! 会把 DOM 焦点从 textarea 挪到页面里第一个可聚焦元素（侧栏「用量统计」按钮）——
//! 「光标先闪一下、随即跳到按钮上」就是这么来的（真机日志 2026-12-15）。
//!
//! ⚠️ 动焦点的代码必须带闸，否则会把别人的焦点抢走：只在**我们的窗口就是前台窗口**时
//! （`GetForegroundWindow() == 顶层 HWND`）且键盘焦点不在任何子窗口里才动手。
//!
//! 排查用：debug 构建里每一步都往 stdout 与 `%TEMP%/virlen-focus.log` 各记一行，
//! **行首带本地时间戳**：要跟采样脚本逐拍对齐，才能回答「事件到达那一刻键盘焦点在哪一层」。

use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};
use std::time::Duration;

use tauri::{Manager, Window, WindowEvent};
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
#[cfg(target_os = "windows")]
use windows::Win32::System::SystemInformation::GetLocalTime;
#[cfg(target_os = "windows")]
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, GetAncestor, GetClassNameW, GetClientRect, GetForegroundWindow,
    GetGUIThreadInfo, GA_ROOT, GUITHREADINFO,
};

/// 主窗口 / 主 webview 的 label（`tauri.conf.json` 只声明了一个窗口，没写 label 时默认 `main`）
const MAIN_WINDOW: &str = "main";

/// 重试节奏（ms）。真机实测：切回来时 Windows 把键盘焦点交回 webview 要 **~600ms**
/// （旧构建那次 5.7s）—— 用户一切回来就开始打字，这段空窗里敲的字全落在顶层窗口上。
/// 所以第一拍要早（20ms）、后面持续确认到 450ms。
const RETRY_DELAYS_MS: [u64; 4] = [20, 80, 180, 450];

/// 主 webview 的子窗口句柄（0 = 还没记到）。
/// 为什么要自己记：`tauri::Webview` 不暴露 HWND，而 `SetFocus` 只能给子窗口。
static MAIN_WEBVIEW_HWND: AtomicIsize = AtomicIsize::new(0);

/// 主窗口的顶层 HWND（0 = 还没记到）。盯梢线程每拍都要用，不能每拍去查 Tauri 的窗口表。
/// ⚠️ 打上 `cfg(target_os = "windows")`：只有 Windows 的 `init` / `watch_loop` 用它，
///    不加的话 Linux 上（CI 的 clippy 跑在 ubuntu）就是 `dead_code` + `-D warnings` 直接失败。
#[cfg(target_os = "windows")]
static MAIN_TOP_HWND: AtomicIsize = AtomicIsize::new(0);

/// 「高频盯梢」的截止时刻（epoch 毫秒，0 = 没在盯）。
/// 窗口失活时设成 +30s（切回来那一瞬就要能盯到），拿到焦点时收紧到 +3s。
static WATCH_UNTIL_MS: AtomicU64 = AtomicU64::new(0);

/// 上次动手的时刻（epoch 毫秒）：盯梢是 20ms 一拍，不能每拍都投一次 `SetFocus`
/// （只有 Windows 的 `watch_loop` 用 → 同 `MAIN_TOP_HWND` 一样按平台收窄）
#[cfg(target_os = "windows")]
static LAST_APPLY_MS: AtomicU64 = AtomicU64::new(0);

/// 当前时间（epoch 毫秒）；取不到就 0（只会让盯梢变保守，不会乱动焦点）
fn epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 本地时间戳（`HH:MM:SS.mmm`）。
/// 为什么一定要有：真机排查时这份日志要和窗口采样脚本（每 30–60ms 一行）**逐拍对齐**才能
/// 回答「事件到达那一刻键盘焦点在哪一层」；没有时间戳只能靠猜哪几行属于同一次切窗
/// （v4/v5 就是这么在错误结论上转了半天的）。
fn stamp() -> String {
    #[cfg(target_os = "windows")]
    {
        // SAFETY: 无参数、无指针，返回 SYSTEMTIME 值
        let t = unsafe { GetLocalTime() };
        format!(
            "{:02}:{:02}:{:02}.{:03}",
            t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
        )
    }
    #[cfg(not(target_os = "windows"))]
    {
        String::new()
    }
}

/// 只在 debug 构建里记：stdout（`pnpm tauri dev` 的终端）+ `%TEMP%/virlen-focus.log`。
/// 为什么还要落文件：真机排查不能要求用户从终端里拄日志——文件我直接读；
/// 行首带本地时间戳，才能和采样脚本的采样行对齐（见 `stamp`）。
fn log(msg: impl AsRef<str>) {
    if !cfg!(debug_assertions) {
        return;
    }
    let msg = msg.as_ref();
    let line = format!("[{}] {msg}", stamp());
    eprintln!("[focus] {line}");
    let path = std::env::temp_dir().join("virlen-focus.log");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        use std::io::Write;
        let _ = writeln!(f, "{line}");
    }
}

/// 该不该把键盘焦点送回主 WebView（纯函数，便于单测；各平台都能跑）
fn should_refocus(window_focused: bool, focus_lost: bool) -> bool {
    window_focused && focus_lost
}

/// 「键盘焦点丢了」的纯判定（分散在真机实测里，见 §11.131）：
/// - 焦点为空 / 就在顶层窗口自己身上 → 丢了；
/// - 焦点的**根窗口**不是我们 → 也丢了。激活过程里 `GetGUIThreadInfo(0)` 读到的可能是
///   别的进程 / 线程（我们的窗口还没真正成为前台），这时前端 `hasFocus()` 与 Chromium
///   都以为一切正常，可按键其实是打给别人的；
/// - 其余（焦点在 webview 子窗口链里）→ 没丢。
///
/// ⚠️ 打 `cfg(any(target_os = "windows", test))`：生产代码里只有 Windows 的 `probe_focus` 用它；
/// 但 `tests` 在所有平台都要跑这条纯判定，所以 test 构建里保留（Linux 非 test 构建下没有
/// 调用方，不加这个 cfg 就是 `dead_code`，CI 上 `-D warnings` 直接失败）。
#[cfg(any(target_os = "windows", test))]
fn focus_lost_from(focus_is_null: bool, focus_is_top: bool, focus_root_is_us: bool) -> bool {
    focus_is_null || focus_is_top || !focus_root_is_us
}

/// 记住主 webview 的子窗口句柄。
/// 在 `with_webview` 回调里做：那时主 webview 已经建好，右侧「网页」标签的原生子 webview
/// 还不存在 —— 枚举到的 `WRY_WEBVIEW` 只可能是主 webview（唯一源，别在别处再猜一次）。
pub fn init(app: &tauri::AppHandle) {
    #[cfg(target_os = "windows")]
    {
        let Some(window) = app.get_webview_window(MAIN_WINDOW) else {
            return;
        };
        // 顶层句柄一次记住：盯梢线程每拍都要用，不能每拍去查 Tauri 的窗口表
        if let Ok(top) = window.hwnd() {
            MAIN_TOP_HWND.store(top.0 as isize, Ordering::Relaxed);
        }
        let app_for_webview = app.clone();
        let _ = window.with_webview(move |_| {
            let Some(window) = app_for_webview.get_webview_window(MAIN_WINDOW) else {
                return;
            };
            let Ok(top) = window.hwnd() else {
                return;
            };
            let hwnd = webview_child_hwnd(top);
            if hwnd.0 as isize != 0 {
                MAIN_WEBVIEW_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
                log(format!("主 webview 子窗口 = {:#x}", hwnd.0 as isize));
            }
        });
        // 兜底盯梢线程（不依赖事件到达时机，见 `watch_loop`）
        let app_for_watch = app.clone();
        std::thread::spawn(move || watch_loop(app_for_watch));
    }
    #[cfg(not(target_os = "windows"))]
    let _ = app;
}

/// 窗口焦点事件入口（由 `lib.rs` 的 `on_window_event` 转发）
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    // 只有 Windows 的 WebView2 有这个毛病：macOS / Linux 的 webview 自己会把焦点还回来
    if !cfg!(target_os = "windows") {
        return;
    }
    if window.label() != MAIN_WINDOW {
        return;
    }
    match event {
        // 失活：**从这里就开始盯**。为什么要提前：真机采样证明切回来时 OS 键盘焦点会先落在
        // 顶层窗口上，而 `Focused(true)` 到得比那段空窗更晚（见 `watch_loop`）。
        WindowEvent::Focused(false) => {
            WATCH_UNTIL_MS.store(epoch_ms() + 30_000, Ordering::Relaxed);
            log("窗口失活（Focused(false)）→ 开始盯键盘焦点");
        }
        WindowEvent::Focused(true) => {
            // 收窄到 3s：切回来之后的头几秒才是可能出事的窗口
            WATCH_UNTIL_MS.store(epoch_ms() + 3_000, Ordering::Relaxed);
            log("窗口拿到焦点（WindowEvent::Focused(true)）");
            let app = window.app_handle().clone();
            // 这里跑在事件循环线程上，不能 sleep（会卡 UI）：重试交给后台线程
            std::thread::spawn(move || {
                let mut slept = 0;
                for delay in RETRY_DELAYS_MS {
                    std::thread::sleep(Duration::from_millis(delay - slept));
                    slept = delay;
                    match refocus_once(&app) {
                        // 键盘焦点已经在子窗口里：收工
                        Attempt::Done => break,
                        // 窗口不在前台（还未激活 / 用户又走了）：下一拍再看，不能就此放弃 ——
                        // 真机实测：事件到达时前台往往还没切完
                        Attempt::Retry => continue,
                    }
                }
            });
        }
        _ => {}
    }
}

/// 一拍的结果：决定重试循环继续还是收手
enum Attempt {
    /// 键盘焦点已经回到某个子窗口 / 已经不用动了
    Done,
    /// 这一拍还没结果（还没激活 / 刚动过手待确认）：下一拍再看
    Retry,
}

/// 主窗口的顶层 HWND。
/// ⚠️ 走 `get_webview_window`：本项目的主窗口是 `WebviewWindow`（`tauri.conf.json` 里声明的
/// 那个），`get_window("main")` 在这条链上拿不到 —— 拿不到就 `refocus_once` 直接返回 Down、
/// 一手不动（v4 那轮“什么也没发生”就是这个原因，得靠日志才看得出来）。
#[cfg(target_os = "windows")]
fn main_window_hwnd(app: &tauri::AppHandle) -> Option<isize> {
    let window = app.get_webview_window(MAIN_WINDOW)?;
    let hwnd = window.hwnd().ok()?;
    Some(hwnd.0 as isize)
}

#[cfg(not(target_os = "windows"))]
fn main_window_hwnd(_app: &tauri::AppHandle) -> Option<isize> {
    None
}

/// 还一次焦点；返回这次该不该再试
fn refocus_once(app: &tauri::AppHandle) -> Attempt {
    let Some(top) = main_window_hwnd(app) else {
        log("拿不到主窗口句柄（get_webview_window/hwnd 失败）");
        return Attempt::Done;
    };
    let probe = probe_focus(top);
    let focused = probe.focused;
    let lost = probe.lost;
    // ⚠️ 每一拍都要落日志（连前台/焦点句柄与类名一起）：否则「拿不到窗口句柄 /
    // 窗口不在前台 / 焦点没丢」三种不同的「什么都没做」在日志里长得一模一样，查起来全靠猜
    log(format!(
        "一拍：{} 窗口在前台={focused} 键盘焦点丢了={lost}",
        probe.desc
    ));
    if !should_refocus(focused, lost) {
        // 窗口不在前台 → 下一拍再看（可能还没激活完）；焦点没丢 → 收工
        return if focused { Attempt::Done } else { Attempt::Retry };
    }

    apply_focus(app);
    // 下一拍确认真的到位了（SetFocus 是异步落到窗口过程中的）
    Attempt::Retry
}

/// 真的动手：把 OS 键盘焦点交给主 webview 子窗口。
///
/// ⚠️ **不要再调 `webview.set_focus()`**（WebView2 的 `MoveFocus(PROGRAMMATIC)`）：
/// 真机日志（2026-12-15）里那条多出来的 MoveFocus 异步落到渲染进程时，会把 DOM 焦点
/// 从 textarea 挪到页面里第一个可聚焦元素（聊天页是侧栏的「用量统计」按钮），于是切窗
/// 回来反而变成「光标先闪一下、随即跳到按钮上」。wry 自己在 `WRY_WEBVIEW` 收到
/// `WM_SETFOCUS` 时已经会把焦点交给子窗口（`create_container_hwnd` 里的默认窗口过程），
/// 这里只需 `SetFocus` 那一步。
fn apply_focus(app: &tauri::AppHandle) {
    let child = MAIN_WEBVIEW_HWND.load(Ordering::Relaxed);
    if child == 0 {
        log("没记到主 webview 子窗口句柄（init 的 with_webview 还没跑完？）");
    }
    // ⚠️ `SetFocus` 只能由窗口所属线程调用（跨线程静默失败）→ 必须回主线程
    let _ = app.run_on_main_thread(move || {
        #[cfg(target_os = "windows")]
        if child != 0 {
            unsafe {
                let _ = SetFocus(Some(HWND(child as *mut std::ffi::c_void)));
                // 当场读回：SetFocus 跨线程 / 被激活流程顶回都会静默失败，只有读回能证伪
                let now = GetFocus();
                log(format!(
                    "已把 OS 键盘焦点交给主 webview 子窗口 {child:#x} → 现在焦点={:#x}[{}]",
                    now.0 as isize,
                    window_class(now)
                ));
            }
        }
    });
}

/// 兜底盯梢线程：**不依赖任何事件到达时机的修复**。
///
/// 真机采样（2026-12-15，两份日志逐拍对齐）证明了两件事：
/// 1. 切回来时 OS 键盘焦点先落在顶层窗口上，**~770ms** 后才交给 webview 子窗口；
/// 2. `WindowEvent::Focused(true)` 到得比那段空窗**更晚** —— 事件到达时焦点往往已经
///    在子窗口里了（v4/v5 每一拍都读到「没丢」，一次也没动过手）。
///
/// 所以不能只靠事件：常驻 20ms 节拍，激活后 3s 内每拍都看，其余时间 200ms 一次兜底
/// （事件漏了也能在 200ms 内补上），发现「我们前台 + 键盘焦点不在子窗口里」就动手。
/// 开销：每拍就两次 user32 调用（微秒级），比一帧渲染便宜几个数量级。
#[cfg(target_os = "windows")]
fn watch_loop(app: tauri::AppHandle) {
    let mut tick: u64 = 0;
    loop {
        std::thread::sleep(Duration::from_millis(20));
        tick = tick.wrapping_add(1);
        let now = epoch_ms();
        let armed = now < WATCH_UNTIL_MS.load(Ordering::Relaxed);
        if !armed && !tick.is_multiple_of(10) {
            continue;
        }
        let top = MAIN_TOP_HWND.load(Ordering::Relaxed);
        if top == 0 {
            continue;
        }
        let probe = probe_focus(top);
        if !should_refocus(probe.focused, probe.lost) {
            continue;
        }
        // 同一段空窗可能连着好几拍都看到「丢了」：`SetFocus` 投递是异步的，别每拍都投
        if now.saturating_sub(LAST_APPLY_MS.load(Ordering::Relaxed)) < 200 {
            continue;
        }
        LAST_APPLY_MS.store(now, Ordering::Relaxed);
        log(format!("盯到空窗（{}）→ 动手交回 webview", probe.desc));
        apply_focus(&app);
    }
}

/// 一拍看到的「窗口 / 键盘焦点」实况
struct FocusProbe {
    /// 我们的窗口是不是**前台窗口**（比 `is_focused()` 直接：后者只是 tao 自己维护的状态）
    focused: bool,
    /// 键盘焦点该不该算丢了（判据见 `focus_lost_from`）
    lost: bool,
    /// 诊断串：前台句柄 / 焦点句柄 + 类名 / 焦点根句柄
    desc: String,
}

/// 窗口类名（诊断串用）
#[cfg(target_os = "windows")]
fn window_class(hwnd: HWND) -> String {
    if hwnd.0.is_null() {
        return "null".to_string();
    }
    let mut name = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, &mut name) };
    if len <= 0 {
        return "?".to_string();
    }
    String::from_utf16_lossy(&name[..len as usize])
}

#[cfg(target_os = "windows")]
fn probe_focus(top: isize) -> FocusProbe {
    let fg = unsafe { GetForegroundWindow() };
    let fg_raw = fg.0 as isize;
    // 前台窗口正常就是顶层自己；再兜一层「它的根窗口是我们」—— tao 有时把顶层包在
    // 另一层窗口里（无边框 / 自绘标题栏），只比相等会永远判成「不在前台」
    let focused = fg_raw != 0
        && (fg_raw == top || unsafe { GetAncestor(fg, GA_ROOT) }.0 as isize == top);

    let mut info = GUITHREADINFO {
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // 0 = 前台线程：拿到的是「这个线程的窗口里谁拿着键盘焦点」。
    // ⚠️ 我们的窗口还没真正成为前台时，这里读到的是**别人的**线程 —— 所以下面还要看根窗口
    if unsafe { GetGUIThreadInfo(0, &mut info) }.is_err() {
        return FocusProbe {
            focused,
            lost: false,
            desc: format!("前台={fg_raw:#x} GetGUIThreadInfo 失败"),
        };
    }
    let focus = info.hwndFocus;
    let focus_raw = focus.0 as isize;
    let focus_root = unsafe { GetAncestor(focus, GA_ROOT) }.0 as isize;
    let lost = focus_lost_from(
        focus_raw == 0,
        focus_raw == top,
        focus_raw != 0 && focus_root == top,
    );
    FocusProbe {
        focused,
        lost,
        desc: format!(
            "前台={fg_raw:#x}[{}](我们={focused}) 焦点={focus_raw:#x}[{}] 焦点根={focus_root:#x}",
            window_class(fg),
            window_class(focus)
        ),
    }
}

#[cfg(not(target_os = "windows"))]
fn probe_focus(_top: isize) -> FocusProbe {
    FocusProbe {
        focused: false,
        lost: false,
        desc: String::from("非 Windows：不做"),
    }
}

/// 顶层窗口里面积最大的 `WRY_WEBVIEW` 子窗口 = 主 webview
/// （主 webview 铺满客户区，右侧「网页」标签那个原生子 webview 只是其中一块）
#[cfg(target_os = "windows")]
fn webview_child_hwnd(top: HWND) -> HWND {
    struct Ctx {
        best: HWND,
        best_area: i64,
    }

    unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx);
        let mut name = [0u16; 32];
        let len = GetClassNameW(hwnd, &mut name);
        if len <= 0 || String::from_utf16_lossy(&name[..len as usize]) != "WRY_WEBVIEW" {
            return true.into();
        }
        let mut rect = RECT::default();
        if GetClientRect(hwnd, &mut rect).is_err() {
            return true.into();
        }
        let area = (rect.right - rect.left) as i64 * (rect.bottom - rect.top) as i64;
        if area > ctx.best_area {
            ctx.best_area = area;
            ctx.best = hwnd;
        }
        true.into()
    }

    let mut ctx = Ctx {
        best: HWND::default(),
        best_area: -1,
    };
    unsafe {
        let _ = EnumChildWindows(
            Some(top),
            Some(collect),
            LPARAM(&mut ctx as *mut Ctx as isize),
        );
    }
    ctx.best
}

/// 前端把「这里发生了什么」记到同一个日志文件里（debug 构造用；release 里只是空转）。
/// 为什么要它：键盘事件到底有没有到达页面，在宿主外面看不见；而真机排查不能靠开发者工具。
#[tauri::command]
pub fn cmd_focus_diag(msg: String) {
    log(format!("前端：{msg}"));
}

/// 前端在 DOM 焦点落回输入框之后叫一次（原生键盘焦点前端看不见）。
/// `diag` 只是 debug 构造里的诊断串（当前 DOM 焦点 / `hasFocus()` / 元素还在不在），
/// 用来区分「前端那条耳朵没响」与「响了但原生焦点没救回来」。
#[tauri::command]
pub fn cmd_focus_main_webview(window: tauri::Window, diag: Option<String>) -> Result<(), String> {
    if let Some(diag) = diag {
        log(format!("前端请求还焦点：{diag}"));
    }
    // 与事件驱动那条同一个闸：窗口在前台 + 键盘焦点不在子窗口里才动
    let attempt = refocus_once(window.app_handle());
    log(format!(
        "前端请求还焦点：结果={}",
        match attempt {
            Attempt::Done => "不用动/收工",
            Attempt::Retry => "已动手待确认",
        }
    ));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refocus_only_when_window_focused_and_focus_really_lost() {
        assert!(should_refocus(true, true));
        // 键盘焦点在某个子窗口上（主 webview / 原生子 webview）→ 不抢
        assert!(!should_refocus(true, false));
        // 窗口已经不在前台 → 不动
        assert!(!should_refocus(false, true));
        assert!(!should_refocus(false, false));
    }

    #[test]
    fn focus_lost_unless_focus_is_inside_our_window() {
        // 焦点在 blockquote webview 子窗口链里 → 没丢（右侧「网页」标签也走这条）
        assert!(!focus_lost_from(false, false, true));
        // 焦点就在顶层窗口自己身上 → 丢了（真机实测切回来时的就是这个状态）
        assert!(focus_lost_from(false, true, true));
        // 哪儿都没有焦点 → 丢了
        assert!(focus_lost_from(true, false, false));
        // ⚠️ 根窗口不是我们（GetGUIThreadInfo(0) 读到的是别的进程/线程）→ 也要当丢了，
        // 否则激活过程中那几拍会全部误判成「没事」
        assert!(focus_lost_from(false, false, false));
    }

    #[test]
    fn retry_delays_are_increasing() {
        // 激活是异步的：节奏必须越放越宽，且不能一次性全打在同一拍上
        let mut prev = 0;
        for delay in RETRY_DELAYS_MS {
            assert!(delay > prev, "重试节奏必须递增: {RETRY_DELAYS_MS:?}");
            prev = delay;
        }
        // 第一拍必须够早：真机实测 Windows 自己要把焦点拖到 ~600ms 才交回 webview
        assert!(RETRY_DELAYS_MS[0] <= 20, "第一拍太晚: {RETRY_DELAYS_MS:?}");
        // 最后一拍要盖住那段空窗
        assert!(RETRY_DELAYS_MS[RETRY_DELAYS_MS.len() - 1] >= 400);
    }
}
