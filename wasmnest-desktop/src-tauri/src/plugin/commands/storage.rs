//! 应用存储命令（原 `plugin/api_bridge.rs` 存储段）
//!
//! 身份：`credential` 决定调用方（宿主面 / 该插件自己）；`plugin_id` 只作目标。
//! 校验通过后再查激活态与 `storage` 权限（查的是**目标插件**的 granted 集）。

use std::sync::Arc;
use tauri::State;
use wasmnest_wasm_core::manager::host::PluginHost;

use super::identity::authorize_plugin_call;

/// 插件存储：获取值
#[tauri::command]
pub async fn plugin_storage_get(
    webview: tauri::Webview,
    plugin_id: String,
    key: String,
    credential: String,
    plugin_host: State<'_, Arc<PluginHost>>,
) -> crate::Result<Option<serde_json::Value>> {
    authorize_plugin_call(&plugin_host, webview.label(), &plugin_id, &credential)?;
    if !plugin_host.is_activated(&plugin_id).await {
        return Err(crate::AppError::Plugin(format!(
            "Plugin {} is not activated",
            plugin_id
        )));
    }
    if !plugin_host.permission().check(&plugin_id, "storage") {
        return Err(crate::AppError::Plugin(format!(
            "Plugin {} has no storage permission",
            plugin_id
        )));
    }
    plugin_host.storage().get(&plugin_id, &key).await
}

/// 插件存储：设置值
#[tauri::command]
pub async fn plugin_storage_set(
    webview: tauri::Webview,
    plugin_id: String,
    key: String,
    value: serde_json::Value,
    credential: String,
    plugin_host: State<'_, Arc<PluginHost>>,
) -> crate::Result<()> {
    authorize_plugin_call(&plugin_host, webview.label(), &plugin_id, &credential)?;
    if !plugin_host.is_activated(&plugin_id).await {
        return Err(crate::AppError::Plugin(format!(
            "Plugin {} is not activated",
            plugin_id
        )));
    }
    if !plugin_host.permission().check(&plugin_id, "storage") {
        return Err(crate::AppError::Plugin(format!(
            "Plugin {} has no storage permission",
            plugin_id
        )));
    }
    plugin_host.storage().set(&plugin_id, &key, value).await
}

/// 插件存储：删除值
#[tauri::command]
pub async fn plugin_storage_delete(
    webview: tauri::Webview,
    plugin_id: String,
    key: String,
    credential: String,
    plugin_host: State<'_, Arc<PluginHost>>,
) -> crate::Result<()> {
    authorize_plugin_call(&plugin_host, webview.label(), &plugin_id, &credential)?;
    if !plugin_host.is_activated(&plugin_id).await {
        return Err(crate::AppError::Plugin(format!(
            "Plugin {} is not activated",
            plugin_id
        )));
    }
    if !plugin_host.permission().check(&plugin_id, "storage") {
        return Err(crate::AppError::Plugin(format!(
            "Plugin {} has no storage permission",
            plugin_id
        )));
    }
    plugin_host.storage().delete(&plugin_id, &key).await
}
