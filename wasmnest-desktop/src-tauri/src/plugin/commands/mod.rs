//! 应用命令面（Tauri invoke 桥）——由原 `plugin/api_bridge.rs` 按域拆分
//!
//! 前端 PluginContext 的每个 API 调用经 Tauri invoke 到达本目录，Rust 端做权限
//! 校验后委托核心 `PluginHost` / 授权账本执行操作。
//!
//! **为什么按域拆**：原单文件 908 行 / 23 条命令，把身份门、生命周期、存储、授权、
//! 安装、诊断混在一个命名空间；拆分后与 `app/`（生命周期编排）、`domains/`（能力域
//! 接线）形成「命令面 / 编排 / 能力」三层，单文件只回答一件事。
//!
//! **注册纪律**：`bootstrap/run.rs` 的 `generate_handler!` 必须写真实子模块路径
//! `plugin::commands::<域>::<命令>`，**不得经本模块 `pub use` 再导出**——
//! `#[tauri::command]` 生成的 `__cmd__*` 辅助项不随 `pub use` 带出（2026-12-15
//! 实测编译失败），且会让「定义在 X、注册在 Y」的归属不可见。

pub mod activation;
pub mod auth;
pub mod diagnostics;
pub mod identity;
pub mod install;
pub mod install_picker;
pub mod invoke;
pub mod registry;
pub mod storage;
