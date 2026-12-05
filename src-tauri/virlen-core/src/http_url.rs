//! 出网 URL 的小工具（目前只有一条规则：**本机地址判定**）。
//!
//! 为什么单独一个模块：`reqwest` 默认读系统代理（Windows 注册表），而代理会把
//! `127.0.0.1` 的请求也接走 —— 实测开了系统代理（如 `127.0.0.1:9674`）的机器上，
//! 对本地服务发起的请求会回 **502**，而浏览器默认就是绕过 localhost 的。
//!
//! 受影响的是两条**本该只谈本机**的路径：
//! - `hooks::native::fetch`（插件查本地网关 / 调试服务）；
//! - `mcp::transport::http`（本地 MCP server 基本都挂在 `localhost:<port>`）。
//!
//! ⚠️ 判定必须**只有这一份实现**：两侧各写一遍，就会出现「插件能连本地、MCP 连不上」
//!    这种按代码路径不同而不同的故障。

/// 指向本机吗（`127.0.0.0/8` / `::1` / `localhost`）—— 与浏览器默认「绕过代理」的口径一致。
///
/// 不把私网段（`192.168.*` / `10.*`）算进来：那属于「用户可能确实要走代理」的范围，
/// 判错会让企业网络里的请求直接打不通。URL 解析失败一律 `false`（交给真实请求去报错）。
pub fn is_loopback_url(url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    // `host_str()` 对 IPv6 带方括号（`[::1]`），统一剥掉再比
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost") || host == "::1" || host.starts_with("127.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_detection_matches_browser_rules() {
        for local in [
            "http://127.0.0.1:8080/x",
            "https://127.1.2.3/",
            "http://localhost/",
            "http://LOCALHOST:11434/api",
            "http://[::1]:3000/",
        ] {
            assert!(is_loopback_url(local), "应判为本机: {local}");
        }
        for remote in [
            "https://api.example.com/",
            "http://192.168.1.10/",
            "http://10.0.0.1:8360/",
            "not a url",
        ] {
            assert!(!is_loopback_url(remote), "不应判为本机: {remote}");
        }
    }
}
