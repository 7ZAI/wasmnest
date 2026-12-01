//! P0 PoC：受控登录窗口技术验证（仅 debug + Linux，验证后整体删除）
//!
//! 设置 `WASMNEST_LOGIN_SPIKE=<http(s) origin>` 启动宿主，会打开一个独立
//! profile 的可见窗口；每 10 秒读取一次该 origin 的 cookie，日志只打印
//! name@domain 与数量，**绝不打印 value**。窗口关闭后删除临时 profile。
//!
//! 只验证三件事：域名隔离的 data_directory 生效、WebKitGTK CookieManager
//! 能从窗口读到 cookie、平台登录页在内嵌 WebView 中可交互。
//! 正式能力设计见 `docs/design/host-credential-login.md`。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

/// URL 被拒绝时写入日志的安全摘要：只保留 scheme / host 或解析错误与输入长度。
///
/// 原始 URL 可能带一次性 token / 授权码（query）、fragment 或 userinfo，禁止回显。
fn rejected_url_summary(raw: &str) -> String {
    match url::Url::parse(raw) {
        Ok(url) => format!("scheme={} host={}", url.scheme(), url.host_str().unwrap_or("<none>")),
        Err(error) => format!("parse_error={} input_len={}", error, raw.len()),
    }
}

pub fn maybe_spawn(app: &AppHandle) {
    let Ok(raw) = std::env::var("WASMNEST_LOGIN_SPIKE") else {
        return;
    };
    let url = match url::Url::parse(&raw) {
        Ok(url) if matches!(url.scheme(), "http" | "https") && url.host_str().is_some() => url,
        _ => {
            tracing::warn!(summary = %rejected_url_summary(&raw), "login spike: rejected URL");
            return;
        }
    };

    let origin = url.origin().ascii_serialization();
    let host = url.host_str().unwrap_or_default().to_string();
    let profile = std::env::temp_dir().join(format!("wasmnest-login-spike-{}", std::process::id()));
    if let Err(error) = std::fs::create_dir_all(&profile) {
        tracing::error!(error = %error, path = %profile.display(), "login spike: profile dir failed");
        return;
    }

    let window = match WebviewWindowBuilder::new(app, "login-spike", WebviewUrl::External(url))
        .title(format!("WasmNest Login Spike — {host}"))
        .inner_size(980.0, 760.0)
        .data_directory(profile.clone())
        .on_page_load(|window, payload| {
            if let Some(host) = payload.url().host_str() {
                let _ = window.set_title(&format!("WasmNest Login Spike — {host}"));
            }
        })
        .build()
    {
        Ok(window) => window,
        Err(error) => {
            tracing::error!(error = %error, "login spike: window creation failed");
            let _ = std::fs::remove_dir_all(&profile);
            return;
        }
    };

    tracing::info!(origin = %origin, host = %host, profile = %profile.display(), "login spike: window opened");

    let closed = Arc::new(AtomicBool::new(false));
    let closed_flag = closed.clone();
    window.on_window_event(move |event| {
        if matches!(event, tauri::WindowEvent::Destroyed) {
            closed_flag.store(true, Ordering::SeqCst);
        }
    });

    let polled = window.clone();
    let profile_cleanup = profile.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(10)).await;
            if closed.load(Ordering::SeqCst) {
                break;
            }
            read_cookies(&polled, &origin);
        }
        let _ = std::fs::remove_dir_all(&profile_cleanup);
        tracing::info!(profile = %profile_cleanup.display(), "login spike: profile removed");
    });
}

fn read_cookies(window: &WebviewWindow, origin: &str) {
    let uri = format!("{origin}/");
    let logged_origin = origin.to_string();
    if let Err(error) = window.with_webview(move |webview| {
        use webkit2gtk::{CookieManagerExt, WebContextExt, WebViewExt};

        let Some(context) = webview.inner().context() else {
            tracing::warn!("login spike: web context unavailable");
            return;
        };
        let Some(manager) = context.cookie_manager() else {
            tracing::warn!("login spike: cookie manager unavailable");
            return;
        };
        manager.cookies(
            &uri,
            None::<&webkit2gtk::gio::Cancellable>,
            move |result| match result {
                Ok(cookies) => {
                    let entries: Vec<String> = cookies
                        .into_iter()
                        .map(|mut cookie| {
                            format!(
                                "{}@{}",
                                cookie.name().map(|value| value.to_string()).unwrap_or_default(),
                                cookie.domain().map(|value| value.to_string()).unwrap_or_default()
                            )
                        })
                        .collect();
                    tracing::info!(
                        origin = %logged_origin,
                        count = entries.len(),
                        names = ?entries,
                        "login spike: cookies read"
                    );
                }
                Err(error) => {
                    tracing::warn!(origin = %logged_origin, error = %error, "login spike: cookie read failed");
                }
            },
        );
    }) {
        tracing::warn!(error = %error, "login spike: with_webview failed");
    }
}

#[cfg(test)]
mod tests {
    use super::rejected_url_summary;

    #[test]
    fn rejected_url_summary_omits_userinfo_query_and_fragment() {
        let summary = rejected_url_summary("ftp://user:password@example.com/callback?token=SECRET#fragment");
        assert_eq!(summary, "scheme=ftp host=example.com");
    }

    #[test]
    fn rejected_url_summary_omits_raw_invalid_input() {
        let summary = rejected_url_summary("not a url?token=SECRET");
        assert!(summary.contains("input_len="), "got: {summary}");
        assert!(!summary.contains("SECRET"), "got: {summary}");
        assert!(!summary.contains("token"), "got: {summary}");
    }
}
