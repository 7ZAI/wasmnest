//! 宿主平台缝：句柄 / 事实 / 选择器 / provider 登记
//!
//! 这些模块是「宿主才有的那一半」的进程级装配件（`AppHandle` 捕获、平台事实、
//! 原生对话框、对等上下文 provider），不承载业务语义；启动装配在 `bootstrap/run.rs`
//! 注入，无头 / 单测未登记时按各模块既有语义显式降级。

pub mod host_adapters;
pub mod host_app;
pub mod host_facts;
pub mod peer_ctx;
pub mod platform_picker;
