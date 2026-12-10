//! 错误类型：宿主经本模块 re-export 错误信封真源的 `AppError` / `Result`
//!
//! 真源 = `wasmnest-base::error`（内核 `wasm_core::AppError` 与宿主共用同一份；
//! 内核不再提供 `wasm_core::error` 路径垫片，宿主直引真源）。
//!
//! 宿主侧经本模块 re-export 保 `crate::system::error::AppError` /
//! `crate::AppError` 历史路径零改动。移动 `AppError` 形状与早期 fork 对齐；
//! 原 `Pty` 变体随迁移退役（全仓零构造点，死变体清理）。

pub use wasmnest_base::error::{AppError, Result};
