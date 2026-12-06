//! 信令：join / SSE events / signal / status。
//!
//! ⚠️ 唯一源是 `virlen-remote/src/transport/signaling.ts`（桌面端与手机端共用的那份）。
//! 本文件是它的 **Rust 镜像**：端点名、JSON 字段名、事件类型、错误口径必须逐字一致 ——
//! 服务端只认那一套，「改进」一下就连不上。
//!
//! 只在**自己的 tokio runtime 线程**上调用：reqwest 的流式读取与 webrtc-rs 都需要
//! tokio 上下文，而 NSH 的引擎线程没有（也不能阻塞它）。见 `peer.rs` 文件头。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

/// 房间里的角色。本端（NSH 客户端）永远是 guest。
///
/// `Host` 本端不构造（镜像 TS 的 `SignalingRole` 保留：将来若做 host 侧控制端，
/// 契约就在同一处，不用另起一份枚举）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalingRole {
    #[allow(dead_code)]
    Host,
    Guest,
}

impl SignalingRole {
    fn as_str(self) -> &'static str {
        match self {
            SignalingRole::Host => "host",
            SignalingRole::Guest => "guest",
        }
    }
}

/// 服务端推给本端的事件（与 `signaling.ts` 的 `ServerEvent` 一一对应）。
#[derive(Debug, Clone)]
pub enum SignalingEvent {
    /// 对端出现 / 离开（`None` = 离开）。
    ///
    /// payload 是 peerId，guest 侧不读它（只等 offer）；保留是为了与 TS 的 `onPeer(peerId)`
    /// 同形 —— host 侧将来要用。
    #[allow(dead_code)]
    Peer(Option<String>),
    /// 对端发来的一条信令数据（已解析的 JSON）。
    Data(Value),
    /// 被顶号。
    ///
    /// 为什么必须独立成事件而不是混进 `Error`：上层要做出**完全相反的动作** ——
    /// 普通掉线自动重连，被顶号绝不能重连（否则俩客户端互相顶来顶去）。
    Kicked { reason: String },
    /// 事件流异常（上层据此决定重连）。
    Error(String),
}

#[derive(Debug, Deserialize)]
struct PeerRef {
    id: String,
    #[allow(dead_code)]
    role: String,
}

#[derive(Debug, Deserialize)]
struct JoinResponse {
    id: String,
    #[serde(default)]
    peers: Vec<PeerRef>,
    /// 老服务没有这个字段 —— 缺省即「不知道」，不能当成离线。
    #[serde(rename = "hostOnline", default)]
    host_online: Option<bool>,
}

/// SSE 的 `data:` 行（与 TS 的 `ServerEvent` 同形）。
#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
enum ServerEvent {
    #[serde(rename = "peers")]
    Peers { peers: Vec<PeerRef> },
    #[serde(rename = "peer-joined")]
    PeerJoined { peer: PeerRef },
    #[serde(rename = "peer-left")]
    PeerLeft {
        #[allow(dead_code)]
        id: String,
    },
    #[serde(rename = "signal")]
    Signal { data: Value },
    #[serde(rename = "kicked")]
    Kicked { reason: Option<String> },
}

pub struct SignalingClient {
    base: String,
    room: String,
    role: SignalingRole,
    device_key: Option<String>,
    client_name: Option<String>,
    require_host_online: bool,
    http: reqwest::Client,
    self_id: String,
    /// 当前对端。
    ///
    /// ⚠️ 必须是**共享槽**而不是普通字段：对端变化发生在 SSE 任务里，而 `send()`
    /// 在主循环里读它。曾经这里用任务内的局部变量去重、字段只在 `join()` 里写一次 ——
    /// 结果是「join 时对端还不在，之后所有 `send` 静默 no-op」（host 角色必然踩到，
    /// 因为 offer 正是它发的）。TS 侧 `setPeer` 改的就是字段，这里同语义。
    peer_id: Arc<Mutex<Option<String>>>,
    kicked: Arc<AtomicBool>,
    closed: bool,
    events_task: Option<JoinHandle<()>>,
    events_tx: mpsc::UnboundedSender<SignalingEvent>,
}

impl SignalingClient {
    /// 造一个信令客户端。事件经返回的 receiver 交给上层（transport）。
    pub fn new(
        base_url: &str,
        room: String,
        role: SignalingRole,
        device_key: Option<String>,
        client_name: Option<String>,
    ) -> (Self, mpsc::UnboundedReceiver<SignalingEvent>) {
        let (tx, rx) = mpsc::unbounded_channel();
        (
            Self {
                base: normalize_base(base_url),
                room,
                role,
                device_key,
                client_name,
                // guest 一律要求房间里有 host：空等超时不如直接说「电脑不在线」
                require_host_online: role == SignalingRole::Guest,
                http: reqwest::Client::new(),
                self_id: String::new(),
                peer_id: Arc::new(Mutex::new(None)),
                kicked: Arc::new(AtomicBool::new(false)),
                closed: false,
                events_task: None,
                events_tx: tx,
            },
            rx,
        )
    }

    /// 加入房间；返回本端 id。成功后事件流已就绪。
    pub async fn join(&mut self) -> Result<String, String> {
        let mut body = Map::new();
        body.insert("room".into(), Value::String(self.room.clone()));
        body.insert("role".into(), Value::String(self.role.as_str().to_owned()));
        if let Some(key) = &self.device_key {
            body.insert("deviceKey".into(), Value::String(key.clone()));
        }
        if let Some(name) = &self.client_name {
            body.insert("clientName".into(), Value::String(name.clone()));
        }

        let res = self
            .http
            .post(format!("{}join", self.base))
            .json(&Value::Object(body))
            .send()
            .await
            .map_err(|e| format!("信令 join 失败：{e}"))?;

        let status = res.status();
        if !status.is_success() {
            let detail = read_error_detail(res).await;
            return Err(format!(
                "信令 join 失败：HTTP {}{detail}",
                status.as_u16()
            ));
        }

        let info: JoinResponse = res
            .json()
            .await
            .map_err(|e| format!("信令 join 应答无法解析：{e}"))?;

        self.self_id = info.id.clone();

        // 电脑不在线就别占着 guest 位（TS 侧同口径，`data.reason` = 'host-offline'）
        if self.role == SignalingRole::Guest
            && self.require_host_online
            && info.host_online == Some(false)
        {
            return Err("电脑不在线（信令房间内没有 host）".to_owned());
        }

        // 房间里可能已有对端（本端后加入）→ 先发一条 Peer，别只等 peer-joined
        let existing = info
            .peers
            .iter()
            .find(|p| p.id != self.self_id)
            .map(|p| p.id.clone());
        if let Some(id) = existing {
            set_peer(&self.events_tx, &self.peer_id, Some(id));
        }

        self.open_events();
        Ok(self.self_id.clone())
    }

    /// 把一条信令发给当前对端（无对端 / 已关闭时 no-op）。
    ///
    /// 失败**忽略**：ICE 会重试或另择候选，这里回滚只会把一次抖动放大成断链。
    pub async fn send(&self, data: &Value) {
        if self.closed || self.kicked.load(Ordering::Relaxed) {
            return;
        }
        // 短临界区（不能跨 await 持锁）：先取出来再发
        let peer = self.peer_id.lock().unwrap().clone();
        let Some(peer) = peer else { return };
        let body = json!({
            "room": self.room,
            "from": self.self_id,
            "to": peer,
            "data": data,
        });
        let _ = self
            .http
            .post(format!("{}signal", self.base))
            .json(&body)
            .send()
            .await;
    }

    /// 关掉事件流。幂等。
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        if let Some(task) = self.events_task.take() {
            // abort 会 drop future，reqwest 的连接随之关闭 —— 僵尸 SSE 会让上层一直以为
            // 服务还在（TS 侧踩过，见 docs/nsh-client/01 §6.2）
            task.abort();
        }
    }

    fn open_events(&mut self) {
        let Ok(mut url) = reqwest::Url::parse(&format!("{}events", self.base)) else {
            let _ = self
                .events_tx
                .send(SignalingEvent::Error("信令基址无效".to_owned()));
            return;
        };
        url.query_pairs_mut()
            .append_pair("room", &self.room)
            .append_pair("id", &self.self_id);

        let http = self.http.clone();
        let tx = self.events_tx.clone();
        let kicked = Arc::clone(&self.kicked);
        let peer_id = Arc::clone(&self.peer_id);
        let self_id = self.self_id.clone();

        self.events_task = Some(tokio::spawn(async move {
            let res = match http.get(url).send().await {
                Ok(res) => res,
                Err(e) => {
                    let _ = tx.send(SignalingEvent::Error(format!("信令事件流异常：{e}")));
                    return;
                }
            };
            if !res.status().is_success() {
                let _ = tx.send(SignalingEvent::Error(format!(
                    "信令事件流异常：HTTP {}",
                    res.status().as_u16()
                )));
                return;
            }

            let mut stream = res.bytes_stream();
            let mut buf = String::new();

            while let Some(chunk) = stream.next().await {
                let Ok(bytes) = chunk else {
                    let _ = tx.send(SignalingEvent::Error("信令事件流异常".to_owned()));
                    return;
                };
                buf.push_str(&String::from_utf8_lossy(&bytes));

                // SSE 按行拆：只认 `data:` 前缀，`event:` / 注释 / 空行一律跳过
                while let Some(pos) = buf.find('\n') {
                    let line: String = buf.drain(..=pos).collect();
                    let line = line.trim_end_matches(['\r', '\n']);
                    let Some(rest) = line.strip_prefix("data:") else {
                        continue;
                    };
                    let payload = rest.trim_start();
                    if payload.is_empty() {
                        continue;
                    }
                    let Ok(event) = serde_json::from_str::<ServerEvent>(payload) else {
                        continue;
                    };
                    match event {
                        ServerEvent::Peers { peers } => {
                            let other = peers
                                .into_iter()
                                .find(|p| p.id != self_id)
                                .map(|p| p.id);
                            if let Some(id) = other {
                                set_peer(&tx, &peer_id, Some(id));
                            }
                        }
                        ServerEvent::PeerJoined { peer } => {
                            set_peer(&tx, &peer_id, Some(peer.id));
                        }
                        ServerEvent::PeerLeft { .. } => {
                            set_peer(&tx, &peer_id, None);
                        }
                        ServerEvent::Signal { data } => {
                            let _ = tx.send(SignalingEvent::Data(data));
                        }
                        ServerEvent::Kicked { reason } => {
                            // 顺序刻意：先告知「被顶号」，再结束读流 ——
                            // 上层要在状态变 closed 之前就知道这条事实，否则会先安排重连
                            kicked.store(true, Ordering::Relaxed);
                            let _ = tx.send(SignalingEvent::Kicked {
                                reason: reason.unwrap_or_else(|| "replaced".to_owned()),
                            });
                            return;
                        }
                    }
                }
            }

            // 流自然走完（服务端关闭）：报一次异常，重连的账留给上层记
            let _ = tx.send(SignalingEvent::Error("信令事件流已结束".to_owned()));
        }));
    }
}

/// 对端变化才通知（与 TS 的 `setPeer` 同语义）：重复通知会让上层重复建 PeerConnection。
///
/// ⚠️ 共享槽与事件必须**同一处分写**：只改事件不写槽 → `send()` 永远没有对端
/// （offer/answer 全变成 no-op，且无任何错误）；只写槽不发事件 → 上层永远不建 pc。
fn set_peer(
    tx: &mpsc::UnboundedSender<SignalingEvent>,
    shared: &Arc<Mutex<Option<String>>>,
    next: Option<String>,
) {
    {
        let mut slot = shared.lock().unwrap();
        if *slot == next {
            return;
        }
        *slot = next.clone();
    }
    let _ = tx.send(SignalingEvent::Peer(next));
}

fn normalize_base(base_url: &str) -> String {
    if base_url.ends_with('/') {
        base_url.to_owned()
    } else {
        format!("{base_url}/")
    }
}

/// 从失败的应答里取一句可读原因（服务端给 `{ error }`），形如 `（...）`。
async fn read_error_detail(res: reqwest::Response) -> String {
    match res.json::<Value>().await {
        Ok(body) => match body.get("error").and_then(|e| e.as_str()) {
            Some(error) if !error.is_empty() => format!("（{error}）"),
            _ => String::new(),
        },
        Err(_) => String::new(),
    }
}

/// 批量查房间在线状态（**不加入房间**、不占 guest 位）。
///
/// 失败返回空数组而不是 Err：在线状态只是提示，信令不可用时应退化为「未知」，
/// 而不是把调用方整个打挂（TS 侧同口径）。
///
/// `M3`（会话列表的「电脑在线」列）会调它，M1 还没有调用点。
#[allow(dead_code)]
pub async fn fetch_room_status(base_url: &str, rooms: &[String]) -> Vec<Value> {
    if rooms.is_empty() {
        return Vec::new();
    }
    let client = reqwest::Client::new();
    let res = client
        .post(format!("{}status", normalize_base(base_url)))
        .json(&json!({ "rooms": rooms }))
        .send()
        .await;
    let Ok(res) = res else { return Vec::new() };
    if !res.status().is_success() {
        return Vec::new();
    }
    match res.json::<Value>().await {
        Ok(body) => body
            .get("rooms")
            .and_then(|r| r.as_array())
            .cloned()
            .unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}
