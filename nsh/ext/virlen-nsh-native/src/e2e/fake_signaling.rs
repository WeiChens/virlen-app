//! 本地假信令服务（**只用于测试**）：按 `virlen-remote/src/transport/signaling.ts`
//! 的端点契约实现 join / events(SSE) / signal / status / ice。
//!
//! 为什么需要它：M1 的真实风险不是 webrtc 协商（`peer_loopback` 已覆盖），而是
//! 「`signaling.rs` 只对着 TS 源码写、从没连过任何服务端」。这一份服务端按
//! **TS 客户端的契约**实现（字段名、事件类型、kicked 时序），于是 guest 侧能跑通一次
//! 真实的 join → offer/answer → DataChannel 往返。剩下未覆盖的只有真服务自己的细节
//! （id 形状、鉴权、房间上限），这些只能在真机上验。
//!
//! 实现选择：`std::net::TcpListener` + 每连接一个线程（阻塞 IO）。测试要的是
//! 「行为对」，不是并发量；引 axum/hyper 会给这个 crate 加一串与产品无关的依赖。
//!
//! 端点（与 TS 侧逐一对应，见 signaling.rs 文件头）：
//!   POST join   { room, role, deviceKey?, clientName? } → { id, room, role, hostOnline, peers }
//!   GET  events ?room&id → SSE（chunked）：peers / peer-joined / peer-left / signal / kicked
//!   POST signal { room, from, to, data } → 转给 to
//!   POST status { rooms } → { rooms: [{ room, hostOnline, guestOnline }] }
//!   GET  ice    → { iceServers: [...] }（现行形状，见 `protocol` 与 `ice.ts`）

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

pub struct FakeSignaling {
    base: String,
    state: Arc<Mutex<State>>,
    shutdown: Arc<AtomicBool>,
    ice_hits: Arc<Mutex<u32>>,
}

impl FakeSignaling {
    /// 起一个监听 `127.0.0.1:0` 的服务；端口由系统分配（并发跑测试不会撞）。
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("假信令服务无法监听");
        let addr: SocketAddr = listener.local_addr().expect("取不到监听地址");
        listener
            .set_nonblocking(true)
            .expect("无法设置 nonblocking");

        let state = Arc::new(Mutex::new(State::default()));
        let shutdown = Arc::new(AtomicBool::new(false));
        let ice_hits = Arc::new(Mutex::new(0u32));

        let accept_state = Arc::clone(&state);
        let accept_shutdown = Arc::clone(&shutdown);
        let accept_ice = Arc::clone(&ice_hits);
        std::thread::spawn(move || {
            while !accept_shutdown.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        // ⚠️ Windows 上 accept 返回的 socket 会继承 listener 的 nonblocking 模式，
                        // 不手动改回阻塞就会让 read 立即 WouldBlock —— 表现为「join 时灵时不灵」
                        let _ = stream.set_nonblocking(false);
                        let state = Arc::clone(&accept_state);
                        let shutdown = Arc::clone(&accept_shutdown);
                        let ice = Arc::clone(&accept_ice);
                        std::thread::spawn(move || {
                            let _ = handle_conn(stream, state, shutdown, ice);
                        });
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            base: format!("http://{addr}/"),
            state,
            shutdown,
            ice_hits,
        }
    }

    /// 信令基址，末尾带斜杠（与 `normalizeBase` 同口径）。
    pub fn base_url(&self) -> &str {
        &self.base
    }

    /// 某个房间里是否有 host（`POST /status` 的 `hostOnline` 同口径）。
    pub fn host_online(&self, room: &str) -> bool {
        let state = self.state.lock().unwrap();
        state
            .rooms
            .get(room)
            .map(|r| r.clients.iter().any(|c| c.role == "host"))
            .unwrap_or(false)
    }

    /// `/ice` 被请求过几次（用来确认 guest 真的去取了配置，而不是走了降级）。
    pub fn ice_hits(&self) -> u32 {
        *self.ice_hits.lock().unwrap()
    }
}

impl Drop for FakeSignaling {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
    }
}

/* ------------------------------ 服务端状态 ------------------------------ */

#[derive(Default)]
struct State {
    rooms: HashMap<String, Room>,
    next_id: u64,
}

#[derive(Default)]
struct Room {
    /// 最多两个（一个 host、一个 guest）；用 Vec 而不是两个字段，是为了「顶号」
    /// 与「遍历通知」用同一套代码，不会漏掉某一边。
    clients: Vec<Client>,
}

struct Client {
    id: String,
    role: String,
    /// 事件出口。join 时就把 channel 建好 —— 从 join 应答返回到客户端发出第一条
    /// `GET /events` 之间有个窗口，事件先缓冲在 channel 里，不会丢。
    tx: Sender<Value>,
    rx: Option<Receiver<Value>>,
}

impl Room {
    fn index_of_role(&self, role: &str) -> Option<usize> {
        self.clients.iter().position(|c| c.role == role)
    }

    fn peers(&self) -> Vec<Value> {
        self.clients
            .iter()
            .map(|c| json!({ "id": c.id, "role": c.role }))
            .collect()
    }

    fn has_role(&self, role: &str) -> bool {
        self.index_of_role(role).is_some()
    }
}

/* ------------------------------ HTTP 层 ------------------------------ */

struct Request {
    method: String,
    path: String,
    query: HashMap<String, String>,
    body: Vec<u8>,
}

impl Request {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

fn handle_conn(
    stream: TcpStream,
    state: Arc<Mutex<State>>,
    shutdown: Arc<AtomicBool>,
    ice_hits: Arc<Mutex<u32>>,
) -> std::io::Result<()> {
    let req = match read_request(&stream) {
        Ok(req) => req,
        // 客户端探测 / 半开连接：静默丢掉
        Err(_) => return Ok(()),
    };

    match (req.method.as_str(), req.path.as_str()) {
        ("POST", "/join") => {
            let body = handle_join(&state, &req.json());
            respond_json(&stream, 200, &body)
        }
        ("POST", "/signal") => {
            handle_signal(&state, &req.json());
            respond_json(&stream, 200, &json!({ "ok": true }))
        }
        ("POST", "/status") => {
            let body = handle_status(&state, &req.json());
            respond_json(&stream, 200, &body)
        }
        ("GET", "/ice") => {
            *ice_hits.lock().unwrap() += 1;
            // 现行形状是 `{ iceServers: [...] }`（见 ice.ts 的 fetchIceServers）；
            // 裸数组是更早的部署。两者客户端都要认。
            respond_json(
                &stream,
                200,
                &json!({ "iceServers": [{ "urls": "stun:127.0.0.1:3478" }] }),
            )
        }
        ("GET", "/events") => {
            let room = req.query.get("room").cloned().unwrap_or_default();
            let id = req.query.get("id").cloned().unwrap_or_default();
            let rx = {
                let mut st = state.lock().unwrap();
                st.rooms
                    .get_mut(&room)
                    .and_then(|r| r.clients.iter_mut().find(|c| c.id == id))
                    .and_then(|c| c.rx.take())
            };
            let Some(rx) = rx else {
                return respond_json(&stream, 404, &json!({ "error": "unknown client" }));
            };
            serve_events(&stream, rx, Arc::clone(&state), room, id, shutdown)
        }
        _ => respond_json(&stream, 404, &json!({ "error": "not found" })),
    }
}

fn read_request(stream: &TcpStream) -> std::io::Result<Request> {
    // `&TcpStream` 同时实现 Read/Write，用 BufReader 包一层不会夺走写能力
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Err(std::io::ErrorKind::UnexpectedEof.into());
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_owned();
    let target = parts.next().unwrap_or("/").to_owned();
    let (path, raw_query) = match target.split_once('?') {
        Some((path, query)) => (path.to_owned(), query.to_owned()),
        None => (target, String::new()),
    };

    let mut content_length = 0usize;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header)? == 0 {
            break;
        }
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                content_length = value.trim().parse().unwrap_or(0);
            }
        }
    }

    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body)?;
    }

    Ok(Request {
        method,
        path,
        query: parse_query(&raw_query),
        body,
    })
}

/// `application/x-www-form-urlencoded` 的百分号解码。
///
/// 必须做：`room` 是 `virlen:dk-…`，客户端用 `encodeURIComponent` 把 `:` 编成 `%3A`；
/// 不解码就变成另一个房间名，服务端会答「没有 host」。
fn parse_query(raw: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for pair in raw.split('&').filter(|p| !p.is_empty()) {
        let (key, value) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        out.insert(percent_decode(key), percent_decode(value));
    }
    out
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
                match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    Some(byte) => {
                        out.push(byte);
                        i += 3;
                    }
                    None => {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn respond_json(stream: &TcpStream, status: u16, body: &Value) -> std::io::Result<()> {
    let text = serde_json::to_string(body).unwrap_or_else(|_| "{}".to_owned());
    let mut stream = stream;
    write!(
        stream,
        "HTTP/1.1 {status} OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}",
        text.len()
    )?;
    stream.flush()
}

/* ------------------------------ 端点实现 ------------------------------ */

fn handle_join(state: &Mutex<State>, body: &Value) -> Value {
    let room_name = body
        .get("room")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let role = body
        .get("role")
        .and_then(Value::as_str)
        .unwrap_or("guest")
        .to_owned();

    let mut st = state.lock().unwrap();
    let id = format!("{}-{}", if role == "host" { "h" } else { "g" }, st.next_id);
    st.next_id += 1;

    let (tx, rx) = channel::<Value>();
    let client = Client {
        id: id.clone(),
        role: role.clone(),
        tx: tx.clone(),
        rx: Some(rx),
    };

    let room = st.rooms.entry(room_name.clone()).or_default();

    // 同角色旧连接 = 被顶号（服务器 M6 起强制：一个房间最多一个 host、一个 guest）
    let displaced = room.index_of_role(&role).map(|i| room.clients.remove(i));
    if let Some(old) = &displaced {
        for other in &room.clients {
            let _ = other.tx.send(json!({ "type": "peer-left", "id": old.id }));
        }
    }

    // 新客户端的 peers 快照（此刻房间里已有的人，不含自己）
    let peers = room.peers();
    let _ = tx.send(json!({ "type": "peers", "peers": peers.clone() }));

    // 已在座的人收到 peer-joined
    for other in &room.clients {
        let _ = other.tx.send(json!({
            "type": "peer-joined",
            "peer": { "id": id, "role": role },
        }));
    }

    room.clients.push(client);
    let host_online = room.has_role("host");
    let guest_online = room.has_role("guest");

    // 顶号通知最后发：确保旧连接在「已经被告知离开」之后才收到 kicked
    if let Some(old) = displaced {
        let reason = if role == "host" { "takeover" } else { "replaced" };
        let _ = old
            .tx
            .send(json!({ "type": "kicked", "reason": reason }));
    }

    json!({
        "id": id,
        "room": room_name,
        "role": role,
        "ip": "127.0.0.1",
        "hostOnline": host_online,
        "guestOnline": guest_online,
        "peers": peers,
    })
}

fn handle_signal(state: &Mutex<State>, body: &Value) {
    let room_name = body.get("room").and_then(Value::as_str).unwrap_or("");
    let from = body.get("from").and_then(Value::as_str).unwrap_or("");
    let to = body.get("to").and_then(Value::as_str).unwrap_or("");
    let data = body.get("data").cloned().unwrap_or(Value::Null);

    let st = state.lock().unwrap();
    let Some(room) = st.rooms.get(room_name) else {
        return;
    };
    // 只转给房间内的目标（真服务同样会校验 from 属于该房间）
    let Some(target) = room.clients.iter().find(|c| c.id == to) else {
        return;
    };
    let _ = target
        .tx
        .send(json!({ "type": "signal", "from": from, "data": data }));
}

fn handle_status(state: &Mutex<State>, body: &Value) -> Value {
    let rooms: Vec<String> = body
        .get("rooms")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let st = state.lock().unwrap();
    let rows: Vec<Value> = rooms
        .iter()
        .map(|name| match st.rooms.get(name) {
            Some(room) => json!({
                "room": name,
                "hostOnline": room.has_role("host"),
                "guestOnline": room.has_role("guest"),
            }),
            None => json!({ "room": name, "hostOnline": false, "guestOnline": false }),
        })
        .collect();
    json!({ "rooms": rows })
}

/// SSE：`Transfer-Encoding: chunked` 是必须的 —— HTTP/1.1 下没有 `content-length`
/// 的响应默认按 chunked 解析，不写 chunk 头第一帧就会被当成不完整。
fn serve_events(
    stream: &TcpStream,
    rx: Receiver<Value>,
    state: Arc<Mutex<State>>,
    room: String,
    id: String,
    shutdown: Arc<AtomicBool>,
) -> std::io::Result<()> {
    let mut stream = stream;
    write!(
        stream,
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-cache\r\ntransfer-encoding: chunked\r\n\r\n"
    )?;
    stream.flush()?;

    let result = loop {
        if shutdown.load(Ordering::Relaxed) {
            break Ok(());
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(event) => {
                let payload = format!("data: {}\n\n", event);
                if let Err(err) = write_chunk(&mut stream, &payload) {
                    break Err(err);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            // join 之后 channel 还活着；走到这里说明服务端已销毁房间
            Err(RecvTimeoutError::Disconnected) => break Ok(()),
        }
    };

    // 断开即离场：让房间里剩下的人收到 peer-left（真服务同口径）。
    //
    // ⚠️ 只在该连接**仍在房间里**时才广播：被顶号时 join 已经把旧连接移出去了，
    // 而它的 SSE 稍后才断 —— 不加这个判断就会给 host 多推一条 `peer-left`，
    // 于是 host 拆掉刚为新 guest 建好的 pc，offer 永远发不出去（实测踩过）。
    let mut st = state.lock().unwrap();
    let mut empty = false;
    if let Some(room) = st.rooms.get_mut(&room) {
        let before = room.clients.len();
        room.clients.retain(|c| c.id != id);
        if room.clients.len() != before {
            for other in &room.clients {
                let _ = other.tx.send(json!({ "type": "peer-left", "id": id }));
            }
        }
        empty = room.clients.is_empty();
    }
    if empty {
        st.rooms.remove(&room);
    }
    drop(st);

    let _ = stream.write_all(b"0\r\n\r\n");
    let _ = stream.flush();
    result
}

fn write_chunk(stream: &mut &TcpStream, payload: &str) -> std::io::Result<()> {
    write!(stream, "{:x}\r\n{payload}\r\n", payload.len())?;
    stream.flush()
}
