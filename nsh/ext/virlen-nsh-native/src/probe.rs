//! M1 的唯一未知项验证：**一个 Rust 类被 TSX `new` 出来，后台线程的事件经引擎
//! 线程 `post` 回 TSX 回调**。
//!
//! 为什么单独一个探针：WebRTC 的 DataChannel 事件正是这个形状 —— 事件发生在
//! tokio 线程，`Callback` 内部是 `Rc`（非 `Send`），只能在引擎线程 `post`。
//! 这条通路不先跑通，signaling / peer / transport 三个文件都没有地基。
//!
//! 形状刻意与 `Transport` 对齐（`on_*` 注册 + 句柄注销 + `start`/`stop`），
//! 这样正式实现可以从这里长出来，而不是推翻重写。

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

use nsh_core::prelude::*;

/// 一行输出的来源。真实实现里是 `onmessage` / `onstatechange` / `onerror`。
#[class]
pub struct Probe {
    /// `None` 是已注销的槽位：索引即句柄，注销不重排（重排会让已有句柄错位）。
    /// `Vec<Option<Callback<..>>>` 实现 `Trace`，所以 `#[class]` 会把回调报给
    /// QuickJS 的收集器 —— 回调捕获了本对象也不会泄漏。
    listeners: Vec<Option<Callback<String>>>,
    /// 后台线程的停止标志。`Arc<AtomicBool>` 不实现 `Trace`，宏会跳过该字段
    /// （安全：它不持有 JS 回调）。
    stop_flag: Option<Arc<AtomicBool>>,
}

#[class]
impl Probe {
    /// 一个新探针。
    pub fn new() -> Self {
        Probe {
            listeners: Vec::new(),
            stop_flag: None,
        }
    }

    /// 订阅一行输出；返回的句柄交给 `removeListener` 注销。
    // `#[args(line)]` 只影响 TS 侧的参数名：`(line: string) => void`。
    pub fn on_line(&mut self, #[args(line)] listener: Callback<String>) -> u64 {
        self.listeners.push(Some(listener));
        (self.listeners.len() - 1) as u64
    }

    /// 注销 `onLine` 的订阅。重复注销同一个句柄无副作用。
    pub fn remove_listener(&mut self, id: u64) {
        if let Some(slot) = self.listeners.get_mut(id as usize) {
            *slot = None;
        }
    }

    /// 起一个**普通 Rust 线程**（模拟 webrtc-rs 的 tokio 线程）发 5 行，
    /// 每行经引擎线程回到 TSX；resolve 时已全部送达。
    ///
    /// `async fn` 决定它跑在引擎线程的一个任务里：`post` 合法，`timer` 可用。
    pub async fn start(this: Instance<Self>) {
        let flag = Arc::new(AtomicBool::new(false));
        // 已在跑：`replace` 拿回旧值，直接返回（重复点按不该起两条线程）
        if this
            .with_mut(|probe| probe.stop_flag.replace(flag.clone()))
            .is_some()
        {
            return;
        }

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        let worker_flag = flag.clone();
        std::thread::spawn(move || {
            for i in 0..5 {
                if worker_flag.load(Ordering::Relaxed) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(120));
                if tx.send(format!("tick {i}")).is_err() {
                    break;
                }
            }
        });

        // 泵：引擎线程上 await 跨线程队列，再 `post` 给 TSX。
        // `Callback` 不能跨线程，所以「跨线程」这一步只搬 String。
        while let Some(line) = rx.recv().await {
            let listeners: Vec<Callback<String>> = this.with(|probe| {
                probe
                    .listeners
                    .iter()
                    .flatten()
                    .cloned()
                    .collect::<Vec<_>>()
            });
            for listener in listeners {
                listener.post(line.clone());
            }
        }

        this.with_mut(|probe| probe.stop_flag = None);
    }

    /// 让正在跑的线程停下（下一次循环检查时退出）。立即返回。
    pub fn stop(&mut self) {
        if let Some(flag) = self.stop_flag.take() {
            flag.store(true, Ordering::Relaxed);
        }
    }
}
