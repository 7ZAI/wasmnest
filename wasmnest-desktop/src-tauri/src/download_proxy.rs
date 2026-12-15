//! 宿主下载代理解析（浏览器组件分发等出站下载共用）
//!
//! 取值顺序：标准代理环境变量（`HTTPS_PROXY` / `https_proxy` / `ALL_PROXY` /
//! `all_proxy`）> Linux 桌面（GNOME）系统代理。空串视为未设置。
//!
//! 这里只解析「用哪个代理」，不建立连接；调用方（`browser_runtime` 的下载客户端）
//! 自行把结果交给 `reqwest::Proxy`。系统代理读取只在 Linux 上生效，其他平台返回 None。

#[cfg(target_os = "linux")]
fn gsettings_get(schema_key: &str) -> Option<String> {
    let (schema, key) = schema_key.split_once(' ')?;
    let output = std::process::Command::new("gsettings")
        .args(["get", schema, key])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let value = String::from_utf8(output.stdout).ok()?;
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    Some(value.to_string())
}

#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn unquote(value: String) -> String {
    value.trim().trim_matches('\'').trim_matches('"').trim().to_string()
}

fn proxy_from_env(get: impl Fn(&str) -> Option<String>) -> Option<String> {
    ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"]
        .into_iter()
        .filter_map(get)
        .map(|value| value.trim().to_string())
        .find(|value| !value.is_empty())
}

#[cfg(any(target_os = "linux", test))]
fn gnome_proxy_from(get: impl Fn(&str) -> Option<String>) -> Option<String> {
    let mode = get("org.gnome.system.proxy mode").map(unquote)?;
    if mode != "manual" {
        return None;
    }
    let endpoint = |scheme: &str| -> Option<(String, Option<String>)> {
        let host = unquote(get(&format!("org.gnome.system.proxy.{scheme} host"))?);
        if host.is_empty() {
            return None;
        }
        let port = get(&format!("org.gnome.system.proxy.{scheme} port"))
            .map(unquote)
            .filter(|port| !port.is_empty() && port != "0");
        Some((host, port))
    };
    let (host, port) = endpoint("https").or_else(|| endpoint("http"))?;
    Some(match port {
        Some(port) => format!("http://{host}:{port}"),
        None => format!("http://{host}"),
    })
}

/// 解析出站下载代理：环境变量优先，Linux 桌面回落到 GNOME 系统代理。
pub(crate) fn resolve() -> Option<String> {
    if let Some(proxy) = proxy_from_env(|key| std::env::var(key).ok()) {
        return Some(proxy);
    }
    #[cfg(target_os = "linux")]
    {
        gnome_proxy_from(gsettings_get)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_env_skips_blank_and_prefers_explicit() {
        let get = |key: &str| match key {
            "HTTPS_PROXY" => Some(" http://127.0.0.1:10811 ".to_string()),
            "ALL_PROXY" => Some("socks5://127.0.0.1:1080".to_string()),
            _ => None,
        };
        assert_eq!(proxy_from_env(get).as_deref(), Some("http://127.0.0.1:10811"));
    }

    #[test]
    fn proxy_env_skips_blank_values() {
        let get = |key: &str| match key {
            "HTTPS_PROXY" => Some("   ".to_string()),
            "all_proxy" => Some("socks5://127.0.0.1:1080".to_string()),
            _ => None,
        };
        assert_eq!(proxy_from_env(get).as_deref(), Some("socks5://127.0.0.1:1080"));
    }

    #[test]
    fn gnome_proxy_requires_manual_mode() {
        let get = |key: &str| match key {
            "org.gnome.system.proxy mode" => Some("'none'".to_string()),
            _ => Some("'127.0.0.1'".to_string()),
        };
        assert_eq!(gnome_proxy_from(get), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn gnome_proxy_falls_back_to_http_host() {
        let get = |key: &str| match key {
            "org.gnome.system.proxy mode" => Some("'manual'".to_string()),
            "org.gnome.system.proxy.https host" => Some("''".to_string()),
            "org.gnome.system.proxy.http host" => Some("'127.0.0.1'".to_string()),
            "org.gnome.system.proxy.http port" => Some("10811".to_string()),
            _ => None,
        };
        assert_eq!(gnome_proxy_from(get).as_deref(), Some("http://127.0.0.1:10811"));
    }
}
