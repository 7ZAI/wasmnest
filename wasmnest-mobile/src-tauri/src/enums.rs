//! 公共枚举类型：认证协议（宿主连接机制）仅保留鉴权分组。
//!
//! 业务枚举已下沉到各自 wasm 应用：
//! - 会话控制 / 摘要（`SessionControl*` / `SessionSummary` / `SessionConfigSummary`）
//!   归 `com.wasmnest.bedcode` 应用；
//! - 任务审批问题（`PluginQuestion`）随 bedcode 任务域归应用侧。
//! 宿主侧不再定义任何产品类型 / 业务载荷结构。

pub mod auth;

// 公开类型统一从本模块再导出
pub use auth::{AuthPayload, AuthStage};
