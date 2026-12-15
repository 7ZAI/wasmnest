//! 移动端 → 前端事件转发：`MobileEvent` → Tauri 前端事件
//!
//! 事件类型：
//! - ws_connecting: 连接开始
//! - ws_disconnected: 断开连接
//! - ws_error: 错误
//! - ws_auth_success / ws_auth_failed: 认证结果
//! - ws_pairing_request / ws_pairing_verified / ws_paired: 配对流程
//! - ws_plugin_event: 插件事件帧**零解析透传**（event 名 + 原始 payload；
//!   事件语义归发送方 wasm 应用，宿主不定义业务载荷类型）

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter};
use tracing;

use crate::state::get_connection_manager;
use crate::system::error_boundary::spawn_with_error_boundary;

// ==================== MobileEvent 定义 ====================

/// 移动端业务事件
///
/// 用于路由层向事件转发层传递业务事件
/// 最终由 event.rs 转换为 Tauri 前端事件
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum MobileEvent {
    // === 认证事件 ===
    /// 认证成功
    AuthSuccess { session_token: String },
    /// 认证失败
    AuthFailed { reason: String },
    /// 配对请求（桌面端显示配对码）
    PairingRequest,
    /// 配对验证成功
    PairingVerified,
    /// 配对完成（认证成功）
    Paired,

    // === 链路加密事件 ===
    /// 链路加密 pin 刷新（auth 响应携带桌面端身份公钥/指纹时广播，供前端落盘）
    LinkCryptoPin {
        kd_public_b64: Option<String>,
        kd_fingerprint: Option<String>,
    },

    // === 系统事件 ===
    /// 服务器关闭
    ServerClosed { reason: String },
    /// 错误事件
    Error { message: String },
    /// ACK 响应
    Ack { request_id: String },
}

// ==================== 事件转发 ====================

/// 输出事件转发标志（只启动一次）
static OUTPUT_FORWARDING_STARTED: AtomicBool = AtomicBool::new(false);

/// 启动事件转发任务
///
/// 两路通道：
/// - `MobileEvent`（连接/认证机制事件）→ `ws_link_crypto_pin` 等 Tauri 事件；
/// - `PluginEventFrame`（插件原始事件帧）→ `ws_plugin_event`（`{event, payload}`，
///   宿主零解析，业务语义由发送方应用前端消费）。
pub fn start_event_forwarding(app_handle: AppHandle) {
    // 仅启动一次
    if OUTPUT_FORWARDING_STARTED.swap(true, Ordering::SeqCst) {
        tracing::debug!("[EventForwarder] Already started, skipping");
        return;
    }

    let conn_fwd = get_connection_manager();
    let mut event_rx = conn_fwd.subscribe();
    let mut plugin_event_rx = conn_fwd.subscribe_plugin_events();
    let app_clone = app_handle.clone();
    let plugin_app = app_handle.clone();

    spawn_with_error_boundary("output_forwarder", async move {
        tracing::info!("[EventForwarder] Started forwarding output events");

        loop {
            match event_rx.recv().await {
                Ok(event) => {
                    forward_event(&app_clone, event).await;
                }
                Err(e) => {
                    tracing::error!("[EventForwarder] Event recv error: {:?}", e);
                    break;
                }
            }
        }

        tracing::warn!("[EventForwarder] Event channel closed");
    });

    // 插件原始事件帧旁路：不断链、不解析；消费端（应用前端）自行按 event 名处理
    spawn_with_error_boundary("plugin_event_forwarder", async move {
        tracing::info!("[EventForwarder] Started forwarding raw plugin events");
        loop {
            match plugin_event_rx.recv().await {
                Ok(frame) => {
                    let _ = plugin_app.emit("ws_plugin_event", &frame);
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                    tracing::warn!("[EventForwarder] Plugin event channel lagged by {}", n);
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                    tracing::warn!("[EventForwarder] Plugin event channel closed");
                    break;
                }
            }
        }
    });
}

/// 转发单个机制事件到前端
async fn forward_event(app: &AppHandle, event: MobileEvent) {
    match event {
        MobileEvent::LinkCryptoPin {
            kd_public_b64,
            kd_fingerprint,
        } => {
            tracing::info!(
                "[EventForwarder] LinkCryptoPin: kd_public_b64={}, kd_fingerprint={}",
                kd_public_b64.as_deref().unwrap_or("none"),
                kd_fingerprint.as_deref().unwrap_or("none")
            );
            // 字段用 camelCase 与前端 notePinFromAuthData 读取约定一致；
            // Option 序列化为 null，前端仅在非空时写 pin
            let _ = app.emit(
                "ws_link_crypto_pin",
                serde_json::json!({
                    "kdPublicB64": kd_public_b64,
                    "kdFingerprint": kd_fingerprint,
                }),
            );
        }
        // 认证/配对/连接事件由 handler/auth 与 command 层直接 emit；其余不转发
        _ => {}
    }
}

// ==================== 事件辅助函数 ====================

/// 发射连接开始事件
pub fn emit_connecting(app: &AppHandle, address: &str, port: u16) {
    tracing::debug!("[EventHelper] Emitting ws_connecting");
    let _ = app.emit(
        "ws_connecting",
        serde_json::json!({
            "address": address,
            "port": port,
        }),
    );
}

/// 发射断开连接事件
pub fn emit_disconnected(app: &AppHandle, reason: &str) {
    tracing::info!("[EventHelper] Emitting ws_disconnected: {}", reason);
    let _ = app.emit(
        "ws_disconnected",
        serde_json::json!({
            "reason": reason,
        }),
    );
}

/// 发射错误事件
pub fn emit_error(app: &AppHandle, message: &str) {
    tracing::error!("[EventHelper] Emitting ws_error: {}", message);
    let _ = app.emit(
        "ws_error",
        serde_json::json!({
            "message": message,
        }),
    );
}

/// 发射认证成功事件
pub fn emit_auth_success(app: &AppHandle) {
    tracing::info!("[EventHelper] Emitting ws_auth_success");
    let _ = app.emit("ws_auth_success", ());
}

/// 发射配对成功事件
pub fn emit_paired(app: &AppHandle) {
    tracing::info!("[EventHelper] Emitting ws_paired");
    let _ = app.emit("ws_paired", ());
}

// ws_pairing_request / ws_pairing_verified / ws_auth_failed 的
// 发射点已随配对编排迁 `com.wasmnest.bedcode` 插件（经 host-events
// emit，事件名不变——前端监听零改动）；宿主侧同名 helper 退役，防回接见
// retired_mobile_auth_orchestration_command_face_lock
