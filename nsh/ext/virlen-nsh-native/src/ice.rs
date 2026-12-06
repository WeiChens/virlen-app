//! ICE 配置：向信令服务要默认值，并把坏条目筛掉。
//!
//! ⚠️ 唯一源是 `virlen-remote/src/transport/ice.ts` 的 `sanitizeIceServers` /
//! `fetchIceServers`。口径必须一致：两端拿到同一份服务端配置，条目筛选规则不同
//! 就会出现「电脑连得上、手机连不上」这种最难查的问题。
//!
//! 为什么宽容但不猜：一个坏条目会让 `new RTCPeerConnection()` 整个失败（浏览器直接抛错），
//! 而少一个 ICE 服务器只是连通性变差。所以逐条筛，不整体放弃。

use std::time::Duration;

use serde_json::Value;
use webrtc::peer_connection::RTCIceServer;

/// 取默认值的超时。刻意短：它是连接前的前置步骤，卡住就是「用户点连接后干等」。
pub const ICE_FETCH_TIMEOUT_MS: u64 = 3000;

/// 非空字符串（TS 的 `isNonEmptyString`）。
fn non_empty(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| !s.trim().is_empty())
}

/// 把任意 JSON 清洗成合法列表。
///
/// `urls` 必须是字符串或字符串数组（至少一项非空）；`username` / `credential`
/// 只在是非空字符串时保留，其余一律丢弃。
pub fn sanitize(input: &Value) -> Vec<RTCIceServer> {
    let Some(items) = input.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let Some(obj) = item.as_object() else { continue };
        let urls: Vec<String> = match obj.get("urls") {
            Some(Value::Array(list)) => list
                .iter()
                .filter_map(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect(),
            Some(Value::String(s)) if !s.trim().is_empty() => vec![s.trim().to_owned()],
            _ => continue,
        };
        if urls.is_empty() {
            continue;
        }
        out.push(RTCIceServer {
            urls,
            // TS 侧保留原值（不 trim）—— 这里同口径
            username: obj
                .get("username")
                .and_then(non_empty)
                .unwrap_or_default()
                .to_owned(),
            credential: obj
                .get("credential")
                .and_then(non_empty)
                .unwrap_or_default()
                .to_owned(),
            ..Default::default()
        });
    }
    out
}

/// `GET {base}ice` → 列表。
///
/// ⚠️ 应答形状必须与 `ice.ts` 的 `fetchIceServers` 同口径：现行是 `{ iceServers: [...] }`，
/// 裸数组是更早的部署。之前这里只认 `{ servers: [...] }`（一个不存在的形状），结果
/// 是**静默拿到 None** → 降级成「仅本机候选」→ 跨网连不上，而日志里一句错都没有。
pub(crate) fn parse(body: &Value) -> Option<Vec<RTCIceServer>> {
    let list = match body {
        Value::Array(items) => items.clone(),
        other => other
            .get("iceServers")
            // 宽容多一种写法：服务端历史版本发过 `servers`
            .or_else(|| other.get("servers"))?
            .as_array()?
            .clone(),
    };
    Some(sanitize(&Value::Array(list)))
}

/// 取服务端默认 ICE。失败 / 超时 → `None`（上层降级为「仅本机候选」，不阻断连接）。
pub async fn fetch(base_url: &str) -> Option<Vec<RTCIceServer>> {
    let base = if base_url.ends_with('/') {
        base_url.to_owned()
    } else {
        format!("{base_url}/")
    };
    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(ICE_FETCH_TIMEOUT_MS))
        .build()
        .ok()?;
    let res = client.get(format!("{base}ice")).send().await.ok()?;
    if !res.status().is_success() {
        return None;
    }
    let body: Value = res.json().await.ok()?;
    parse(&body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_live_shape() {
        let body = serde_json::json!({ "iceServers": [{ "urls": "stun:stun.example:3478" }] });
        let servers = parse(&body).expect("现行形状必须认得");
        assert_eq!(servers.len(), 1);
        assert_eq!(servers[0].urls, vec!["stun:stun.example:3478".to_owned()]);
    }

    #[test]
    fn accepts_bare_array_and_legacy_key() {
        let bare = serde_json::json!([{ "urls": ["turn:a", "turn:b"], "username": "u" }]);
        assert_eq!(parse(&bare).expect("裸数组").len(), 1);

        let legacy = serde_json::json!({ "servers": [{ "urls": "stun:x" }] });
        assert_eq!(parse(&legacy).expect("历史 key").len(), 1);
    }

    /// 「没问到」与「服务端说没有」必须区分：前者保留旧缓存，后者不能。
    #[test]
    fn distinguishes_unknown_shape_from_empty_config() {
        assert!(parse(&serde_json::json!({})).is_none(), "认不出的形状 = 没问到");
        assert_eq!(
            parse(&serde_json::json!({ "iceServers": [] })).map(|s| s.len()),
            Some(0),
            "明确答了空 = 没有配置"
        );
    }
}
