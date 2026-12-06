//! 端到端：**真实 HTTP 信令** + 真实 `PeerConnection` 的 guest 链路。
//!
//! 分工与 `tests/peer_loopback.rs` 刻意不同：
//!   · loopback 只证明「webrtc-rs 自己能协商」（不碰 HTTP，不碰信令 JSON）；
//!   · 这里用 [`FakeSignaling`] 撑起 join / SSE / signal，两侧都走真实的
//!     `SignalingClient` 与 `run_guest` —— 于是**帧形状**（`kind`/`sdp`/`cand`）、
//!     **trickle 顺序**（candidate 早于 answer 到达）、**kicked 时序**都被覆盖。
//!
//! host 侧是测试专用的最小实现（本 crate 只做 guest）。它的价值不在于「实现得好」，
//! 而在于它是**按 TS 侧 `rtc.ts` 的字段与顺序写的第二个客户端**：两边能互通，
//! 说明 `signaling.rs` / `peer.rs` 的镜像没有走样。

use std::sync::atomic::AtomicUsize;
use std::sync::Arc;
use std::time::Duration;

use bytes::BytesMut;
use serde_json::{json, Value};
use tokio::sync::mpsc;
use webrtc::data_channel::{DataChannel, DataChannelEvent};
use webrtc::peer_connection::{
    register_default_interceptors, MediaEngine, PeerConnection, PeerConnectionBuilder,
    PeerConnectionEventHandler, RTCConfigurationBuilder, RTCIceCandidateInit,
    RTCPeerConnectionIceEvent, RTCSessionDescription, Registry,
};
use webrtc::runtime::{channel, timeout, Sender};

use super::fake_signaling::FakeSignaling;
use crate::peer::{run_guest, rt, GuestOptions, PeerCommand, PeerEvent, PeerState, WireCandidate};
use crate::signaling::{SignalingClient, SignalingEvent, SignalingRole};

const ROOM: &str = "virlen:dk-e2e-desk";

/// `Runtime::block_on` 只接受 `Output = ()`，结果经 slot 搬出来（同 loopback 的手法）。
fn block_on<F, T>(future: F) -> T
where
    F: std::future::Future<Output = T>,
{
    let mut out: Option<T> = None;
    {
        let slot = &mut out;
        rt().block_on(Box::pin(async move {
            *slot = Some(future.await);
        }));
    }
    out.expect("future 未跑完")
}

/* ------------------------------ host 侧（测试专用） ------------------------------ */

enum HostLink {
    Open,
    Message(Vec<u8>),
    Close,
}

/// host 只关心候选：DataChannel 是自己建的，poll 在主循环外（单消费者）。
struct HostHandler {
    cand_tx: mpsc::UnboundedSender<WireCandidate>,
}

#[async_trait::async_trait]
impl PeerConnectionEventHandler for HostHandler {
    async fn on_ice_candidate(&self, event: RTCPeerConnectionIceEvent) {
        if let Ok(init) = event.candidate.to_json() {
            let _ = self.cand_tx.send(WireCandidate::from_init(&init));
        }
    }
}

/// 一条 host 链路：join → 等 guest → offer → answer/candidate → DataChannel。
///
/// 收到 guest 的任意一帧就经 `inbound` 交回测试；`stop` 收到任何值即收尾。
async fn host_loop(
    base_url: String,
    room: String,
    ready: Sender<()>,
    inbound: Sender<Vec<u8>>,
    mut stop: mpsc::UnboundedReceiver<()>,
) -> Result<(), String> {
    let (mut sig, mut sig_rx) = SignalingClient::new(
        &base_url,
        room,
        SignalingRole::Host,
        Some("dk-e2e-desk".to_owned()),
        Some("e2e-desk".to_owned()),
    );
    sig.join().await?;
    let _ = ready.try_send(());

    let (link_tx, mut link_rx) = mpsc::unbounded_channel::<HostLink>();
    let (cand_tx, mut cand_rx) = mpsc::unbounded_channel::<WireCandidate>();

    let mut pc: Option<Arc<dyn PeerConnection>> = None;
    let mut dc: Option<Arc<dyn DataChannel>> = None;
    // answer 到达之前的候选：`set_remote_description` 之前 `add_ice_candidate` 会失败
    let mut pending: Vec<RTCIceCandidateInit> = Vec::new();
    let mut offered = false;

    loop {
        tokio::select! {
            _ = stop.recv() => break,

            signalling = sig_rx.recv() => {
                match signalling {
                    // guest 进房：建通道 + 发 offer（真链路里 host 是发起方）
                    Some(SignalingEvent::Peer(Some(_))) if !offered => {
                        let mut media = MediaEngine::default();
                        media.register_default_codecs().map_err(|e| e.to_string())?;
                        let registry = register_default_interceptors(Registry::new(), &mut media)
                            .map_err(|e| e.to_string())?;
                        let peer: Arc<dyn PeerConnection> = Arc::new(
                            PeerConnectionBuilder::new()
                                .with_configuration(RTCConfigurationBuilder::new().build())
                                .with_media_engine(media)
                                .with_interceptor_registry(registry)
                                .with_handler(Arc::new(HostHandler { cand_tx: cand_tx.clone() }))
                                .with_runtime(rt())
                                .with_udp_addrs(vec!["0.0.0.0:0".to_owned()])
                                .build()
                                .await
                                .map_err(|e| e.to_string())?,
                        );
                        let host_dc = peer
                            .create_data_channel("virlen", None)
                            .await
                            .map_err(|e| e.to_string())?;

                        // 必须有人 poll（单消费者），否则 channel 的 driver 不推进
                        let poll_dc = Arc::clone(&host_dc);
                        let poll_link = link_tx.clone();
                        rt().spawn(Box::pin(async move {
                            while let Some(event) = poll_dc.poll().await {
                                let keep = match event {
                                    DataChannelEvent::OnOpen => {
                                        poll_link.send(HostLink::Open).is_ok()
                                    }
                                    DataChannelEvent::OnMessage(msg) => {
                                        poll_link.send(HostLink::Message(msg.data.to_vec())).is_ok()
                                    }
                                    DataChannelEvent::OnClose => {
                                        let _ = poll_link.send(HostLink::Close);
                                        false
                                    }
                                    _ => true,
                                };
                                if !keep {
                                    return;
                                }
                            }
                            let _ = poll_link.send(HostLink::Close);
                        }));

                        let offer = peer.create_offer(None).await.map_err(|e| e.to_string())?;
                        peer.set_local_description(offer)
                            .await
                            .map_err(|e| e.to_string())?;
                        let local = peer
                            .local_description()
                            .await
                            .ok_or("host 没有 local description")?;
                        sig.send(&json!({ "kind": "offer", "sdp": local })).await;

                        pc = Some(peer);
                        dc = Some(host_dc);
                        offered = true;
                    }
                    Some(SignalingEvent::Data(data)) => {
                        handle_host_signal(&pc, &mut pending, data).await?;
                    }
                    // 对端离开：拆掉旧上下文，等下一个（真链路的 host 同口径 ——
                    // 不拆就会用旧 pc 对上新的 guest，offer 永远发不出去）
                    Some(SignalingEvent::Peer(None)) => {
                        if let Some(pc) = pc.take() {
                            let _ = pc.close().await;
                        }
                        dc = None;
                        offered = false;
                    }
                    Some(SignalingEvent::Kicked { .. }) => break,
                    Some(SignalingEvent::Error(message)) => return Err(message),
                    _ => {}
                }
            }

            candidate = cand_rx.recv() => {
                if let Some(cand) = candidate {
                    sig.send(&json!({ "kind": "candidate", "cand": cand })).await;
                }
            }

            link = link_rx.recv() => {
                match link {
                    Some(HostLink::Open) => {
                        if let Some(dc) = &dc {
                            let _ = dc.send(BytesMut::from(&b"host-hello"[..])).await;
                        }
                    }
                    Some(HostLink::Message(bytes)) => {
                        let _ = inbound.try_send(bytes);
                    }
                    // 通道关掉只是这次会话结束，host 继续待在房间里等下一次
                    Some(HostLink::Close) => {
                        dc = None;
                        offered = false;
                    }
                    None => {}
                }
            }
        }
    }

    if let Some(pc) = pc.take() {
        let _ = pc.close().await;
    }
    sig.close();
    Ok(())
}

async fn handle_host_signal(
    pc: &Option<Arc<dyn PeerConnection>>,
    pending: &mut Vec<RTCIceCandidateInit>,
    data: Value,
) -> Result<(), String> {
    match data.get("kind").and_then(Value::as_str) {
        Some("answer") => {
            let sdp: RTCSessionDescription =
                serde_json::from_value(data.get("sdp").cloned().ok_or("answer 缺 sdp")?)
                    .map_err(|e| format!("answer 的 sdp 无法解析：{e}"))?;
            if let Some(pc) = pc {
                pc.set_remote_description(sdp)
                    .await
                    .map_err(|e| e.to_string())?;
                for cand in pending.drain(..) {
                    let _ = pc.add_ice_candidate(cand).await;
                }
            }
        }
        Some("candidate") => {
            let Some(raw) = data.get("cand").cloned() else {
                return Ok(());
            };
            let wire: WireCandidate =
                serde_json::from_value(raw).map_err(|e| format!("candidate 无法解析：{e}"))?;
            let init = wire.into_init();
            match pc {
                Some(pc) if pc.remote_description().await.is_some() => {
                    let _ = pc.add_ice_candidate(init).await;
                }
                _ => pending.push(init),
            }
        }
        _ => {}
    }
    Ok(())
}

/* ------------------------------ 测试夹具 ------------------------------ */

struct HostHandle {
    stop: mpsc::UnboundedSender<()>,
    ready: webrtc::runtime::Receiver<()>,
    inbound: webrtc::runtime::Receiver<Vec<u8>>,
}

/// 起一个 host 并等它 join 完成（guest 的 `requireHostOnline` 依赖这一步）。
fn start_host(base_url: String, room: String) -> HostHandle {
    let (ready_tx, ready_rx) = channel::<()>(1);
    let (inbound_tx, inbound_rx) = channel::<Vec<u8>>(8);
    let (stop_tx, stop_rx) = mpsc::unbounded_channel();
    rt().spawn(Box::pin(async move {
        if let Err(message) = host_loop(base_url, room, ready_tx, inbound_tx, stop_rx).await {
            eprintln!("[e2e] host_loop 结束：{message}");
        }
    }));
    HostHandle {
        stop: stop_tx,
        ready: ready_rx,
        inbound: inbound_rx,
    }
}

struct GuestHandle {
    commands: mpsc::UnboundedSender<PeerCommand>,
    events: mpsc::UnboundedReceiver<PeerEvent>,
}

fn start_guest(base_url: String, room: String) -> GuestHandle {
    let (command_tx, command_rx) = mpsc::unbounded_channel();
    let (event_tx, event_rx) = mpsc::unbounded_channel();
    let buffered = Arc::new(AtomicUsize::new(0));
    let options = GuestOptions {
        base_url,
        room,
        device_key: Some("mk-e2e-guest".to_owned()),
        client_name: Some("e2e-guest".to_owned()),
        // 空 = `run_guest` 自己去 `/ice` 取（顺便验证这条路径）
        ice_servers: Vec::new(),
    };
    rt().spawn(Box::pin(async move {
        let mut commands = command_rx;
        run_guest(options, buffered, &mut commands, &event_tx).await;
    }));
    GuestHandle {
        commands: command_tx,
        events: event_rx,
    }
}

impl GuestHandle {
    /// 等到指定事件（跳过状态类中间态），超时/通道关闭即失败。
    async fn wait_for<F>(&mut self, what: &str, mut predicate: F) -> PeerEvent
    where
        F: FnMut(&PeerEvent) -> bool,
    {
        for _ in 0..80 {
            let event = timeout(&*rt(), Duration::from_secs(10), self.events.recv())
                .await
                .unwrap_or_else(|_| panic!("等「{what}」超时"))
                .unwrap_or_else(|| panic!("等「{what}」时事件通道关闭"));
            if predicate(&event) {
                return event;
            }
            if let PeerEvent::Error { code, message } = &event {
                panic!("等「{what}」时链路报错 {code}: {message}");
            }
        }
        panic!("等「{what}」时事件过多仍未命中");
    }
}

/* ------------------------------ 用例 ------------------------------ */

/// 主链路：join → offer/answer → DataChannel 双向一帧。
#[test]
fn guest_handshake_through_signaling() {
    let server = FakeSignaling::start();
    let base = server.base_url().to_owned();

    block_on(async {
        let mut host = start_host(base.clone(), ROOM.to_owned());
        timeout(&*rt(), Duration::from_secs(10), host.ready.recv())
            .await
            .expect("host join 超时")
            .expect("host ready 通道关闭");
        assert!(server.host_online(ROOM), "host 应在房间里");

        let mut guest = start_guest(base.clone(), ROOM.to_owned());

        // ① 链路 open（`connected` 不算，必须等 DataChannel open）
        guest
            .wait_for("open", |event| {
                matches!(event, PeerEvent::State(PeerState::Open))
            })
            .await;

        // ② host 主动发的一帧
        let received = guest
            .wait_for("host-hello", |event| matches!(event, PeerEvent::Message(_)))
            .await;
        match received {
            PeerEvent::Message(bytes) => assert_eq!(bytes, b"host-hello"),
            _ => unreachable!(),
        }

        // ③ guest → host
        guest
            .commands
            .send(PeerCommand::Send(b"guest-hello".to_vec()))
            .expect("guest 指令通道应活着");
        let at_host = timeout(&*rt(), Duration::from_secs(10), host.inbound.recv())
            .await
            .expect("host 等帧超时")
            .expect("host 帧通道关闭");
        assert_eq!(at_host, b"guest-hello");

        // ④ guest 在连之前确实去取过 ICE（不是静默降级）
        assert!(server.ice_hits() > 0, "guest 应请求过 /ice");

        let _ = host.stop.send(());
        let _ = guest.commands.send(PeerCommand::Close);
    });
}

/// 被顶号：第二台 guest 进房 → 第一台收到 `E_REPLACED` 且链路关闭。
///
/// 这条是「绝不自动重连」的依据：上层只有拿到这个 code 才知道不是普通掉线。
#[test]
fn second_guest_kicks_the_first() {
    let server = FakeSignaling::start();
    let base = server.base_url().to_owned();

    block_on(async {
        let mut host = start_host(base.clone(), ROOM.to_owned());
        timeout(&*rt(), Duration::from_secs(10), host.ready.recv())
            .await
            .expect("host join 超时")
            .expect("host ready 通道关闭");

        let mut first = start_guest(base.clone(), ROOM.to_owned());
        first
            .wait_for("first open", |event| {
                matches!(event, PeerEvent::State(PeerState::Open))
            })
            .await;

        let mut second = start_guest(base.clone(), ROOM.to_owned());
        second
            .wait_for("second open", |event| {
                matches!(event, PeerEvent::State(PeerState::Open))
            })
            .await;

        let replaced = first
            .wait_for("E_REPLACED", |event| {
                matches!(event, PeerEvent::Error { code, .. } if *code == "E_REPLACED")
            })
            .await;
        match replaced {
            PeerEvent::Error { message, .. } => {
                assert!(message.contains("另一台设备"), "文案应说清是顶号：{message}")
            }
            _ => unreachable!(),
        }
        // 被顶号之后必须收敛到 closed（上层据此不再重连）
        first
            .wait_for("first closed", |event| {
                matches!(event, PeerEvent::State(PeerState::Closed))
            })
            .await;

        let _ = host.stop.send(());
        let _ = first.commands.send(PeerCommand::Close);
        let _ = second.commands.send(PeerCommand::Close);
    });
}

/// 房间里没有 host 时 guest 直接失败（不是先占位再等 15 秒超时）。
#[test]
fn guest_without_host_fails_fast() {
    let server = FakeSignaling::start();
    let base = server.base_url().to_owned();

    block_on(async {
        let mut guest = start_guest(base, ROOM.to_owned());
        let failure = guest
            .wait_for("电脑不在线", |event| {
                matches!(event, PeerEvent::Error { .. })
            })
            .await;
        match failure {
            PeerEvent::Error { code, message } => {
                assert_eq!(code, "E_TRANSPORT");
                assert!(message.contains("电脑不在线"), "文案应为电脑不在线：{message}");
            }
            _ => unreachable!(),
        }
        assert!(!server.host_online(ROOM), "没有 host 的房间应查得到离线");
    });
}
