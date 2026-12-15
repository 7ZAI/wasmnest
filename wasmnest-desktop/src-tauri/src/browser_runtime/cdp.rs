//! 浏览器 CDP 协议客户端（最小实现）。
//!
//! 只认 `RenderRequest` / `RenderedPage` 与能力仓的图片模型；不持有运行时状态、
//! 不碰 sidecar 生命周期——连接 / 关闭由调用方（`BrowserRuntime`）负责。

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::sync::{broadcast, mpsc, oneshot, Mutex};
use tokio_tungstenite::tungstenite::Message;

use wasmnest_server_browser::error::{BrowserError, BrowserErrorKind};
use wasmnest_server_browser::guard::ensure_public_ip;
use wasmnest_server_browser::limits::{
    MAX_CAPTURE_HEIGHT, MAX_CAPTURE_IMAGE_BYTES, MAX_CAPTURE_QUALITY, MAX_CAPTURE_WIDTH, MIN_CAPTURE_QUALITY,
    MIN_CAPTURE_WIDTH,
};
use wasmnest_server_browser::model::{CaptureSpec, CapturedPage, ImageFormat, WaitUntil};
use wasmnest_server_browser::ports::{RenderRequest, RenderedPage};

/// `Runtime.evaluate` 返回串的上限，防止内存放大。
const MAX_EVALUATE_BYTES: usize = 4 * 1024 * 1024;
/// 截图前的固定视口高度（CSS 像素）；整页截图靠 `captureBeyondViewport` 扩展。
const CAPTURE_VIEWPORT_HEIGHT: u32 = 900;

/// 最小 CDP 客户端：命令响应按 id 匹配，事件走广播通道。
pub(super) struct Cdp {
    tx: mpsc::UnboundedSender<Message>,
    pending: Arc<Mutex<HashMap<u64, oneshot::Sender<Value>>>>,
    events: broadcast::Sender<Value>,
    next_id: AtomicU64,
    session_id: String,
    target_id: String,
}

impl Cdp {
    pub(super) async fn connect(url: &str) -> Result<Self, BrowserError> {
        let (socket, _) = tokio_tungstenite::connect_async(url).await.map_err(|error| {
            BrowserError::new(
                BrowserErrorKind::Unavailable,
                format!("cannot connect to browser sidecar CDP: {error}"),
            )
        })?;
        let (mut sink, mut stream) = socket.split();
        let (tx, mut rx) = mpsc::unbounded_channel::<Message>();
        tokio::spawn(async move {
            while let Some(message) = rx.recv().await {
                if sink.send(message).await.is_err() {
                    break;
                }
            }
        });

        let pending: Arc<Mutex<HashMap<u64, oneshot::Sender<Value>>>> = Arc::new(Mutex::new(HashMap::new()));
        let reader_pending = Arc::clone(&pending);
        let (events, _) = broadcast::channel(512);
        let reader_events = events.clone();
        tokio::spawn(async move {
            while let Some(message) = stream.next().await {
                let Ok(Message::Text(text)) = message else {
                    continue;
                };
                let Ok(value) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                if let Some(id) = value.get("id").and_then(Value::as_u64) {
                    if let Some(sender) = reader_pending.lock().await.remove(&id) {
                        let _ = sender.send(value);
                    }
                } else {
                    let _ = reader_events.send(value);
                }
            }
        });

        Ok(Self {
            tx,
            pending,
            events,
            next_id: AtomicU64::new(1),
            session_id: String::new(),
            target_id: String::new(),
        })
    }

    async fn call(&self, method: &str, params: Value) -> Result<Value, BrowserError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = oneshot::channel();
        self.pending.lock().await.insert(id, sender);

        let mut payload = json!({ "id": id, "method": method, "params": params });
        if !self.session_id.is_empty() {
            payload["sessionId"] = json!(self.session_id);
        }
        self.tx
            .send(Message::Text(payload.to_string()))
            .map_err(|_| BrowserError::new(BrowserErrorKind::Unavailable, "browser CDP channel is closed"))?;

        let response = tokio::time::timeout(Duration::from_secs(30), receiver)
            .await
            .map_err(|_| BrowserError::new(BrowserErrorKind::Timeout, format!("CDP {method} timed out")))?
            .map_err(|_| BrowserError::new(BrowserErrorKind::Unavailable, "browser CDP channel is closed"))?;

        if let Some(error) = response.get("error") {
            return Err(BrowserError::new(
                BrowserErrorKind::ParseError,
                format!("CDP {method} failed: {error}"),
            ));
        }
        Ok(response.get("result").cloned().unwrap_or(Value::Null))
    }

    async fn open_target(&mut self) -> Result<(), BrowserError> {
        let result = self
            .call("Target.createTarget", json!({ "url": "about:blank" }))
            .await?;
        self.target_id = result
            .get("targetId")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                BrowserError::new(
                    BrowserErrorKind::ParseError,
                    "CDP Target.createTarget returned no targetId",
                )
            })?
            .to_string();
        let attached = self
            .call(
                "Target.attachToTarget",
                json!({ "targetId": self.target_id, "flatten": true }),
            )
            .await?;
        self.session_id = attached
            .get("sessionId")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                BrowserError::new(
                    BrowserErrorKind::ParseError,
                    "CDP Target.attachToTarget returned no sessionId",
                )
            })?
            .to_string();
        Ok(())
    }

    pub(super) async fn render_page(&mut self, request: &RenderRequest<'_>) -> Result<RenderedPage, BrowserError> {
        if !matches!(request.url.scheme(), "http" | "https") {
            return Err(BrowserError::new(
                BrowserErrorKind::InvalidRequest,
                format!("scheme '{}' is not allowed", request.url.scheme()),
            ));
        }
        preflight_url(request.url).await?;

        self.open_target().await?;
        if let Some(capture) = request.capture {
            self.apply_capture_viewport(capture.width).await?;
        }
        self.call("Page.enable", json!({})).await?;
        self.call("Network.enable", json!({})).await?;
        self.call("Runtime.enable", json!({})).await?;
        self.call("Network.clearBrowserCookies", json!({})).await?;

        let mut events = self.events.subscribe();
        let navigation = self
            .call("Page.navigate", json!({ "url": request.url.as_str() }))
            .await?;
        if let Some(error) = navigation.get("errorText").and_then(Value::as_str) {
            return Err(BrowserError::new(
                BrowserErrorKind::HttpError,
                format!("navigation failed: {error}"),
            ));
        }

        let (status, final_url) = self.wait_navigation(request.wait_until, &mut events).await?;
        if !(200..300).contains(&status) {
            return Err(BrowserError::new(
                BrowserErrorKind::HttpError,
                format!("page returned HTTP {status}"),
            ));
        }
        let payload = match request.script {
            Some(script) => Some(self.evaluate(script).await?),
            None => None,
        };
        let captured = match request.capture {
            Some(spec) => Some(self.capture_page(spec).await?),
            None => None,
        };
        Ok(RenderedPage {
            status,
            final_url,
            payload,
            captured,
        })
    }

    /// 截图前固定视口宽度与高度，让响应式布局按阅读宽度渲染。
    async fn apply_capture_viewport(&self, width: u32) -> Result<(), BrowserError> {
        let width = width.clamp(MIN_CAPTURE_WIDTH, MAX_CAPTURE_WIDTH);
        self.call(
            "Emulation.setDeviceMetricsOverride",
            json!({
                "width": width,
                "height": CAPTURE_VIEWPORT_HEIGHT,
                "deviceScaleFactor": 1,
                "mobile": false,
            }),
        )
        .await?;
        Ok(())
    }

    /// 渲染快照：整页按内容高度截取，高度/体积超限显性失败或标记截断。
    async fn capture_page(&self, spec: CaptureSpec) -> Result<CapturedPage, BrowserError> {
        let width = spec.width.clamp(MIN_CAPTURE_WIDTH, MAX_CAPTURE_WIDTH);
        let quality = spec.quality.clamp(MIN_CAPTURE_QUALITY, MAX_CAPTURE_QUALITY);
        let (height, truncated) = if spec.full_page {
            let metrics = self.call("Page.getLayoutMetrics", json!({})).await?;
            let content = metrics
                .get("cssContentSize")
                .or_else(|| metrics.get("contentSize"))
                .ok_or_else(|| {
                    BrowserError::new(
                        BrowserErrorKind::ParseError,
                        "Page.getLayoutMetrics returned no content size",
                    )
                })?;
            let natural = content
                .get("height")
                .and_then(Value::as_f64)
                .unwrap_or(0.0)
                .ceil()
                .max(1.0);
            if !natural.is_finite() {
                return Err(BrowserError::new(
                    BrowserErrorKind::ParseError,
                    "page content height is not finite",
                ));
            }
            let capped = natural.min(f64::from(MAX_CAPTURE_HEIGHT)) as u32;
            (capped, natural > f64::from(MAX_CAPTURE_HEIGHT))
        } else {
            (CAPTURE_VIEWPORT_HEIGHT, false)
        };

        let mut params = json!({
            "format": if spec.format == ImageFormat::Jpeg { "jpeg" } else { "png" },
            "fromSurface": true,
        });
        if spec.format == ImageFormat::Jpeg {
            params["quality"] = json!(quality);
        }
        if spec.full_page {
            params["captureBeyondViewport"] = json!(true);
            params["clip"] = json!({
                "x": 0,
                "y": 0,
                "width": width,
                "height": height,
                "scale": 1,
            });
        }

        let requested_mime = if spec.format == ImageFormat::Jpeg {
            ImageFormat::Jpeg.mime()
        } else {
            ImageFormat::Png.mime()
        };
        let (data, mime) = match self.call("Page.captureScreenshot", params.clone()).await {
            Ok(value) => (screenshot_data(&value)?, requested_mime),
            Err(error) if spec.format == ImageFormat::Jpeg => {
                tracing::warn!(error = %error, "jpeg capture failed; retrying png");
                let mut fallback = params;
                fallback["format"] = json!("png");
                if let Some(object) = fallback.as_object_mut() {
                    object.remove("quality");
                }
                let value = self.call("Page.captureScreenshot", fallback).await?;
                (screenshot_data(&value)?, ImageFormat::Png.mime())
            }
            Err(error) => return Err(error),
        };

        let image = format!("data:{mime};base64,{data}");
        if image.len() > MAX_CAPTURE_IMAGE_BYTES {
            return Err(BrowserError::new(
                BrowserErrorKind::TooLarge,
                format!("screenshot data URL exceeded {MAX_CAPTURE_IMAGE_BYTES} bytes"),
            ));
        }
        Ok(CapturedPage {
            image,
            width,
            height,
            truncated,
        })
    }

    async fn wait_navigation(
        &mut self,
        wait_until: WaitUntil,
        events: &mut broadcast::Receiver<Value>,
    ) -> Result<(u16, String), BrowserError> {
        let mut status = 0_u16;
        let mut final_url = String::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(25);
        loop {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                return Err(BrowserError::new(
                    BrowserErrorKind::Timeout,
                    "navigation did not complete in time",
                ));
            }
            let event = match tokio::time::timeout(remaining, events.recv()).await {
                Ok(Ok(event)) => event,
                Ok(Err(_)) => {
                    return Err(BrowserError::new(
                        BrowserErrorKind::Unavailable,
                        "browser CDP event channel closed",
                    ))
                }
                Err(_) => {
                    return Err(BrowserError::new(
                        BrowserErrorKind::Timeout,
                        "navigation did not complete in time",
                    ))
                }
            };
            match event.get("method").and_then(Value::as_str).unwrap_or("") {
                "Network.responseReceived" => {
                    let params = &event["params"];
                    if params.get("type").and_then(Value::as_str) == Some("Document") {
                        let response = &params["response"];
                        status = response.get("status").and_then(Value::as_u64).unwrap_or(0) as u16;
                        final_url = response.get("url").and_then(Value::as_str).unwrap_or("").to_string();
                    }
                }
                "Page.loadEventFired" => match wait_until {
                    WaitUntil::Load => break,
                    WaitUntil::NetworkIdle => {
                        let _ = tokio::time::timeout(Duration::from_millis(500), events.recv()).await;
                        break;
                    }
                    WaitUntil::DomContentLoaded => {}
                    _ => {}
                },
                "Page.domContentEventFired" if wait_until == WaitUntil::DomContentLoaded => break,
                "Page.domContentEventFired" => {}
                _ => {}
            }
        }

        if final_url.is_empty() {
            final_url = self
                .evaluate_raw("location.href")
                .await?
                .as_str()
                .unwrap_or_default()
                .to_string();
        }
        // 重定向后的复检：CDP 不提供 remoteAddress（实测为 undefined），只能再解析
        // 最终地址。DNS rebinding 的 TOCTOU 残余风险无法在单次解析里消除，已在
        // 实施记录中登记。
        if let Ok(final_url_parsed) = url::Url::parse(&final_url) {
            if matches!(final_url_parsed.scheme(), "http" | "https") {
                preflight_url(&final_url_parsed).await?;
            }
        }
        if status == 0 {
            return Err(BrowserError::new(
                BrowserErrorKind::HttpError,
                "navigation produced no document response status",
            ));
        }
        Ok((status, final_url))
    }

    async fn evaluate(&self, script: &str) -> Result<String, BrowserError> {
        let value = self
            .call(
                "Runtime.evaluate",
                json!({ "expression": script, "returnByValue": true, "awaitPromise": false }),
            )
            .await?;
        let payload = value
            .get("result")
            .and_then(|result| result.get("value"))
            .and_then(Value::as_str)
            .ok_or_else(|| {
                BrowserError::new(
                    BrowserErrorKind::ParseError,
                    "extraction script returned no string payload",
                )
            })?;
        if payload.len() > MAX_EVALUATE_BYTES {
            return Err(BrowserError::new(
                BrowserErrorKind::TooLarge,
                format!("extraction payload exceeded {MAX_EVALUATE_BYTES} bytes"),
            ));
        }
        Ok(payload.to_string())
    }

    async fn evaluate_raw(&self, expression: &str) -> Result<Value, BrowserError> {
        let value = self
            .call(
                "Runtime.evaluate",
                json!({ "expression": expression, "returnByValue": true }),
            )
            .await?;
        Ok(value
            .get("result")
            .and_then(|result| result.get("value"))
            .cloned()
            .unwrap_or(Value::Null))
    }

    pub(super) async fn close(&mut self) {
        if !self.target_id.is_empty() {
            let _ = self
                .call("Target.closeTarget", json!({ "targetId": self.target_id }))
                .await;
            self.target_id.clear();
        }
    }
}

fn screenshot_data(value: &Value) -> Result<String, BrowserError> {
    value
        .get("data")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| BrowserError::new(BrowserErrorKind::ParseError, "Page.captureScreenshot returned no data"))
}

async fn preflight_url(url: &url::Url) -> Result<(), BrowserError> {
    let Some(host) = url.host_str() else {
        return Err(BrowserError::new(
            BrowserErrorKind::InvalidRequest,
            "browser request has no host",
        ));
    };
    let port = url.port_or_known_default().unwrap_or(443);
    let addresses = tokio::net::lookup_host((host, port))
        .await
        .map_err(|error| BrowserError::new(BrowserErrorKind::HttpError, format!("cannot resolve {host}: {error}")))?;
    for address in addresses {
        ensure_public_ip(address.ip())?;
    }
    Ok(())
}
