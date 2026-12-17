//! 应用安装命令（原 `plugin/api_bridge.rs` 安装段）
//!
//! 只接收已下载的本地文件路径：解压与身份/路径校验在 Rust 端完成。

use std::sync::Arc;
use tauri::State;
use wasmnest_wasm_core::manager::host::{InstallOptions, PluginHost};

use super::identity::require_host_surface;

/// 从本地 zip 分发包安装插件（dev 合入）
///
/// 仅接收已下载的本地文件路径：解压与身份/路径校验在 Rust 端完成。
/// `upgrade`（应用版本更新链路，缺省 false）：对同 id **用户安装**插件就地升级
/// （保数据换代码，运行中 / 非 user-installed 拒绝，见 `install.rs::install_from_zip`）。
/// `restore_data`（fresh install，缺省 false）：是否恢复 keep-data 卸载留下的旧数据；
/// 未安装同 id 时安装器会替换残留目录，默认丢弃旧数据（壳层先提示用户选择）。
#[tauri::command]
pub async fn plugin_install_from_file(
    webview: tauri::Webview,
    path: String,
    credential: String,
    upgrade: Option<bool>,
    restore_data: Option<bool>,
    plugin_host: State<'_, Arc<PluginHost>>,
) -> crate::Result<String> {
    require_host_surface(
        &plugin_host,
        webview.label(),
        "plugin_install_from_file",
        &credential,
        "plugin installation must be requested by the host frontend",
    )?;
    let upgrade = upgrade.unwrap_or(false);
    let restore_data = restore_data.unwrap_or(false);
    tracing::info!(path = %path, upgrade, restore_data, "[API] plugin_install_from_file");
    let result = plugin_host
        .install_from_zip_with_options(&path, upgrade, InstallOptions { restore_data })
        .await;
    if let Err(ref e) = result {
        tracing::error!(error = %e, "[API] plugin_install_from_file failed");
    }
    result
}

// 卸载命令面由 `app/lifecycle.rs` 的带 `keepData` 版本提供（宿主面凭证门 +
// 数据保留策略）；本模块不再保留同名裸臂——同一 crate 内 `#[tauri::command]`
// 生成的宏名全局唯一，且裸臂在迁移前就未注册。
