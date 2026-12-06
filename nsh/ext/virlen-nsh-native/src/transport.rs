//! 对外类：TSX 看到的 `Transport`（`state` / `bufferedAmount` / `send` / `close` / 三组回调）。
//!
//! 这是一个**桥**，不含协议逻辑：
//! - 后台：`std::thread` 里跑 `peer::run_guest`（它需要自己的 tokio runtime）；
//! - 引擎线程：一个 `spawn` 的泵把 channel 里的事件转成 `Callback::post`
//!   （`Callback` 内部是 `Rc`，非 `Send`，只能在引擎线程调用）。
//!
//! ⚠️ 成员语义唯一源是 `virlen-remote/src/transport/types.ts` 的 `Transport` 接口
//! 与 `rtc.ts` 的实现口径：非 `open` 时 `send` **静默丢弃**、状态只在变化时上报。

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nsh_core::prelude::*;
use tokio::sync::mpsc;

use crate::peer::{run_guest, rt, GuestOptions, PeerCommand, PeerEvent, PeerState};

/// 等 `whenReady` 的上限（`Transport` 侧的超时由协议层另有 15s，这里只是兜底）。
const READY_POLL_MS: u64 = 20;
const READY_TIMEOUT_MS: u64 = 15_000;

/// 一条 RTC 链路（guest 角色）。TSX 侧 `new RtcTransport(baseUrl, room)`。
#[class]
pub struct RtcTransport {
    base_url: String,
    room: String,
    device_key: String,
    /// 后台任务的指令入口；`None` = 尚未 `start()`
    commands: Option<mpsc::UnboundedSender<PeerCommand>>,
    state: String,
    buffered: f64,
    /// `None` 是已注销的槽位（索引即句柄，不重排）
    message_listeners: Vec<Option<Callback<Vec<u8>>>>,
    state_listeners: Vec<Option<Callback<String>>>,
    error_listeners: Vec<Option<Callback<(String, String)>>>,
}

#[class]
impl RtcTransport {
    /// 一条指向 `room`（由 `roomFor(电脑 key)` 派生）的链路。`start()` 之前不连。
    ///
    /// `data_dir` 传 TSX 的 `process.dataDir`（nsh-core 0.8.1 没有 `data_dir()`，路径由 host 给）。
    ///
    /// `device_key` 是**设备 key 的唯一源在 TSX**（`state/identity.ts` 的 `mk-…`）：同一个 key
    /// 既用于信令、也用于 `host.hello` 的 `mobileKey`。若两边各生成一份，电脑端会把同一台设备
    /// 记成两台（一个在「已绑定」、一个在日志里），「移除这台」也对不上。
    /// 传 `None` 时才退回到本机文件（探针 / 将来若做 host 侧控制台走这条路）。
    pub fn new(
        base_url: String,
        room: String,
        data_dir: Option<String>,
        device_key: Option<String>,
    ) -> Self {
        let device_key = device_key
            .map(|key| key.trim().to_owned())
            .filter(|key| key.starts_with("mk-") && key.len() > 3)
            .unwrap_or_else(|| load_or_create_device_key(data_dir.as_deref()));
        Self {
            base_url,
            room,
            device_key,
            commands: None,
            state: "connecting".to_owned(),
            buffered: 0.0,
            message_listeners: Vec::new(),
            state_listeners: Vec::new(),
            error_listeners: Vec::new(),
        }
    }

    /// 链路状态：`connecting` / `open` / `closed`。
    #[getter]
    pub fn state(&self) -> String {
        self.state.clone()
    }

    /// 未发出的字节数。DataChannel 的 `send()` 不阻塞，接收慢时会静默堆积 —— 协议层靠它做背压。
    #[getter]
    pub fn buffered_amount(&self) -> f64 {
        self.buffered
    }

    /// 加入房间并开始协商。重复调用无副作用。
    ///
    /// `async fn` 跑在引擎线程的一个任务里：起后台线程 + 起事件泵，随后立刻 resolve
    /// （链路的生命周期由状态回调表达，不是靠 await 这个 Promise）。
    pub async fn start(this: Instance<Self>) {
        let prepared = this.with_mut(|transport| {
            if transport.commands.is_some() {
                return None;
            }
            let (command_tx, command_rx) = mpsc::unbounded_channel();
            let (event_tx, event_rx) = mpsc::unbounded_channel();
            transport.commands = Some(command_tx);
            let buffered = Arc::new(AtomicUsize::new(0));
            let options = GuestOptions {
                base_url: transport.base_url.clone(),
                room: transport.room.clone(),
                device_key: Some(transport.device_key.clone()),
                client_name: Some("Virlen NSH".to_owned()),
                // 空 = 由 run_guest 在 tokio 线程上向信令服务取（不能在这里 await，
                // 那是引擎线程，3 秒超时会把 UI 冻住）
                ice_servers: Vec::new(),
            };
            Some((options, command_rx, event_tx, event_rx, buffered))
        });

        let Some((options, mut command_rx, event_tx, mut event_rx, buffered)) = prepared else {
            return;
        };

        // 后台线程：webrtc-rs 与 reqwest 都要有自己的 tokio 上下文
        let buffered_peer = Arc::clone(&buffered);
        std::thread::spawn(move || {
            rt().block_on(Box::pin(async move {
                run_guest(options, buffered_peer, &mut command_rx, &event_tx).await;
            }));
        });

        // 引擎线程的泵：channel → Callback::post
        spawn(async move {
            while let Some(event) = event_rx.recv().await {
                let buffered = buffered.load(Ordering::Relaxed);
                this.with_mut(|transport| transport.dispatch(event, buffered));
            }
        });
    }

    /// 等链路真正可用（DataChannel open）。失败 / 关闭 → reject。
    pub async fn when_ready(this: Instance<Self>) -> Result<(), String> {
        let waited = Arc::new(AtomicUsize::new(0));
        loop {
            let state = this.with(|transport| transport.state.clone());
            match state.as_str() {
                "open" => return Ok(()),
                "closed" => return Err("transport closed".to_owned()),
                _ => {}
            }
            if waited.load(Ordering::Relaxed) >= READY_TIMEOUT_MS as usize {
                return Err("链路超时".to_owned());
            }
            timer(Duration::from_millis(READY_POLL_MS)).await;
            waited.fetch_add(READY_POLL_MS as usize, Ordering::Relaxed);
        }
    }

    /// 发一帧。链路非 `open` 时**静默丢弃**（与 TS 同口径）。
    pub fn send(&mut self, bytes: Vec<u8>) {
        if self.state != "open" {
            return;
        }
        if let Some(tx) = &self.commands {
            let _ = tx.send(PeerCommand::Send(bytes));
        }
    }

    /// 关链路。幂等。
    pub fn close(&mut self) {
        if self.state == "closed" {
            return;
        }
        if let Some(tx) = self.commands.take() {
            let _ = tx.send(PeerCommand::Close);
        }
        self.state = "closed".to_owned();
        for listener in self.state_listeners.iter().flatten() {
            listener.post("closed".to_owned());
        }
    }

    /// 订阅「收到一帧」；返回句柄，交给 `removeListener("message", id)`。
    pub fn on_message(&mut self, #[args(bytes)] listener: Callback<Vec<u8>>) -> u64 {
        self.message_listeners.push(Some(listener));
        (self.message_listeners.len() - 1) as u64
    }

    /// 订阅「链路状态变化」。
    pub fn on_state_change(&mut self, #[args(state)] listener: Callback<String>) -> u64 {
        self.state_listeners.push(Some(listener));
        (self.state_listeners.len() - 1) as u64
    }

    /// 订阅「链路级错误」。`E_REPLACED`（被顶号）是唯一「不能重连」的那种。
    pub fn on_error(
        &mut self,
        #[args(code, message)] listener: Callback<(String, String)>,
    ) -> u64 {
        self.error_listeners.push(Some(listener));
        (self.error_listeners.len() - 1) as u64
    }

    /// 注销订阅。`kind` = `"message"` / `"state"` / `"error"`。重复注销无副作用。
    pub fn remove_listener(&mut self, kind: String, id: u64) {
        let slot = id as usize;
        match kind.as_str() {
            "state" => {
                if let Some(slot) = self.state_listeners.get_mut(slot) {
                    *slot = None;
                }
            }
            "error" => {
                if let Some(slot) = self.error_listeners.get_mut(slot) {
                    *slot = None;
                }
            }
            _ => {
                if let Some(slot) = self.message_listeners.get_mut(slot) {
                    *slot = None;
                }
            }
        }
    }

    fn dispatch(&mut self, event: PeerEvent, buffered: usize) {
        self.buffered = buffered as f64;
        match event {
            PeerEvent::State(state) => {
                let next = state.as_str().to_owned();
                if self.state == next {
                    return;
                }
                self.state = next.clone();
                for listener in self.state_listeners.iter().flatten() {
                    listener.post(next.clone());
                }
            }
            PeerEvent::Message(bytes) => {
                for listener in self.message_listeners.iter().flatten() {
                    listener.post(bytes.clone());
                }
            }
            PeerEvent::Error { code, message } => {
                for listener in self.error_listeners.iter().flatten() {
                    listener.post((code.to_owned(), message.clone()));
                }
            }
        }
        // 状态是 `closed` 之后不再接受新指令
        if self.state == PeerState::Closed.as_str() {
            self.commands = None;
        }
    }
}

/// 设备 key：本端在服务端日志 / 房主校验里的身份。
///
/// 落 `<dataDir>/nsh-device-key`（进程重启不变）；**不是密码学随机**，只用于标识设备
/// —— 真正的安全边界是电脑端的授权凭证那一层（M2）。
fn load_or_create_device_key(data_dir: Option<&str>) -> String {
    let path = data_dir.map(|dir| Path::new(dir).join("nsh-device-key"));
    if let Some(path) = &path {
        if let Ok(text) = std::fs::read_to_string(path) {
            let key = text.trim();
            if key.starts_with("mk-") && key.len() > 3 {
                return key.to_owned();
            }
        }
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let key = format!("mk-{nanos:x}{:x}", std::process::id());
    if let Some(path) = &path {
        let _ = std::fs::write(path, &key);
    }
    key
}
