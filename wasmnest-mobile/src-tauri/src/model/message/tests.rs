//! 消息类型单元测试：变体契约、构造器与 request_id 关联（自 `mod.rs` 拆出）
//!
//! 会话控制业务变体已随 bedcode 应用下沉删除；本测试只覆盖宿主仍保留的
//! 认证 / 系统 / ACK 协议机制。

use super::*;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::Message as WsMessage;

use crate::enums::AuthStage;

/// 固定时间戳（毫秒）
const FIXED_TS: i64 = 1_700_000_000_000;

// ==================== 构造器测试 ====================

#[test]
fn test_auth_constructor() {
    let payload = AuthPayload {
        stage: AuthStage::Reauthenticate,
        device_id: Some("dev-1".to_string()),
        device_name: Some("phone".to_string()),
        session_token: Some("jwt-1".to_string()),
        ..Default::default()
    };
    let msg = Message::auth(Some("s1".to_string()), payload.clone());
    assert_eq!(msg.message_type(), Some("auth"));
    assert!(!msg.expect_response());
    assert!(msg.message_id().is_some_and(|id| !id.is_empty()));
    match msg {
        Message::Auth {
            session_id,
            payload: got,
            ..
        } => {
            assert_eq!(session_id.as_deref(), Some("s1"));
            assert_eq!(got.stage, AuthStage::Reauthenticate);
            assert_eq!(got.device_id.as_deref(), Some("dev-1"));
            assert_eq!(got.device_name.as_deref(), Some("phone"));
            assert_eq!(got.session_token.as_deref(), Some("jwt-1"));
        }
        _ => panic!("expected Auth"),
    }
}

#[test]
fn test_error_constructors() {
    let msg = Message::error("E1", "boom");
    assert_eq!(msg.message_type(), Some("error"));
    assert!(msg.message_id().is_none());
    match &msg {
        Message::Error { code, message, .. } => {
            assert_eq!(code, "E1");
            assert_eq!(message, "boom");
        }
        _ => panic!("expected Error"),
    }

    let msg = Message::error_with_id("req-1", "E2", "bad");
    assert_eq!(msg.message_id(), Some("req-1"));
}

#[test]
fn test_server_closed_constructor() {
    let msg = Message::server_closed("bye", true);
    assert_eq!(msg.message_type(), Some("server_closed"));
    match msg {
        Message::ServerClosed {
            reason, will_reconnect, ..
        } => {
            assert_eq!(reason, "bye");
            assert!(will_reconnect);
        }
        _ => panic!("expected ServerClosed"),
    }
}

#[test]
fn test_ack_constructors_and_codes() {
    let ack = Message::ack("req-1");
    assert_eq!(ack.message_type(), Some("ack"));
    match &ack {
        Message::Ack { request_id, code, .. } => {
            assert_eq!(request_id, "req-1");
            assert_eq!(*code, ACK_CODE_SUCCESS);
        }
        _ => panic!("expected Ack"),
    }
    let failure = Message::ack_failure("req-2", ACK_CODE_AUTH_FAILED, "denied");
    match failure {
        Message::Ack { code, message, .. } => {
            assert_eq!(code, ACK_CODE_AUTH_FAILED);
            assert_eq!(message.as_deref(), Some("denied"));
        }
        _ => panic!("expected Ack"),
    }
    assert_ne!(ACK_CODE_SUCCESS, ACK_CODE_FAILURE);
    assert_ne!(ACK_CODE_AUTH_FAILED, ACK_CODE_INVALID_REQUEST);
    assert_ne!(ACK_CODE_INVALID_REQUEST, ACK_CODE_TIMEOUT);
}

// ==================== 访问器 / 关联测试 ====================

#[test]
fn test_message_type_all_variants() {
    let variants = [
        (Message::auth(None, AuthPayload::default()), "auth"),
        (Message::error("E", "m"), "error"),
        (Message::server_closed("r", false), "server_closed"),
        (Message::ack("r"), "ack"),
    ];
    for (msg, expected) in variants {
        assert_eq!(msg.message_type(), Some(expected));
    }
}

#[test]
fn test_with_request_id_supported_and_unsupported() {
    // Auth / Error 支持 request_id 回填（协议收尾场景）
    let auth = Message::auth(None, AuthPayload::default()).with_request_id("req-a");
    assert_eq!(auth.message_id(), Some("req-a"));
    let err = Message::error("E", "m").with_request_id("req-e");
    assert_eq!(err.message_id(), Some("req-e"));

    // ServerClosed / Ack 不支持，直接原样返回
    let closed = Message::server_closed("r", false).with_request_id("req-x");
    assert!(matches!(closed, Message::ServerClosed { .. }));
    let ack = Message::ack("req-ack").with_request_id("req-x");
    match ack {
        Message::Ack { request_id, .. } => assert_eq!(request_id, "req-ack"),
        _ => panic!("expected Ack"),
    }
}

#[test]
fn test_with_token_all_variants() {
    let variants = [
        Message::auth(None, AuthPayload::default()),
        Message::error("E", "m"),
        Message::server_closed("r", false),
        Message::ack("r"),
    ];
    for msg in variants {
        assert_eq!(msg.with_token("tok-1").token(), "tok-1");
    }
}

// ==================== 序列化 / 编解码测试 ====================

#[test]
fn test_json_roundtrip_auth() {
    let msg = Message::auth(
        Some("s1".into()),
        AuthPayload {
            stage: AuthStage::Reauthenticate,
            session_token: Some("jwt-1".into()),
            ..Default::default()
        },
    );
    let json = msg.to_json().unwrap();
    let back = Message::from_json(&json).unwrap();
    assert_eq!(back.to_json().unwrap(), json);
}

#[test]
fn test_json_roundtrip_error_and_ack() {
    for msg in [
        Message::error_with_id("req-1", "E1", "boom"),
        Message::ack("req-1"),
        Message::ack_failure("req-2", ACK_CODE_TIMEOUT, "timeout"),
    ] {
        let json = msg.to_json().unwrap();
        let back = Message::from_json(&json).unwrap();
        assert_eq!(back.to_json().unwrap(), json);
    }
}

#[test]
fn test_from_json_applies_defaults() {
    // 信封 shape：`{"type":"error","payload":{字段...}}`；可选字段缺省由 serde 填充
    let raw = r#"{"type":"error","payload":{"code":"E1","message":"boom","timestamp":0}}"#;
    let msg = Message::from_json(raw).unwrap();
    assert!(matches!(msg, Message::Error { .. }));
    assert!(!msg.expect_response());
    assert!(msg.token().is_empty());
}

#[test]
fn test_from_ws_message_text_and_binary() {
    let msg = Message::ack("req-1");
    let json = msg.to_json().unwrap();

    let text = Message::from_ws_message(WsMessage::Text(json.clone().into())).unwrap();
    assert!(matches!(text, Some(Message::Ack { .. })));

    let binary = Message::from_ws_message(WsMessage::Binary(json.into_bytes().into())).unwrap();
    assert!(matches!(binary, Some(Message::Ack { .. })));
}

#[test]
fn test_from_ws_message_control_frames_return_none() {
    assert!(Message::from_ws_message(WsMessage::Ping(vec![].into()))
        .unwrap()
        .is_none());
    assert!(Message::from_ws_message(WsMessage::Pong(vec![].into()))
        .unwrap()
        .is_none());
}

#[test]
fn test_from_ws_message_close_reason() {
    let close = WsMessage::Close(Some(CloseFrame {
        code: CloseCode::Away,
        reason: "server going away".into(),
    }));
    match Message::from_ws_message(close).unwrap() {
        Some(Message::Error { code, message, .. }) => {
            assert_eq!(code, "close");
            assert_eq!(message, "server going away");
        }
        other => panic!("expected Error, got {other:?}"),
    }
}

#[test]
fn test_to_ws_message_roundtrip() {
    let msg = Message::ack("req-1");
    let ws = msg.to_ws_message().unwrap();
    let back = Message::from_ws_message(ws).unwrap().unwrap();
    assert_eq!(back.to_json().unwrap(), msg.to_json().unwrap());
}

/// 固定时间戳仅用于文档目的；保留常量避免未来 JSON 精确断言丢失锚点。
#[test]
fn fixed_timestamp_constant_is_stable() {
    assert_eq!(FIXED_TS, 1_700_000_000_000);
}
