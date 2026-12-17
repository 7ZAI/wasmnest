//! 前端通道身份门（原 `plugin/api_bridge.rs` 身份段）
//!
//! 本桥的插件面命令**不再信任参数里的 plugin_id**：调用方必须带 `credential`，
//! 身份由宿主解析（宿主面 loader 密钥 → 可操作任意目标；插件面令牌 → 目标必须是自己）。
//! 机制与威胁模型见 `plugin/security/frontend_channel.rs`。
//!
//! **宿主面命令门（既定方案 A，2026-10-24）**：生命周期管理命令
//! （plugin_preauthorize / plugin_activate / plugin_deactivate / plugin_approve /
//! plugin_install_from_file / plugin_uninstall）已纳入宿主面凭证门——激活 / 停用 /
//! 安装 / 卸载 / 审批是宿主职权，插件面令牌（即使目标是自己）也一律拒绝；前端调用点
//! 必须经宿主面凭证（`ensureHostCredential`）。判据真源见
//! `frontend_channel::require_host_identity`。
//!
//! **凭证域按 webview 分区**（2026-09-26）：每个 `plugin_*` 命令注入 `tauri::Webview`
//! 参数（Tauri 保证是调用发起方所在窗口），label 决定用哪个凭证域解析——主窗口与终端
//! 窗口互不干扰，跨窗口的凭证不可解析（比单一全局表更严）。

use std::sync::Arc;
use tauri::State;
use wasmnest_wasm_core::manager::host::PluginHost;

/// 宿主前端 bootstrap：取得**本窗口**本次页面加载的 loader 会话密钥（**域内首个调用者生效**）
///
/// 宿主前端在导入任何插件模块之前调用（`pluginLoader.loadAll()` 首行），插件代码开始运行时
/// 密钥已被占位。该窗口页面加载时由 `on_page_load` 钩子重置，dev 下刷新可重新取得。
#[tauri::command]
pub async fn plugin_frontend_loader_session(
    webview: tauri::Webview,
    plugin_host: State<'_, Arc<PluginHost>>,
) -> crate::Result<String> {
    let session = plugin_host.frontend_channel().issue_loader_session(webview.label())?;
    tracing::info!(webview = %webview.label(), "[API] plugin_frontend_loader_session: 宿主面凭证已签发");
    Ok(session)
}

/// 插件前端：为指定插件签发通道令牌（需同窗口的 loader 会话密钥 + 插件处于运行态）
///
/// 令牌随停用回收；同一窗口内重新签发会作废旧令牌。
#[tauri::command]
pub async fn plugin_channel_token(
    webview: tauri::Webview,
    plugin_id: String,
    loader_session: String,
    plugin_host: State<'_, Arc<PluginHost>>,
) -> crate::Result<String> {
    if !plugin_host
        .frontend_channel()
        .verify_loader_session(webview.label(), &loader_session)
    {
        tracing::warn!(
            webview = %webview.label(),
            plugin_id = %plugin_id,
            "[API] plugin_channel_token: loader 会话凭证无效"
        );
        return Err(crate::AppError::Plugin(
            "invalid frontend loader session credential".to_string(),
        ));
    }
    // 运行态（Activated / Degraded）才签发：未激活插件没有 granted 集，令牌无意义
    if !plugin_host.is_running(&plugin_id).await {
        tracing::warn!(plugin_id = %plugin_id, "[API] plugin_channel_token: 插件未运行，拒绝签发");
        return Err(crate::AppError::Plugin(format!(
            "Plugin {} is not running, channel token refused",
            plugin_id
        )));
    }
    let token = plugin_host
        .frontend_channel()
        .issue_token(webview.label(), &loader_session, &plugin_id)?;
    tracing::info!(
        webview = %webview.label(),
        plugin_id = %plugin_id,
        "[API] plugin_channel_token: 插件面令牌已签发"
    );
    Ok(token)
}

/// 授权管理面命令的宿主面凭证门（读取 / 撤销 / 代答授权决定）
///
/// 授权记录是安全闸门的配给账：插件面凭证不得用它枚举其它应用的授权情况，
/// 更不能替用户撤销或同意。判据委托给
/// `frontend_channel::require_host_identity`（宿主面命令门的真源，有单测），
/// 本层只负责把失败换成各命令自己的 denial 文案——既有调用点的拒绝文案逐字不变。
pub(super) fn require_host_surface(
    plugin_host: &PluginHost,
    webview_label: &str,
    command: &str,
    credential: &str,
    denial: &str,
) -> crate::Result<()> {
    plugin_host
        .frontend_channel()
        .require_host_identity(webview_label, credential, command)
        .map_err(|_| crate::AppError::Plugin(denial.to_string()))
}

/// 插件面命令的统一身份校验（fail-closed 语义与裁决规则见 `frontend_channel::authorize`）
///
/// 公开给宿主 crate 的插件面命令复用：身份只由 `credential` 解析，
/// `plugin_id` 只是目标（插件令牌目标必须等于自己）。
pub fn authorize_plugin_call(
    plugin_host: &PluginHost,
    webview_label: &str,
    plugin_id: &str,
    credential: &str,
) -> crate::Result<()> {
    plugin_host
        .frontend_channel()
        .authorize(webview_label, plugin_id, credential)
}
