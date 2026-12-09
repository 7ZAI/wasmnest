//! 宿主侧窄口适配器（T10 / issue #30）
//!
//! 核心只持 `HostPaths` / `EventSink` / `PromptSink`（见
//! `wasmnest_wasm_core::host_api::ports`）；本文件把本端 `AppHandle` 捕获在
//! 适配器内部，逐次调用不再经核心的句柄访问器或 `as_any` 下转型。
//!
//! 装配点：`bootstrap/run.rs` 构造 `HostStorageParts` 时注入。

use std::path::PathBuf;
use std::sync::Arc;

use tauri::{Emitter, Manager};
use wasmnest_wasm_core::host_api::ports::{EventSink, HostPaths, PromptSink};

/// 前端事件投递（`AppHandle::emit` 包装）
pub struct AppEventSink {
    app: Arc<tauri::AppHandle>,
}

impl AppEventSink {
    pub fn new(app: Arc<tauri::AppHandle>) -> Self {
        Self { app }
    }
}

impl EventSink for AppEventSink {
    fn emit(&self, event: &str, payload: serde_json::Value) -> Result<(), String> {
        self.app.emit(event, payload).map_err(|e| e.to_string())
    }
}

/// 授权询问投递（FS / 网络弹窗；与前端事件同一条 emit 通道）
pub struct AppPromptSink {
    app: Arc<tauri::AppHandle>,
}

impl AppPromptSink {
    pub fn new(app: Arc<tauri::AppHandle>) -> Self {
        Self { app }
    }
}

impl PromptSink for AppPromptSink {
    fn emit_prompt(&self, event: &str, payload: serde_json::Value) -> Result<(), String> {
        self.app.emit(event, payload).map_err(|e| e.to_string())
    }
}

/// 宿主路径（配置 / AOT 缓存目录）
pub struct AppHostPaths {
    app: Arc<tauri::AppHandle>,
}

impl AppHostPaths {
    pub fn new(app: Arc<tauri::AppHandle>) -> Self {
        Self { app }
    }
}

impl HostPaths for AppHostPaths {
    fn config_dir(&self) -> Result<PathBuf, String> {
        self.app
            .path()
            .app_config_dir()
            .map_err(|e| format!("app config dir unavailable: {e}"))
    }

    fn cache_dir(&self) -> Result<PathBuf, String> {
        self.app
            .path()
            .app_cache_dir()
            .map_err(|e| format!("app cache dir unavailable: {e}"))
    }
}
