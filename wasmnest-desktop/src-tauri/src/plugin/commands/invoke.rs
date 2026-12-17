//! 插件自定义命令调度（原 `plugin/api_bridge.rs` invoke 段）
//!
//! 统一路由：前端通过 `invoke('plugin_invoke', { pluginId, command, args, credential })`
//! 调用。**身份由 `credential` 绑定**（审计结论）：插件只能驱动自己的 command
//! （目标必须等于令牌身份），宿主前端持 loader 会话密钥可驱动任意插件的 command
//! （宿主职权）。此前该命令只查 `is_activated`，任何插件前端都能以他人 plugin_id
//! 触发其命令副作用。

use std::sync::Arc;
use tauri::State;
use wasmnest_wasm_core::manager::host::PluginHost;

use super::identity::authorize_plugin_call;

/// 调用 Rust 插件的自定义 command
#[tauri::command]
pub async fn plugin_invoke(
    webview: tauri::Webview,
    plugin_id: String,
    command: String,
    args: serde_json::Value,
    credential: String,
    plugin_host: State<'_, Arc<PluginHost>>,
) -> crate::Result<serde_json::Value> {
    authorize_plugin_call(&plugin_host, webview.label(), &plugin_id, &credential)?;
    plugin_host.invoke_rust_command(&plugin_id, &command, args).await
}
