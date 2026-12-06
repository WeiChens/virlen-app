//! 本地直连：两个 `PeerConnection` 在 127.0.0.1 上完成 offer/answer + ICE，
//! 建起 DataChannel，互发一帧。
//!
//! 为什么先做这个：真链路要「信令服务 + 桌面端在线 + 浏览器互通」三件事同时对，
//! 出错时无法区分是哪一层。这一条只依赖 webrtc-rs 自己，把它钉死后，
//! 后面 signaling 出问题就一定是信令，而不是协商。
//!
//! 用的是**非 trickle**（等 ICE 收集完再交换整份 SDP）：本测试没有信令通道，
//! 真实链路仍走 trickle（见 peer.rs 的 `on_ice_candidate`）。
//!
//! 角色与真链路一致：host 发 offer，guest 应答。

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use webrtc::data_channel::{DataChannel, DataChannelEvent};
use webrtc::peer_connection::{
    register_default_interceptors, MediaEngine, PeerConnection, PeerConnectionBuilder,
    PeerConnectionEventHandler, RTCConfigurationBuilder, RTCIceGatheringState, Registry,
};
use webrtc::runtime::{channel, default_runtime, timeout, Runtime, Sender};

/// `default_runtime()` 每调一次会**新建**一个 runtime，而 `PeerConnection` 的任务
/// 只跑在 build 时注入的那一个上 —— 所以进程内必须只解析一次，然后 clone 句柄。
fn rt() -> Arc<dyn Runtime> {
    static RT: OnceLock<Arc<dyn Runtime>> = OnceLock::new();
    Arc::clone(
        RT.get_or_init(|| default_runtime().expect("webrtc 需要 runtime-tokio 特性")),
    )
}

/// 把 future 跑在 `rt()` 上并取回结果（`Runtime::block_on` 只接受 `()` 输出，
/// 所以结果经一个 slot 搬出来 —— 与 webrtc 示例的 `common::block_on` 同一手法）。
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

/// host 侧：只关心 ICE 收集完成（非 trickle）。
#[derive(Clone)]
struct HostHandler {
    gathered: Sender<()>,
}

#[async_trait::async_trait]
impl PeerConnectionEventHandler for HostHandler {
    async fn on_ice_gathering_state_change(&self, state: RTCIceGatheringState) {
        if state == RTCIceGatheringState::Complete {
            let _ = self.gathered.try_send(());
        }
    }
}

/// guest 侧：接住远端建好的 DataChannel，收到什么就回 `echo:` 什么。
struct GuestHandler {
    runtime: Arc<dyn Runtime>,
    gathered: Sender<()>,
    inbound: Sender<String>,
}

#[async_trait::async_trait]
impl PeerConnectionEventHandler for GuestHandler {
    async fn on_ice_gathering_state_change(&self, state: RTCIceGatheringState) {
        if state == RTCIceGatheringState::Complete {
            let _ = self.gathered.try_send(());
        }
    }

    async fn on_data_channel(&self, dc: Arc<dyn DataChannel>) {
        // 必须 spawn：在 handler 里直接 poll 会挡住 driver（webrtc 示例的注释同此）
        let inbound = self.inbound.clone();
        self.runtime.spawn(Box::pin(async move {
            while let Some(event) = dc.poll().await {
                match event {
                    DataChannelEvent::OnMessage(msg) => {
                        let text = String::from_utf8_lossy(&msg.data).to_string();
                        let _ = dc.send_text(&format!("echo:{text}")).await;
                        let _ = inbound.try_send(text);
                    }
                    DataChannelEvent::OnClose => break,
                    _ => {}
                }
            }
        }));
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let (host_gathered_tx, mut host_gathered_rx) = channel::<()>(1);
    let (guest_gathered_tx, mut guest_gathered_rx) = channel::<()>(1);
    let (guest_inbound_tx, mut guest_inbound_rx) = channel::<String>(8);
    let (host_inbound_tx, mut host_inbound_rx) = channel::<String>(8);

    // ── host ──
    let mut host_media = MediaEngine::default();
    host_media.register_default_codecs()?;
    let host_registry = register_default_interceptors(Registry::new(), &mut host_media)?;
    let host = PeerConnectionBuilder::new()
        .with_configuration(RTCConfigurationBuilder::new().build())
        .with_media_engine(host_media)
        .with_interceptor_registry(host_registry)
        .with_handler(Arc::new(HostHandler {
            gathered: host_gathered_tx,
        }))
        .with_runtime(rt())
        .with_udp_addrs(vec!["0.0.0.0:0".to_string()])
        .build()
        .await?;

    let host_dc = host.create_data_channel("virlen", None).await?;

    // host 侧自己开的通道：open 后发 `ping`，把收到的回复交回测试
    let host_dc_events = Arc::clone(&host_dc);
    rt().spawn(Box::pin(async move {
        while let Some(event) = host_dc_events.poll().await {
            match event {
                DataChannelEvent::OnOpen => {
                    let _ = host_dc_events.send_text("ping").await;
                }
                DataChannelEvent::OnMessage(msg) => {
                    let _ = host_inbound_tx
                        .try_send(String::from_utf8_lossy(&msg.data).to_string());
                }
                DataChannelEvent::OnClose => break,
                _ => {}
            }
        }
    }));

    let offer = host.create_offer(None).await?;
    host.set_local_description(offer).await?;
    timeout(&*rt(), Duration::from_secs(5), host_gathered_rx.recv()).await?;
    let offer_sdp = host
        .local_description()
        .await
        .ok_or("host 没有 local description")?;

    // ── guest ──
    let mut guest_media = MediaEngine::default();
    guest_media.register_default_codecs()?;
    let guest_registry = register_default_interceptors(Registry::new(), &mut guest_media)?;
    let guest = PeerConnectionBuilder::new()
        .with_configuration(RTCConfigurationBuilder::new().build())
        .with_media_engine(guest_media)
        .with_interceptor_registry(guest_registry)
        .with_handler(Arc::new(GuestHandler {
            runtime: rt(),
            gathered: guest_gathered_tx,
            inbound: guest_inbound_tx,
        }))
        .with_runtime(rt())
        .with_udp_addrs(vec!["0.0.0.0:0".to_string()])
        .build()
        .await?;

    guest.set_remote_description(offer_sdp).await?;
    let answer = guest.create_answer(None).await?;
    guest.set_local_description(answer).await?;
    timeout(&*rt(), Duration::from_secs(5), guest_gathered_rx.recv()).await?;
    let answer_sdp = guest
        .local_description()
        .await
        .ok_or("guest 没有 local description")?;

    host.set_remote_description(answer_sdp).await?;

    // ── 一帧往返 ──
    let guest_got = timeout(&*rt(), Duration::from_secs(10), guest_inbound_rx.recv())
        .await?
        .ok_or("guest 没收到消息")?;
    assert_eq!(guest_got, "ping", "guest 收到的应是 host 发的 ping");

    let host_got = timeout(&*rt(), Duration::from_secs(10), host_inbound_rx.recv())
        .await?
        .ok_or("host 没收到回复")?;
    assert_eq!(host_got, "echo:ping", "host 收到的应是 guest 回的 echo");

    host.close().await?;
    guest.close().await?;
    Ok(())
}

#[test]
fn local_datachannel_roundtrip() {
    block_on(async {
        run().await.expect("本地直连失败");
    });
}
