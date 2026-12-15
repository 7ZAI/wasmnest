//! 宿主配置文件路径解析（`app_data_dir` 下的 `config.properties`）
//!
//! 设置 / 服务器网络配置等多个命令域共用；集中一处避免各域重复写
//! `path().app_data_dir().map_err(..)` 样板。`app_data_dir` 解析失败一律
//! `AppError::Config`（fail-visible，不静默换路径）。

use std::path::PathBuf;

/// 应用数据目录（`app_data_dir`）
pub(super) fn app_data_dir(app_handle: &tauri::AppHandle) -> crate::Result<PathBuf> {
    use tauri::Manager;

    app_handle
        .path()
        .app_data_dir()
        .map_err(|e| crate::AppError::Config(format!("resolve app data dir failed: {e}")))
}

/// 应用配置文件路径（`<app_data_dir>/config.properties`）
pub(super) fn config_path(app_handle: &tauri::AppHandle) -> crate::Result<PathBuf> {
    app_data_dir(app_handle).map(|dir| dir.join("config.properties"))
}
