//! guest 角色链路：信令 → offer/answer → DataChannel → 字节帧。
//!
//! ⚠️ 语义唯一源是 `virlen-remote/src/transport/rtc.ts`（电脑端与手机端共用的那份）。
//! 本文件是它的 Rust 镜像 —— 状态映射、trickle 顺序、被顶号的处理都必须逐条对应，
//! 否则会出现「一端认为还连着、另一端已经拆了」这种最难查的分叉。
//!
//! ## 为什么是一个长驻 async 任务而不是一个对象
//!
//! `PeerConnection` / `DataChannel` 都是「句柄 + 后台 driver」形态，且 `poll()` 必须由
//! **单一消费者**独占。把它们塞进一个 `select!` 循环里，状态就只有一处，
//! 不会出现「回调里改状态、主流程读到旧值」。
//!
//! ## 线程
//!
//! 本任务跑在**自己的 tokio runtime**（[`rt`]）上，不在 NSH 的引擎线程：
//! `webrtc-rs` 的 driver 与 reqwest 的流式读取都需要 tokio 上下文，而引擎线程一阻塞 UI 就冻。
//! 与上层的通信全部经 channel，由 `transport.rs` 转成 `Callback::post` 回 TSX。

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

use bytes::BytesMut;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::mpsc;
use webrtc::data_channel::{DataChannel, DataChannelEvent};
use webrtc::peer_connection::{
    register_default_interceptors, MediaEngine, PeerConnection, PeerConnectionBuilder,
    PeerConnectionEventHandler, RTCConfigurationBuilder, RTCIceCandidateInit,
    RTCPeerConnectionIceEvent, RTCPeerConnectionState, RTCSessionDescription, RTCIceServer, Registry,
};
use webrtc::runtime::{default_runtime, Runtime};

use crate::signaling::{SignalingClient, SignalingEvent, SignalingRole};

/// 进程内唯一的 webrtc runtime。
///
/// `default_runtime()` 每调一次会**新建**一个 runtime，而 `PeerConnection` 的任务只跑在
/// build 时注入的那一个上 —— 所以必须只解析一次，然后 clone 句柄。
pub(crate) fn rt() -> Arc<dyn Runtime> {
    static RT: OnceLock<Arc<dyn Runtime>> = OnceLock::new();
    Arc::clone(RT.get_or_init(|| default_runtime().expect("webrtc 需要 runtime-tokio 特性")))
}

/// 对外暴露的链路状态（与 TS 的 `TransportState` 同名同义）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeerState {
    Connecting,
    Open,
    Closed,
}

impl PeerState {
    pub fn as_str(self) -> &'static str {
        match self {
            PeerState::Connecting => "connecting",
            PeerState::Open => "open",
            PeerState::Closed => "closed",
        }
    }
}

/// 链路上报给上层的事件（`transport.rs` 逐条转成 TSX 回调）。
#[derive(Debug)]
pub enum PeerEvent {
    State(PeerState),
    /// 一帧字节（帧边界由上层 `frame.ts` 解释，这里只是字节）。
    Message(Vec<u8>),
    /// 链路级错误。`code` 与 TS 的 `BridgeError.code` 同名 ——
    /// `E_REPLACED` 是唯一会被上层用来「禁止重连」的那个。
    Error {
        code: &'static str,
        message: String,
    },
}

/// 上层给链路的指令。
#[derive(Debug)]
pub enum PeerCommand {
    Send(Vec<u8>),
    Close,
}

pub struct GuestOptions {
    pub base_url: String,
    pub room: String,
    pub device_key: Option<String>,
    pub client_name: Option<String>,
    pub ice_servers: Vec<RTCIceServer>,
}

// ───────────────────────── 线上 candidate 形状 ─────────────────────────

/// 浏览器 `RTCIceCandidateInit` 的线形状：`sdpMid` / `usernameFragment` 是 **camelCase**。
///
/// ⚠️ 为什么不用 `RTCIceCandidateInit` 直接 serde：webrtc-rs 那个结构体没给
/// `sdp_mid` / `username_fragment` 加 `rename`，序列化出来是 snake_case，而 TS 端
/// （`candidate.toJSON()`）发的是 camelCase —— 直接对拷会**静默丢字段**
/// （`sdpMid` 变成 None），只在多 m-line 的会话里才炸，属于最难查的一类。
///
/// `pub(crate)` 是给测试里的 host 侧用的：它必须发**同一个线形状**，否则测试会用
/// 一份「自造的 candidate」骗过自己。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct WireCandidate {
    candidate: String,
    #[serde(rename = "sdpMid", default, skip_serializing_if = "Option::is_none")]
    sdp_mid: Option<String>,
    #[serde(rename = "sdpMLineIndex", default, skip_serializing_if = "Option::is_none")]
    sdp_mline_index: Option<u16>,
    #[serde(rename = "usernameFragment", default, skip_serializing_if = "Option::is_none")]
    username_fragment: Option<String>,
}

impl WireCandidate {
    pub(crate) fn from_init(init: &RTCIceCandidateInit) -> Self {
        Self {
            candidate: init.candidate.clone(),
            sdp_mid: init.sdp_mid.clone(),
            sdp_mline_index: init.sdp_mline_index,
            username_fragment: init.username_fragment.clone(),
        }
    }

    pub(crate) fn into_init(self) -> RTCIceCandidateInit {
        RTCIceCandidateInit {
            candidate: self.candidate,
            sdp_mid: self.sdp_mid,
            sdp_mline_index: self.sdp_mline_index,
            username_fragment: self.username_fragment,
            ..Default::default()
        }
    }
}

/// pc / dc 回调统一汇入主循环的事件（单消费者，状态只有一处）。
enum LinkEvent {
    /// 远端建好了通道：主循环存下它才能 `send`。
    DcAttached(Arc<dyn DataChannel>),
    DcOpen,
    DcMessage(Vec<u8>),
    DcClose,
    ConnState(RTCPeerConnectionState),
}

struct Handler {
    runtime: Arc<dyn Runtime>,
    link_tx: mpsc::UnboundedSender<LinkEvent>,
    cand_tx: mpsc::UnboundedSender<WireCandidate>,
}

#[async_trait::async_trait]
impl PeerConnectionEventHandler for Handler {
    async fn on_ice_candidate(&self, event: RTCPeerConnectionIceEvent) {
        // webrtc-rs 的这个事件只在**确实产生候选**时触发（candidate 不是 Option）
        if let Ok(init) = event.candidate.to_json() {
            let _ = self.cand_tx.send(WireCandidate::from_init(&init));
        }
    }

    async fn on_connection_state_change(&self, state: RTCPeerConnectionState) {
        let _ = self.link_tx.send(LinkEvent::ConnState(state));
    }

    async fn on_data_channel(&self, dc: Arc<dyn DataChannel>) {
        // 先交回句柄（主循环要 send），再起单一消费者 poll 它
        let _ = self.link_tx.send(LinkEvent::DcAttached(Arc::clone(&dc)));
        let link_tx = self.link_tx.clone();
        self.runtime.spawn(Box::pin(async move {
            while let Some(event) = dc.poll().await {
                let keep_going = match event {
                    DataChannelEvent::OnOpen => link_tx.send(LinkEvent::DcOpen).is_ok(),
                    DataChannelEvent::OnMessage(msg) => {
                        link_tx.send(LinkEvent::DcMessage(msg.data.to_vec())).is_ok()
                    }
                    DataChannelEvent::OnClose => {
                        let _ = link_tx.send(LinkEvent::DcClose);
                        false
                    }
                    _ => true,
                };
                if !keep_going {
                    return;
                }
            }
            let _ = link_tx.send(LinkEvent::DcClose);
        }));
    }
}

struct Link {
    pc: Option<Arc<dyn PeerConnection>>,
    dc: Option<Arc<dyn DataChannel>>,
    /// `set_remote_description` 之前到达的候选。
    ///
    /// TS 侧在 pc 尚未建立时直接丢弃；这里选择**缓存**（更宽容）：丢一个候选可能让
    /// 连通性退化到只能走 TURN，而缓存没有副作用 —— 换 offer 时会随 `teardown` 一起清空。
    pending: Vec<RTCIceCandidateInit>,
}

impl Link {
    fn new() -> Self {
        Self {
            pc: None,
            dc: None,
            pending: Vec::new(),
        }
    }

    async fn teardown(&mut self) {
        self.pending.clear();
        self.dc = None;
        if let Some(pc) = self.pc.take() {
            let _ = pc.close().await;
        }
    }
}

/// 主循环需要的固定搭档（避免把七八个参数逐个往下传）。
struct Ctx<'a> {
    /// 本次实际使用的 ICE（空 = 仅本机候选）
    ice_servers: &'a [RTCIceServer],
    sig: &'a SignalingClient,
    link_tx: &'a mpsc::UnboundedSender<LinkEvent>,
    cand_tx: &'a mpsc::UnboundedSender<WireCandidate>,
    events: &'a mpsc::UnboundedSender<PeerEvent>,
}

/// 跑一条 guest 链路，直到 `Close` / 被顶号 / 致命错误。
pub async fn run_guest(
    options: GuestOptions,
    buffered: Arc<AtomicUsize>,
    commands: &mut mpsc::UnboundedReceiver<PeerCommand>,
    events: &mpsc::UnboundedSender<PeerEvent>,
) {
    let (mut sig, mut sig_rx) = SignalingClient::new(
        &options.base_url,
        options.room.clone(),
        SignalingRole::Guest,
        options.device_key.clone(),
        options.client_name.clone(),
    );
    if let Err(message) = sig.join().await {
        let _ = events.send(PeerEvent::Error {
            code: "E_TRANSPORT",
            message,
        });
        return;
    }

    let (link_tx, mut link_rx) = mpsc::unbounded_channel::<LinkEvent>();
    let (cand_tx, mut cand_rx) = mpsc::unbounded_channel::<WireCandidate>();

    // ICE 在这里取（本函数已在 tokio 线程上）：3 秒超时不能压在引擎线程
    let ice_servers = if options.ice_servers.is_empty() {
        crate::ice::fetch(&options.base_url).await.unwrap_or_default()
    } else {
        options.ice_servers.clone()
    };

    let ctx = Ctx {
        ice_servers: &ice_servers,
        sig: &sig,
        link_tx: &link_tx,
        cand_tx: &cand_tx,
        events,
    };

    let mut link = Link::new();
    let mut last_state: Option<PeerState> = None;

    loop {
        tokio::select! {
            command = commands.recv() => {
                match command {
                    Some(PeerCommand::Send(bytes)) => {
                        if let Some(dc) = &link.dc {
                            // `send` 不阻塞；失败（缓冲满 / 已关闭）静默丢弃，与 TS 同口径
                            let _ = dc.send(BytesMut::from(&bytes[..])).await;
                            if let Ok(n) = dc.outstanding_bytes().await {
                                buffered.store(n, Ordering::Relaxed);
                            }
                        }
                    }
                    Some(PeerCommand::Close) | None => break,
                }
            }

            signalling = sig_rx.recv() => {
                match signalling {
                    Some(SignalingEvent::Data(data)) => {
                        if let Err(message) = handle_signal(&ctx, &mut link, &mut last_state, data).await {
                            let _ = events.send(PeerEvent::Error { code: "E_TRANSPORT", message });
                        }
                    }
                    Some(SignalingEvent::Kicked { reason }) => {
                        // 顺序刻意：先报「被顶号」，再收尾 —— 上层据此**不重连**
                        let _ = events.send(PeerEvent::Error {
                            code: "E_REPLACED",
                            message: format!("该电脑已被另一台设备接管连接（{reason}）"),
                        });
                        set_state(&mut last_state, events, PeerState::Closed);
                        link.teardown().await;
                        sig.close();
                        return;
                    }
                    Some(SignalingEvent::Error(message)) => {
                        let _ = events.send(PeerEvent::Error { code: "E_TRANSPORT", message });
                    }
                    // guest 不主动建 pc：对端出现只意味着「可以等 offer 了」
                    Some(SignalingEvent::Peer(_)) | None => {}
                }
            }

            candidate = cand_rx.recv() => {
                if let Some(cand) = candidate {
                    sig.send(&json!({ "kind": "candidate", "cand": cand })).await;
                }
            }

            link_event = link_rx.recv() => {
                match link_event {
                    Some(LinkEvent::DcAttached(dc)) => {
                        link.dc = Some(dc);
                    }
                    Some(LinkEvent::DcOpen) => {
                        set_state(&mut last_state, events, PeerState::Open);
                    }
                    Some(LinkEvent::DcMessage(bytes)) => {
                        let _ = events.send(PeerEvent::Message(bytes));
                    }
                    // 通道关闭：等对端重连，不是永久 closed（TS 同口径）
                    Some(LinkEvent::DcClose) => {
                        buffered.store(0, Ordering::Relaxed);
                        set_state(&mut last_state, events, PeerState::Connecting);
                    }
                    Some(LinkEvent::ConnState(state)) => match state {
                        // ⚠️ connected **不**置 open：`connectionState` 可能早于
                        // DataChannel 的 open（真机踩过），统一以 dc open 为准
                        RTCPeerConnectionState::Connected => {}
                        RTCPeerConnectionState::Failed | RTCPeerConnectionState::Closed => {
                            let _ = events.send(PeerEvent::Error {
                                code: "E_TRANSPORT",
                                message: format!("peer connection {state}"),
                            });
                            set_state(&mut last_state, events, PeerState::Closed);
                        }
                        RTCPeerConnectionState::Disconnected => {
                            set_state(&mut last_state, events, PeerState::Connecting);
                        }
                        _ => {}
                    },
                    None => {}
                }
            }
        }
    }

    link.teardown().await;
    sig.close();
    set_state(&mut last_state, events, PeerState::Closed);
}

/// 只在状态真的变化时上报（与 TS 的 `setState` 同语义）。
fn set_state(
    last: &mut Option<PeerState>,
    events: &mpsc::UnboundedSender<PeerEvent>,
    next: PeerState,
) {
    if *last == Some(next) {
        return;
    }
    *last = Some(next);
    let _ = events.send(PeerEvent::State(next));
}

async fn handle_signal(
    ctx: &Ctx<'_>,
    link: &mut Link,
    last_state: &mut Option<PeerState>,
    data: Value,
) -> Result<(), String> {
    match data.get("kind").and_then(Value::as_str) {
        Some("offer") => {
            // 每个 offer 视作新会话：拆掉旧上下文，避免新旧 ICE 串味
            link.teardown().await;
            set_state(last_state, ctx.events, PeerState::Connecting);

            let sdp: RTCSessionDescription =
                serde_json::from_value(data.get("sdp").cloned().ok_or("offer 缺 sdp")?)
                    .map_err(|e| format!("offer 的 sdp 无法解析：{e}"))?;

            // 先建 pc 并挂上 link.pc，候选才有地方落
            let pc = build_peer(ctx).await?;
            pc.set_remote_description(sdp)
                .await
                .map_err(|e| e.to_string())?;
            link.pc = Some(pc);

            // set_remote_description 之后才能 addIceCandidate
            let pending = std::mem::take(&mut link.pending);
            if let Some(pc) = &link.pc {
                for cand in pending {
                    let _ = pc.add_ice_candidate(cand).await;
                }
            }

            let answer = {
                let pc = link.pc.as_ref().ok_or("pc 丢失")?;
                pc.create_answer(None).await.map_err(|e| e.to_string())?
            };
            {
                let pc = link.pc.as_ref().ok_or("pc 丢失")?;
                pc.set_local_description(answer)
                    .await
                    .map_err(|e| e.to_string())?;
            }
            let local = link
                .pc
                .as_ref()
                .ok_or("pc 丢失")?
                .local_description()
                .await
                .ok_or("没有 local description")?;
            ctx.sig
                .send(&json!({ "kind": "answer", "sdp": local }))
                .await;
            Ok(())
        }
        // guest 不会收到 answer（那是 host 收的）
        Some("answer") => Ok(()),
        Some("candidate") => {
            let Some(raw) = data.get("cand").cloned() else {
                return Ok(());
            };
            let wire: WireCandidate =
                serde_json::from_value(raw).map_err(|e| format!("candidate 无法解析：{e}"))?;
            let init = wire.into_init();
            match &link.pc {
                Some(pc) if pc.remote_description().await.is_some() => {
                    // 失败忽略：坏候选不该把整条链路判死（ICE 会另择）
                    let _ = pc.add_ice_candidate(init).await;
                }
                _ => link.pending.push(init),
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

async fn build_peer(ctx: &Ctx<'_>) -> Result<Arc<dyn PeerConnection>, String> {
    let mut media = MediaEngine::default();
    media.register_default_codecs().map_err(|e| e.to_string())?;
    let registry =
        register_default_interceptors(Registry::new(), &mut media).map_err(|e| e.to_string())?;

    let handler = Arc::new(Handler {
        runtime: rt(),
        link_tx: ctx.link_tx.clone(),
        cand_tx: ctx.cand_tx.clone(),
    });

    let config = RTCConfigurationBuilder::new()
        .with_ice_servers(ctx.ice_servers.to_vec())
        .build();

    let pc = PeerConnectionBuilder::new()
        .with_configuration(config)
        .with_media_engine(media)
        .with_interceptor_registry(registry)
        .with_handler(handler)
        .with_runtime(rt())
        .with_udp_addrs(vec!["0.0.0.0:0".to_owned()])
        .build()
        .await
        .map_err(|e| e.to_string())?;

    Ok(Arc::new(pc))
}
