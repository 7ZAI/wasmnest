//! 宿主工具面：认证桥接与会话互调窄转发
//!
//! - `auth::auth_center` / `auth::test_tokens` 与 `session_gateway` **住本仓**：
//!   它们分别是认证中心桥接（宿主薄壳）和会话插件互调的唯一收口点，随
//!   wasm-core 纯净性收口从内核迁回/留在宿主；
//! - `auth::identity` 是真源在 `wasmnest-base` 的路径 shim，保留
//!   `crate::utils::auth::identity` 旧路径零改动。加密原语统一写
//!   `wasmnest_crypto_engine::*`（`utils::crypto` 无消费者垫片已退役，2026-12-15）。

pub mod auth;
pub mod session_gateway;
