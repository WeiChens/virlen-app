//! 脚本可用的**原生接口**（Rust 实现，注入到每次求值的 QuickJS 上下文）。
//!
//! 插件不只是「拿一份 JSON 改两个字段」：真实需求里常见的是「给请求算个签名」「把 Base64 解开」
//! 「把词典放同目录的 txt 里按需读」「查一下内网网关」。这些都是 JS 里写不动或不该自己写的，
//! 于是由 Rust 提供，脚本侧只看到一层薄薄的 `virlen.*` / `console.*` / `fetch`。
//!
//! ## 能力边界（这是本文件存在的全部理由）
//!
//! | 接口 | 能力 | 为什么给 |
//! |---|---|---|
//! | `console.log/info/warn/error/debug` | 只写**内存日志缓冲** | 插件出错时必须能自证「它走到哪一步了」，否则用户只能靠猜 |
//! | `virlen.hash(text, algo)` | sha256 / sha512 | 签名 / 去重键，纯函数 |
//! | `virlen.base64.encode/decode` | UTF-8 文本 | Basic 鉴权头、编码过的载荷 |
//! | `virlen.uuid()` / `virlen.now()` / `virlen.timestampMs()` | 随机 id / RFC3339 / 毫秒 | 请求幂等键、时间戳 |
//! | `fetch(url, init)` | **阻塞** HTTP，受 timeoutMs 约束 | 按会话换临时 token、查内网网关 |
//! | `virlen.readText(path)` | 只读 `<data_dir>/hooks/` **里面**的文本 | 把屏蔽词 / 词典放成同目录的 txt，别塞进脚本 |
//!
//! ⚠️ **没有**：任意路径读写、环境变量、进程、模块加载、定时器、`setTimeout`、DOM。
//!    少一个能力就少一条「脚本被投毒后能干什么」的路径；要加，先写清它不能被用来干什么。
//!
//! ⚠️ **`fetch` 是同步的**（返回一个已经 resolve 的 Promise）：插件求值整体是同步的，
//!    `spawn_blocking` 线程里没有 reactor 可用。真实 HTTP 在**独立线程**里跑（见 [`http_request`]），
//!    因为 `reqwest::blocking` 自己会起一个 tokio runtime，直接在 tokio 的 blocking 线程上
//!    `block_on` 另一个 runtime 会 panic。
//!
//! ⚠️ `readText` 的根是**插件目录**，不是数据目录：脚本能读到自己旁边那张 `blocklist.txt`，
//!    但读不到 `sessions.db` / `settings.json`，更读不到 `C:\Users\…`。符号链接一律先
//!    `canonicalize` 再判前缀，指向目录外的链接会被拒。

use base64::Engine as _;
use crate::http_url::is_loopback_url;
use rquickjs::{Ctx, Function};
use sha2::{Digest, Sha256, Sha512};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// 单次求值里最多收集多少条日志（脚本在循环里打日志是常见事故）
pub const MAX_LOG_ENTRIES: usize = 200;
/// 单条日志字符上限
pub const MAX_LOG_CHARS: usize = 2000;
/// `readText` 单文件上限（词典 / 词表够用，整本日志不够）
pub const MAX_READ_BYTES: usize = 512 * 1024;
/// `fetch` 响应体上限（插件不需要整份网页）
pub const MAX_FETCH_BYTES: usize = 256 * 1024;

/// 同时在飞的 `fetch` 上限。
///
/// 脚本里一个 `for` 循环能瞬间起几十个线程（每个都跑到 `timeoutMs` 才收），
/// 而插件链本身是串行的 —— 这个闸只是防「一个写坏的脚本把进程线程数打穿」。
const MAX_CONCURRENT_FETCH: usize = 8;

/// 注入原生接口时需要的宿主事实
#[derive(Debug, Clone)]
pub struct HookNativeEnv {
    /// 插件目录（`<data_dir>/hooks/`）：`readText` 的根，也是唯一允许读的地方
    pub hooks_dir: PathBuf,
}

/// 一条脚本日志（`level` 只有 log / info / warn / error / debug）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookLog {
    pub level: String,
    pub text: String,
}

impl HookLog {
    /// 回显用的一行文本（`[warn] 命中屏蔽词`）
    pub fn line(&self) -> String {
        format!("[{}] {}", self.level, self.text)
    }
}

/// 日志缓冲（Rust 侧持有，求值结束后由 `call_hook` 取走）
pub type LogSink = Arc<Mutex<Vec<HookLog>>>;

pub fn new_log_sink() -> LogSink {
    Arc::new(Mutex::new(Vec::new()))
}

/// 取走日志（求值结束后调用；锁毒掉也不影响调用方 —— 日志不值得让插件调用失败）
pub fn take_logs(sink: &LogSink) -> Vec<HookLog> {
    match sink.lock() {
        Ok(mut guard) => std::mem::take(&mut *guard),
        Err(poisoned) => {
            let mut guard = poisoned.into_inner();
            std::mem::take(&mut *guard)
        }
    }
}

/// 把宿主函数装进全局（**脚本 eval 之前**调用一次）。
///
/// `timeout` 是本次求值的预算，`fetch` 的 HTTP 超时从它取 —— 不能让一次网络请求比插件
/// 自己的 `timeoutMs` 还长，否则用户看到的「插件超时」会出现在请求已经发出去之后。
///
/// 装的是 `__virlen*` 这几个**带前缀的内部名**，对外的 `console` / `virlen` / `fetch`
/// 由 [`js_prelude`] 用 JS 包出来：这样「对外 API 长什么样」只有一处（JS 那段可读的代码），
/// Rust 侧只管能力本身。
pub fn install(
    ctx: &Ctx<'_>,
    env: &HookNativeEnv,
    timeout: Duration,
    logs: LogSink,
) -> Result<(), String> {
    let globals = ctx.globals();

    // ── console ──
    {
        let sink = logs.clone();
        let log = Function::new(ctx.clone(), move |level: String, text: String| {
            let mut guard = match sink.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            if guard.len() >= MAX_LOG_ENTRIES {
                return;
            }
            guard.push(HookLog {
                level,
                text: truncate(text, MAX_LOG_CHARS),
            });
        })
        .map_err(|e| format!("注入 console 失败: {e}"))?;
        globals
            .set("__virlenLog", log)
            .map_err(|e| format!("注入 console 失败: {e}"))?;
    }

    // ── virlen.hash ──
    {
        let hash = Function::new(ctx.clone(), |algo: String, text: String| -> String {
            hash_hex(&algo, &text)
        })
        .map_err(|e| format!("注入 virlen.hash 失败: {e}"))?;
        globals
            .set("__virlenHash", hash)
            .map_err(|e| format!("注入 virlen.hash 失败: {e}"))?;
    }

    // ── virlen.base64 ──
    {
        let b64 = Function::new(ctx.clone(), |mode: String, text: String| -> String {
            let payload = match mode.as_str() {
                "encode" => Ok(base64::engine::general_purpose::STANDARD.encode(text.as_bytes())),
                "decode" => match base64::engine::general_purpose::STANDARD.decode(text.as_bytes()) {
                    Ok(bytes) => String::from_utf8(bytes)
                        .map_err(|_| "解码结果不是 UTF-8 文本".to_string()),
                    Err(e) => Err(format!("不是合法的 Base64: {e}")),
                },
                other => Err(format!("未知操作 {other:?}（只支持 encode / decode）")),
            };
            json_result(payload)
        })
        .map_err(|e| format!("注入 virlen.base64 失败: {e}"))?;
        globals
            .set("__virlenBase64", b64)
            .map_err(|e| format!("注入 virlen.base64 失败: {e}"))?;
    }

    // ── virlen.uuid / now / timestampMs ──
    {
        let uuid = Function::new(ctx.clone(), || -> String { uuid::Uuid::new_v4().to_string() })
            .map_err(|e| format!("注入 virlen.uuid 失败: {e}"))?;
        globals
            .set("__virlenUuid", uuid)
            .map_err(|e| format!("注入 virlen.uuid 失败: {e}"))?;

        let now = Function::new(ctx.clone(), || -> String {
            chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
        })
        .map_err(|e| format!("注入 virlen.now 失败: {e}"))?;
        globals
            .set("__virlenNow", now)
            .map_err(|e| format!("注入 virlen.now 失败: {e}"))?;

        let stamp = Function::new(ctx.clone(), || -> f64 {
            chrono::Utc::now().timestamp_millis() as f64
        })
        .map_err(|e| format!("注入 virlen.timestampMs 失败: {e}"))?;
        globals
            .set("__virlenTimestampMs", stamp)
            .map_err(|e| format!("注入 virlen.timestampMs 失败: {e}"))?;
    }

    // ── virlen.readText（只读插件目录）──
    {
        let root = env.hooks_dir.clone();
        let read = Function::new(ctx.clone(), move |relative: String| -> String {
            json_result(read_text_inside(&root, &relative))
        })
        .map_err(|e| format!("注入 virlen.readText 失败: {e}"))?;
        globals
            .set("__virlenReadText", read)
            .map_err(|e| format!("注入 virlen.readText 失败: {e}"))?;
    }

    // ── fetch（阻塞 HTTP）──
    {
        let fetch = Function::new(
            ctx.clone(),
            move |url: String, init_json: String| -> String {
                http_request(&url, &init_json, timeout)
            },
        )
        .map_err(|e| format!("注入 fetch 失败: {e}"))?;
        globals
            .set("__virlenFetch", fetch)
            .map_err(|e| format!("注入 fetch 失败: {e}"))?;
    }

    Ok(())
}

/// 对外 API 的 **JS 那一半**：把 `__virlen*` 包成 `console` / `virlen` / `fetch`。
///
/// 放在 JS 里的好处：签名、默认值、`json()` 这类糖都由一段可读代码定义，Rust 只提供能力。
/// 引用在 IIFE 开头就捕获成局部变量了 —— 脚本后面自己声明一个同名变量也顶不掉它们。
pub fn js_prelude() -> &'static str {
    // ⚠️ 用 r##"…"##：正文里出现 `"#` 会让 r#"…"# 提前截断（编译期不报错，运行时必炸）
    r##"(function () {
  var logFn = __virlenLog, hashFn = __virlenHash, b64Fn = __virlenBase64,
      uuidFn = __virlenUuid, nowFn = __virlenNow, tsFn = __virlenTimestampMs,
      readFn = __virlenReadText, fetchFn = __virlenFetch;

  function text(v) {
    if (typeof v === 'string') return v;
    if (v === undefined) return 'undefined';
    if (v === null) return 'null';
    if (typeof v === 'object') {
      try { return JSON.stringify(v); } catch (e) { return String(v); }
    }
    return String(v);
  }
  function emit(level) {
    return function () {
      var parts = [];
      for (var i = 0; i < arguments.length; i++) parts.push(text(arguments[i]));
      logFn(level, parts.join(' '));
    };
  }
  // 结果协议：Rust 侧一律回 {"ok":true,"text":…} / {"ok":false,"error":…}，
  // 失败在 JS 侧抛出真正的 Error —— 脚本里 try/catch 才拦得住，stack 也是真的。
  function unwrap(raw) {
    var r = JSON.parse(raw);
    if (!r.ok) throw new Error(r.error || '未知错误');
    return r.text;
  }
  function wrapResponse(raw) {
    var res = JSON.parse(raw);
    if (res.error) throw new Error(res.error);
    res.json = function () { return JSON.parse(res.body); };
    return res;
  }
  function doFetch(url, init) {
    return Promise.resolve(wrapResponse(fetchFn(String(url), JSON.stringify(init || {}))));
  }

  globalThis.console = {
    log: emit('log'), info: emit('info'), warn: emit('warn'),
    error: emit('error'), debug: emit('debug')
  };
  globalThis.virlen = {
    hash: function (value, algo) { return hashFn(String(algo || 'sha256'), text(value)); },
    base64: {
      // encode 也走 unwrap：Rust 侧统一回 {"ok":…} 信封，忘了拆会把 JSON 文本当成 Base64 传下去
      encode: function (value) { return unwrap(b64Fn('encode', text(value))); },
      decode: function (value) { return unwrap(b64Fn('decode', text(value))); }
    },
    uuid: function () { return uuidFn(); },
    now: function () { return nowFn(); },
    timestampMs: function () { return tsFn(); },
    // 只读插件目录：`virlen.readText('blocklist.txt')`
    readText: function (path) { return unwrap(readFn(text(path))); },
    fetch: doFetch
  };
  globalThis.fetch = function (url, init) { return doFetch(url, init); };
})()"##
}

// ─────────────────────────── 纯函数实现 ───────────────────────────

fn truncate(text: String, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text;
    }
    let kept: String = text.chars().take(limit).collect();
    format!("{kept}…（已截断）")
}

fn json_result(result: Result<String, String>) -> String {
    match result {
        Ok(text) => serde_json::json!({ "ok": true, "text": text }).to_string(),
        Err(error) => serde_json::json!({ "ok": false, "error": error }).to_string(),
    }
}

/// `sha256` / `sha512`（大小写与 `sha-256` 写法都认）
fn hash_hex(algo: &str, text: &str) -> String {
    let normalized = algo.trim().to_ascii_lowercase().replace('-', "");
    match normalized.as_str() {
        "sha512" => hex::encode(Sha512::digest(text.as_bytes())),
        // 默认 sha256：签名 / 去重键的默认选择，写错算法名也宁可给它一个确定结果
        _ => hex::encode(Sha256::digest(text.as_bytes())),
    }
}

/// 读**插件目录内**的文本文件。
///
/// 三道闸：相对路径（拒绝对路径 / 盘符 / `..`）→ `canonicalize`（解掉符号链接）→ 前缀校验。
/// 只判第一道是不够的：`hooks/link.txt` 指向 `../../sessions.db` 时字符串里一个 `..` 都没有。
fn read_text_inside(root: &Path, relative: &str) -> Result<String, String> {
    let requested = relative.trim();
    if requested.is_empty() {
        return Err("路径为空".to_string());
    }
    let candidate = Path::new(requested);
    if candidate.is_absolute()
        || candidate
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::Prefix(_)))
    {
        return Err(format!(
            "只能读插件目录内的相对路径（收到 {requested:?}）"
        ));
    }
    let root = root
        .canonicalize()
        .map_err(|e| format!("插件目录不可用: {e}"))?;
    let full = root.join(candidate);
    let resolved = full
        .canonicalize()
        .map_err(|e| format!("读不到 {}: {e}", full.display()))?;
    if !resolved.starts_with(&root) {
        return Err("只能读插件目录内的文件".to_string());
    }
    let meta = std::fs::metadata(&resolved).map_err(|e| format!("读不到 {}: {e}", resolved.display()))?;
    if !meta.is_file() {
        return Err(format!("{} 不是文件", requested));
    }
    if meta.len() as usize > MAX_READ_BYTES {
        return Err(format!(
            "文件 {} 字节，超过上限 {} 字节（词典该精简，整本日志不该由插件读）",
            meta.len(),
            MAX_READ_BYTES
        ));
    }
    std::fs::read_to_string(&resolved).map_err(|e| format!("读取 {} 失败: {e}", resolved.display()))
}

/// `fetch` 的请求体子集（只认 method / headers / body；其它字段忽略）
#[derive(Debug, Default, serde::Deserialize)]
struct FetchInit {
    #[serde(default)]
    method: Option<String>,
    #[serde(default)]
    headers: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    body: Option<String>,
}

/// 执行一次阻塞 HTTP 请求，返回 JSON（**永不抛** —— 失败也走 `{ok:false,error}`）。
///
/// 请求在**独立线程**里发：`reqwest::blocking` 会自己建一个 tokio runtime，而插件求值已经在
/// tokio 的 `spawn_blocking` 线程上，再 `block_on` 一个 runtime 会 panic。
/// 顺带得到一个好处：`recv_timeout` 成了硬性的墙钟上限，TLS 卡住也不会把插件拖死。
fn http_request(url: &str, init_json: &str, timeout: Duration) -> String {
    let init: FetchInit = serde_json::from_str(init_json).unwrap_or_default();
    if !is_http_url(url) {
        return fetch_error(format!(
            "只支持 http / https（收到 {url:?}）；插件脚本不能读 file:// 这类本地资源"
        ));
    }
    // 并发闸：拿不到槽位就如实报错（比让线程数无声涨到几十条好排查）
    let Some(_slot) = FetchSlot::acquire() else {
        return fetch_error(format!(
            "同时在飞的请求太多（最多 {MAX_CONCURRENT_FETCH} 个）：不要在循环里发请求"
        ));
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let owned_url = url.to_string();
    std::thread::spawn(move || {
        let payload = fetch_inner(&owned_url, &init, timeout);
        // 接收端可能已经超时走人，发送失败不是错误
        let _ = tx.send(payload);
    });
    match rx.recv_timeout(timeout + Duration::from_millis(500)) {
        Ok(payload) => payload,
        Err(_) => fetch_error("请求超时（上限由插件的 timeoutMs 决定）".to_string()),
    }
}

fn is_http_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// 一个并发名额（`Drop` 时归还；提前 return 的路径也不会漏）
struct FetchSlot;

/// 当前在飞的 `fetch` 数
static FETCH_IN_FLIGHT: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

impl FetchSlot {
    fn acquire() -> Option<Self> {
        use std::sync::atomic::Ordering;
        let previous = FETCH_IN_FLIGHT.fetch_add(1, Ordering::SeqCst);
        if previous >= MAX_CONCURRENT_FETCH {
            FETCH_IN_FLIGHT.fetch_sub(1, Ordering::SeqCst);
            return None;
        }
        Some(Self)
    }
}

impl Drop for FetchSlot {
    fn drop(&mut self) {
        FETCH_IN_FLIGHT.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

fn fetch_inner(url: &str, init: &FetchInit, timeout: Duration) -> String {
    let mut builder = reqwest::blocking::Client::builder()
        .timeout(timeout)
        // 不跟随跨协议跳转太多：3 次足够，绕圈只会浪费预算
        .redirect(reqwest::redirect::Policy::limited(3));
    // ⚠️ 本机地址一律直连：不这么做时系统代理会把 `127.0.0.1` 的请求也接走
    //（实测：开了系统代理的机器上回 502），而插件 `fetch` 的典型用途就是访问本地服务。
    if is_loopback_url(url) {
        builder = builder.no_proxy();
    }
    let client = match builder.build() {
        Ok(client) => client,
        Err(e) => return fetch_error(format!("HTTP 客户端创建失败: {e}")),
    };
    let method = match init.method.as_deref().unwrap_or("GET").to_uppercase().as_str() {
        "GET" => reqwest::Method::GET,
        "POST" => reqwest::Method::POST,
        "PUT" => reqwest::Method::PUT,
        "PATCH" => reqwest::Method::PATCH,
        "DELETE" => reqwest::Method::DELETE,
        "HEAD" => reqwest::Method::HEAD,
        other => return fetch_error(format!("不支持的方法 {other:?}（GET/POST/PUT/PATCH/DELETE/HEAD）")),
    };
    let mut request = client.request(method, url);
    for (name, value) in &init.headers {
        request = request.header(name, value);
    }
    if let Some(body) = &init.body {
        request = request.body(body.clone());
    }
    let response = match request.send() {
        Ok(response) => response,
        Err(e) => return fetch_error(format!("请求失败: {e}")),
    };
    let status = response.status();
    let headers: std::collections::BTreeMap<String, String> = response
        .headers()
        .iter()
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|text| (name.as_str().to_string(), text.to_string()))
        })
        .collect();
    let mut buffer = Vec::new();
    // 多读一个字节用来判断「是否被截断」
    if let Err(e) = response.take(MAX_FETCH_BYTES as u64 + 1).read_to_end(&mut buffer) {
        return fetch_error(format!("读取响应失败: {e}"));
    }
    let truncated = buffer.len() > MAX_FETCH_BYTES;
    if truncated {
        buffer.truncate(MAX_FETCH_BYTES);
    }
    let body = String::from_utf8_lossy(&buffer).to_string();
    serde_json::json!({
        "ok": status.is_success(),
        "status": status.as_u16(),
        "headers": headers,
        "body": body,
        "truncated": truncated,
    })
    .to_string()
}

fn fetch_error(message: String) -> String {
    serde_json::json!({ "error": message }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rquickjs::{Context, Runtime};

    fn temp_dir(tag: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("virlen-hooks-native-{tag}-{stamp}"));
        std::fs::create_dir_all(&dir).expect("建临时目录");
        dir
    }

    #[test]
    fn hash_supports_sha256_and_sha512() {
        // 已知答案（`echo -n abc | sha256sum`），不该只有实现自己认为对
        assert_eq!(
            hash_hex("sha256", "abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(hash_hex("SHA-512", "abc").len(), 128, "sha512 是 128 个十六进制字符");
        // 认不出的算法退回 sha256（写错算法名不该变成「静默无输出」）
        assert_eq!(hash_hex("md5", "abc"), hash_hex("sha256", "abc"));
    }

    #[test]
    fn read_text_stays_inside_the_hooks_dir() {
        let dir = temp_dir("read");
        std::fs::write(dir.join("blocklist.txt"), "bad\nworse\n").unwrap();
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub").join("list.txt"), "内层").unwrap();

        assert_eq!(read_text_inside(&dir, "blocklist.txt").unwrap(), "bad\nworse\n");
        assert_eq!(read_text_inside(&dir, "sub/list.txt").unwrap(), "内层");

        // 目录外一律拒绝（三种写法都要拦住：相对、绝对、盘符）
        for bad in ["../secret.txt", "..", "/etc/passwd", "C:/Windows/win.ini", ""] {
            assert!(
                read_text_inside(&dir, bad).is_err(),
                "应拒绝越界路径 {bad:?}"
            );
        }
        assert!(read_text_inside(&dir, "nope.txt").is_err(), "不存在的文件要报错");
        assert!(read_text_inside(&dir, "sub").is_err(), "目录不是文件");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn read_text_rejects_symlink_escape() {
        let dir = temp_dir("link");
        let outside = temp_dir("link-outside");
        std::fs::write(outside.join("secret.txt"), "机密").unwrap();
        std::os::unix::fs::symlink(outside.join("secret.txt"), dir.join("link.txt")).unwrap();
        assert!(
            read_text_inside(&dir, "link.txt").is_err(),
            "符号链接指到目录外必须拒绝"
        );
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[test]
    fn oversized_file_is_rejected() {
        let dir = temp_dir("big");
        std::fs::write(dir.join("big.txt"), "x".repeat(MAX_READ_BYTES + 1)).unwrap();
        let err = read_text_inside(&dir, "big.txt").expect_err("超限必须拒绝");
        assert!(err.contains("超过上限"), "文案要说明原因: {err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn non_http_urls_are_refused_before_any_request() {
        for bad in ["file:///C:/Windows/win.ini", "ftp://x/y", "javascript:alert(1)"] {
            let raw = http_request(bad, "{}", Duration::from_millis(50));
            assert!(raw.contains("只支持 http / https"), "应拒绝 {bad}: {raw}");
        }
    }

    /// 用一次性 TCP 服务器验证真实的阻塞 HTTP 路径（含状态码 / 头 / 体 / 超时线程模型）
    #[test]
    fn fetch_reads_a_real_response() {
        let (url, handle) = serve_once(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 12\r\nConnection: close\r\n\r\n{\"ok\":true}\n",
        );
        let raw = http_request(&url, "{}", Duration::from_secs(5));
        let value: serde_json::Value = serde_json::from_str(&raw).expect("必须是 JSON");
        assert_eq!(value["status"], 200);
        assert_eq!(value["ok"], true);
        assert_eq!(value["body"], "{\"ok\":true}\n");
        assert_eq!(value["headers"]["content-type"], "application/json");
        let _ = handle.join();
    }

    /// socket 连上了但一个字节都不回 → 必须按超时返回，而不是把插件拖到进程结束
    #[test]
    fn fetch_times_out_without_hanging_the_plugin() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("绑定端口");
        let port = listener.local_addr().unwrap().port();
        // 只 accept，不写响应
        std::thread::spawn(move || {
            if let Ok((_stream, _)) = listener.accept() {
                std::thread::sleep(Duration::from_secs(3));
            }
        });
        let began = std::time::Instant::now();
        let raw = http_request(
            &format!("http://127.0.0.1:{port}/"),
            "{}",
            Duration::from_millis(120),
        );
        let elapsed = began.elapsed();
        assert!(raw.contains("请求超时") || raw.contains("请求失败"), "实际: {raw}");
        assert!(elapsed < Duration::from_secs(3), "必须在预算内返回，实际 {elapsed:?}");
    }

    /// 🔒 **回归**：本机地址必须直连。
    ///
    /// 曾经的写法不带 `no_proxy()`，而 `reqwest` 默认读系统代理（Windows 注册表）——
    /// 在开了代理的机器上，连 `http://127.0.0.1:<port>` 的请求都会被代理接走（实测回 502），
    /// 而本地网关 / 调试服务正是插件 `fetch` 的主要用途。
    ///
    /// 判定口径本身在 `crate::http_url` 的单测里钉住；这里只确认本文件用的是它。
    #[test]
    fn loopback_urls_are_treated_as_local() {
        assert!(is_loopback_url("http://127.0.0.1:8080/x"));
        assert!(!is_loopback_url("https://api.example.com/"));
    }

    /// 起一个只服务一次的 HTTP 服务器，返回 URL 与线程句柄
    fn serve_once(response: &'static str) -> (String, std::thread::JoinHandle<()>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("绑定端口");
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                let _ = std::io::Write::write_all(&mut stream, response.as_bytes());
                let _ = std::io::Write::flush(&mut stream);
            }
        });
        (format!("http://127.0.0.1:{port}/probe"), handle)
    }

    /// 端到端：在真 QuickJS 里跑 JS 侧包装（console / virlen / fetch 的对外形状）
    #[test]
    fn js_surface_behaves_as_documented() {
        let dir = temp_dir("surface");
        std::fs::write(dir.join("words.txt"), "密码").unwrap();
        let rt = Runtime::new().expect("runtime");
        let ctx = Context::full(&rt).expect("ctx");
        let logs = new_log_sink();
        let env = HookNativeEnv {
            hooks_dir: dir.clone(),
        };
        ctx.with(|c| {
            install(&c, &env, Duration::from_millis(50), logs.clone()).expect("注入原生接口");
            let source = format!(
                "{}\n;(function(){{ console.warn('注意', {{a: 1}});\n\
                 return JSON.stringify({{\n\
                   hash: virlen.hash('abc').slice(0, 8),\n\
                   b64: virlen.base64.encode('你好'),\n\
                   back: virlen.base64.decode(virlen.base64.encode('你好')),\n\
                   uuidLen: virlen.uuid().length,\n\
                   nowHasT: virlen.now().indexOf('T') > 0,\n\
                   stamp: typeof virlen.timestampMs(),\n\
                   words: virlen.readText('words.txt')\n\
                 }}) }})()",
                js_prelude()
            );
            let out: String = match c.eval(source) {
                Ok(text) => text,
                Err(e) => {
                    let caught = c.catch();
                    panic!("求值失败: {e:?} / caught={caught:?}");
                }
            };
            let value: serde_json::Value = serde_json::from_str(&out).expect("JSON");
            assert_eq!(value["hash"], "ba7816bf");
            assert_eq!(value["back"], "你好");
            assert_eq!(value["uuidLen"], 36);
            assert_eq!(value["nowHasT"], true);
            assert_eq!(value["stamp"], "number");
            assert_eq!(value["words"], "密码");
        });
        let logs = take_logs(&logs);
        assert_eq!(logs.len(), 1, "一条 console.warn 应进缓冲: {logs:?}");
        assert_eq!(logs[0].level, "warn");
        assert_eq!(logs[0].text, "注意 {\"a\":1}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `readText` 越界与 `base64.decode` 失败都要变成**可 catch 的 Error**，
    /// 而不是把整次求值炸成一句 rquickjs 的 `Exception generated by QuickJS`
    #[test]
    fn failures_throw_real_errors() {
        let dir = temp_dir("throw");
        let rt = Runtime::new().expect("runtime");
        let ctx = Context::full(&rt).expect("ctx");
        let env = HookNativeEnv {
            hooks_dir: dir.clone(),
        };
        ctx.with(|c| {
            install(&c, &env, Duration::from_millis(50), new_log_sink()).expect("注入原生接口");
            let source = format!(
                "{}\n;(function(){{ var out = [];\n\
                 try {{ virlen.readText('../escape.txt') }} catch (e) {{ out.push('read:' + (e instanceof Error)) }}\n\
                 try {{ virlen.base64.decode('***') }} catch (e) {{ out.push('b64:' + (e instanceof Error)) }}\n\
                 return out.join(',') }})()",
                js_prelude()
            );
            let out: String = c.eval(source).expect("求值");
            assert_eq!(out, "read:true,b64:true", "两类失败都该是 Error 实例");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }
}
