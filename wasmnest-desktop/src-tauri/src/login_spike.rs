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

pub fn maybe_spawn(app: &AppHandle) {
    let Ok(raw) = std::env::var("WASMNEST_LOGIN_SPIKE") else {
        return;
    };
    let url = match url::Url::parse(&raw) {
        Ok(url) if matches!(url.scheme(), "http" | "https") && url.host_str().is_some() => url,
        Ok(_) => {
            tracing::warn!(value = %raw, "login spike: only http(s) URLs with a host are accepted");
            return;
        }
        Err(error) => {
            tracing::warn!(error = %error, value = %raw, "login spike: invalid URL");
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
