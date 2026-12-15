//! 插件事件帧路由（零解析窄转发）
//!
//! ## 为什么是独立模块（替代 `handler/sync.rs`）
//!
//! 桌面端 WS 业务硬切（ABI v28）后 `/ws/event` 端点删除，业务事件改由各
//! wasm 应用在自己声明的 WS 端点上广播，帧壳
//! `{"type":"event","event":"<name>","payload":{...}}`。本模块只做**帧壳识别 +
//! 认证门 + 原样透传**：`event` 名与 `payload` 的原始 JSON 交给前端事件桥
//! （`router/event.rs` → `ws_plugin_event`），宿主**不定义、不解析**任何业务
//! 载荷结构——事件语义归发送方应用（如 `com.wasmnest.bedcode` 的会话/任务事件
//! 由该应用前端自行消费）。
//!
//! ## 契约
//!
//! - **只读**：本连接只收事件，不发任何动作帧（动作走各应用自有命令面）；
//! - **认证前的帧一律丢弃**（防御畸形服务端）：认证标记由
//!   [`PluginEventRouter::mark_authenticated`] 在 auth 首帧发出后置位；
//! - 非事件帧返回 `false` 交回旧信封链路（该链路已退役）；
//! - **不做发送端过滤**：`source_device` 等字段原样透传，本机回声由消费端
//!   幂等吸收；
//! - **事件不重放**：断连期间的事件永久丢失，重连后由消费端对账补齐。

use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use serde_json::Value;
use tokio::sync::broadcast;

// ==================== 帧壳（桌面 wire，逐字不可漂移） ====================

/// 事件帧 `type`（帧壳：`{"type":"event",...}`）
pub const FRAME_TYPE_EVENT: &str = "event";

/// 插件事件帧（零解析透传）：`event` 为事件名，`payload` 为原始 JSON
#[derive(Debug, Clone, Serialize)]
pub struct PluginEventFrame {
    /// 事件名（如 `session:created`；语义由所属应用定义）
    pub event: String,
    /// 事件载荷（宿主不解释字段）
    pub payload: Value,
}

// ==================== 事件路由（连接级状态：认证门） ====================

/// 插件事件帧路由（每连接一个实例）
///
/// 挂在 WS 收帧链路上（见 `connection/default_handler.rs`）：事件帧在此闭环，
/// 非事件帧返回 `false` 交回旧信封链路（该链路已退役）。
pub struct PluginEventRouter {
    event_tx: broadcast::Sender<PluginEventFrame>,
    /// 认证门：auth 首帧发出前到达的帧一律丢弃（防御畸形服务端）
    authenticated: AtomicBool,
}

impl PluginEventRouter {
    /// 建路由（事件经此 `event_tx` 广播，由 `router/event.rs` 转发前端）
    pub fn new(event_tx: broadcast::Sender<PluginEventFrame>) -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self {
            event_tx,
            authenticated: AtomicBool::new(false),
        })
    }

    /// 置位认证门（auth 首帧发出成功后调用）
    pub fn mark_authenticated(&self) {
        self.authenticated.store(true, Ordering::SeqCst);
    }

    /// 处理一条文本帧
    ///
    /// 返回 `true` = 该帧是事件帧（已透传或已按契约丢弃），调用方**不得**再交给
    /// 旧信封链路；返回 `false` = 非事件帧（非 JSON / 其它 type），交回旧链路。
    pub fn route_text(&self, text: &str) -> bool {
        let Ok(frame) = serde_json::from_str::<Value>(text) else {
            return false;
        };
        if frame.get("type").and_then(|v| v.as_str()) != Some(FRAME_TYPE_EVENT) {
            return false;
        }
        if !self.authenticated.load(Ordering::SeqCst) {
            tracing::debug!("[PluginEvent] drop event frame received before auth");
            return true;
        }
        let Some(event_name) = frame.get("event").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) else {
            tracing::debug!("[PluginEvent] drop event frame without 'event' name");
            return true;
        };
        // `payload` 缺省按 null 透传：字段语义归消费端，宿主不补形状
        let payload = frame.get("payload").cloned().unwrap_or(Value::Null);
        self.emit(event_name, payload);
        true
    }

    fn emit(&self, event_name: &str, payload: Value) {
        tracing::debug!("[PluginEvent] forward raw event: {}", event_name);
        if let Err(e) = self.event_tx.send(PluginEventFrame {
            event: event_name.to_string(),
            payload,
        }) {
            // 无订阅者（转发层未启动）：不是致命错误，留痕即可——事件是旁路，
            // 真源在 HTTP 回包与对账
            tracing::debug!("[PluginEvent] no receiver for event {}: {}", event_name, e);
        }
    }
}

// ==================== 测试 ====================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::constants::connection::BROADCAST_CHANNEL_CAPACITY;

    fn router() -> (std::sync::Arc<PluginEventRouter>, broadcast::Receiver<PluginEventFrame>) {
        let (tx, rx) = broadcast::channel(BROADCAST_CHANNEL_CAPACITY);
        (PluginEventRouter::new(tx), rx)
    }

    /// 事件帧（与夹具 `event_frame` 同形：`{"type":"event","event","payload"}`）
    fn frame(event: &str, payload: Value) -> String {
        serde_json::json!({ "type": FRAME_TYPE_EVENT, "event": event, "payload": payload }).to_string()
    }

    async fn routed(rx: &mut broadcast::Receiver<PluginEventFrame>) -> PluginEventFrame {
        match tokio::time::timeout(std::time::Duration::from_secs(2), rx.recv()).await {
            Ok(Ok(ev)) => ev,
            Ok(Err(e)) => panic!("event channel error: {e}"),
            Err(_) => panic!("timed out waiting for PluginEventFrame"),
        }
    }

    #[tokio::test]
    async fn event_frame_is_forwarded_verbatim() {
        let (r, mut rx) = router();
        r.mark_authenticated();
        let payload = serde_json::json!({
            "session": { "id": "s1", "name": "dev", "status": "running" },
            "source_device": "phone"
        });
        assert!(r.route_text(&frame("session:created", payload.clone())));
        let event = routed(&mut rx).await;
        assert_eq!(event.event, "session:created");
        assert_eq!(event.payload, payload);
    }

    #[tokio::test]
    async fn unknown_event_names_are_forwarded_without_business_filtering() {
        // 零解析：宿主不认识事件名也必须透传（前进式演进由消费端负责）
        let (r, mut rx) = router();
        r.mark_authenticated();
        assert!(r.route_text(&frame("task:status-changed", serde_json::json!({ "x": 1 }))));
        let event = routed(&mut rx).await;
        assert_eq!(event.event, "task:status-changed");
        assert_eq!(event.payload, serde_json::json!({ "x": 1 }));
    }

    #[tokio::test]
    async fn missing_payload_is_forwarded_as_null() {
        let (r, mut rx) = router();
        r.mark_authenticated();
        assert!(r.route_text(r#"{"type":"event","event":"session:stopped"}"#));
        let event = routed(&mut rx).await;
        assert_eq!(event.event, "session:stopped");
        assert_eq!(event.payload, Value::Null);
    }

    #[tokio::test]
    async fn frame_without_event_name_is_dropped() {
        let (r, mut rx) = router();
        r.mark_authenticated();
        assert!(r.route_text(r#"{"type":"event","payload":{}}"#));
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(100), rx.recv())
                .await
                .is_err(),
            "缺事件名不得产出 PluginEventFrame"
        );
    }

    #[tokio::test]
    async fn frame_before_auth_is_dropped() {
        let (r, mut rx) = router();
        assert!(r.route_text(&frame("session:created", serde_json::json!({}))));
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(100), rx.recv())
                .await
                .is_err(),
            "认证前的帧必须丢弃（防御畸形服务端）"
        );

        // 置位后同帧即可路由（门是一次性置位，不是每帧判定）
        r.mark_authenticated();
        assert!(r.route_text(&frame("session:created", serde_json::json!({}))));
        assert_eq!(routed(&mut rx).await.event, "session:created");
    }

    #[tokio::test]
    async fn non_event_frames_fall_through_to_legacy_path() {
        let (r, _rx) = router();
        r.mark_authenticated();
        // 非 JSON / 其它 type：交回旧信封链路（退役前仍存在）
        assert!(!r.route_text("not json at all"));
        assert!(!r.route_text("{\"type\":\"session_list\"}"));
        assert!(!r.route_text("{\"type\":\"error\",\"message\":\"boom\"}"));
    }

    #[tokio::test]
    async fn repeated_event_is_forwarded_and_left_to_consumer_idempotence() {
        // 幂等语义在消费端：传输层不吞重复帧——「同一事件重复到达」是重连对账
        // 与回声的常态，吞帧会让状态收敛失去输入
        let (r, mut rx) = router();
        r.mark_authenticated();
        let payload = serde_json::json!({ "session": { "id": "s1" } });
        assert!(r.route_text(&frame("session:created", payload.clone())));
        assert!(r.route_text(&frame("session:created", payload)));
        assert_eq!(routed(&mut rx).await.event, "session:created");
        assert_eq!(routed(&mut rx).await.event, "session:created");
    }

    /// 结构锁：事件路由实现段不得出现 `Message::`（信封在 WS 生产路径零使用）
    ///
    /// 事件帧走本模块；若有人把事件塞回 `Message` 枚举，等于又把已退役的
    /// 信封协议接回生产路径。
    #[test]
    fn event_routing_does_not_use_legacy_message_enum() {
        let root = env!("CARGO_MANIFEST_DIR");
        for file in ["src/handler/plugin_event.rs", "src/connection/event_ws.rs"] {
            let path = format!("{root}/{file}");
            let src = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));
            // 只扫实现段（测试段的结构锁字面量会自匹配）
            let impl_part = src.split("\n#[cfg(test)]").next().unwrap_or(&src);
            for (idx, raw) in impl_part.lines().enumerate() {
                let line = raw.trim_start();
                if line.starts_with("//") {
                    continue;
                }
                assert!(
                    !line.contains("Message::"),
                    "{file}:{} 事件路由实现段不得出现 `Message::`（信封已退役）: {}",
                    idx + 1,
                    line.trim()
                );
            }
        }
    }
}
