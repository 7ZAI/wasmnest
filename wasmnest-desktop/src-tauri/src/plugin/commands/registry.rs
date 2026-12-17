//! 应用注册表查询命令（原 `plugin/api_bridge.rs` 查询段）
//!
//! 只读投影：列表与单条详情，不含任何写面。

use std::sync::Arc;
use tauri::State;
use wasmnest_wasm_core::manager::host::PluginHost;
use wasmnest_wasm_core::manager::types::HostPluginInfo;

/// 获取所有已加载插件列表
#[tauri::command]
pub async fn plugin_list_loaded(plugin_host: State<'_, Arc<PluginHost>>) -> crate::Result<Vec<HostPluginInfo>> {
    tracing::debug!("[API] plugin_list_loaded called");
    let result = plugin_host.list_plugins().await;
    tracing::debug!("[API] plugin_list_loaded returning {} plugin(s)", result.len());
    Ok(result)
}

/// 获取单个插件信息
#[tauri::command]
pub async fn plugin_get_info(
    plugin_id: String,
    plugin_host: State<'_, Arc<PluginHost>>,
) -> crate::Result<Option<HostPluginInfo>> {
    tracing::debug!(plugin_id = %plugin_id, "[API] plugin_get_info");
    Ok(plugin_host.get_plugin(&plugin_id).await)
}
