//! Plugin API Bridge（桌面宿主）
//!
//! 前端 PluginContext 的每个 API 调用通过 Tauri invoke 到达此桥接层，Rust 端做
//! 权限校验后委托核心 `PluginHost` / 授权账本执行操作。
//!
//! **归属**：Tauri 命令宏、`State` 包装与桌面平台类型住宿主；身份裁决仍由核心
//! `frontend_channel` 单点完成（宿主面凭证 / 插件面板令牌的目标约束不在此另写
//! 一套）。授权管理命令只经核心 `AuthPolicyStore` 读写，账本实例来自核心
//! `PluginStorage::auth_ledger`，不直接触主库连接。

use std::sync::Arc;
use std::time::Duration;
use tauri::State;
use wasmnest_wasm_core::manager::host::{InstallOptions, PluginHost};
use wasmnest_wasm_core::manager::types::HostPluginInfo;
use wasmnest_wasm_core::manifest::PluginState;
use wasmnest_wasm_core::security::fs_auth::FsAuthChecker;

// ==================== 前端通道身份（审计结论） ====================
//
// 本桥的插件面命令**不再信任参数里的 plugin_id**：调用方必须带 `credential`，
// 身份由宿主解析（宿主面 loader 密钥 → 可操作任意目标；插件面令牌 → 目标必须是自己）。
// 机制与威胁模型见 `plugin/security/frontend_channel.rs`。
//
// **宿主面命令门（既定方案 A，2026-10-24）**：生命周期管理命令
// （plugin_preauthorize / plugin_activate / plugin_deactivate / plugin_approve /
// plugin_install_from_file / plugin_uninstall）已纳入宿主面凭证门——激活 / 停用 /
// 安装 / 卸载 / 审批是宿主职权，插件面令牌（即使目标是自己）也一律拒绝；前端调用点
// 必须经宿主面凭证（`ensureHostCredential`）。判据真源见
// `frontend_channel::require_host_identity`。
//
// **凭证域按 webview 分区**（2026-09-26）：每个 `plugin_*` 命令注入 `tauri::Webview`
// 参数（Tauri 保证是调用发起方所在窗口），label 决定用哪个凭证域解析——主窗口与终端
// 窗口互不干扰，跨窗口的凭证不可解析（比单一全局表更严）。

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
fn require_host_surface(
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

// ==================== Plugin Lifecycle ====================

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

/// 预授权（启用前置，独立命令供前端先行调用）
///
/// 前端 toggle 时序：先调本命令（此阶段**不显示** loading 遮罩，授权弹窗
/// 可正常交互）→ 通过后再显示遮罩调 `plugin_activate`；拒绝则直接失败，
/// 不进入激活流程。`plugin_activate` 内部的 preauthorize 保留为兜底
/// （启动 auto-activate 无头场景 + 已授权路径短路无二次弹窗）。
#[tauri::command]
pub async fn plugin_preauthorize(
    webview: tauri::Webview,
    plugin_id: String,
    credential: String,
    plugin_host: State<'_, Arc<PluginHost>>,
) -> crate::Result<()> {
    require_host_surface(
        &plugin_host,
        webview.label(),
        "plugin_preauthorize",
        &credential,
        "plugin preauthorization must be requested by the host frontend",
    )?;
    tracing::info!(plugin_id = %plugin_id, "[API] plugin_preauthorize");
    let result = plugin_host.preauthorize_plugin(&plugin_id).await;
    if let Err(ref e) = result {
        tracing::error!(plugin_id = %plugin_id, error = %e, "[API] plugin_preauthorize failed");
    }
    result
}

/// 激活插件（用户操作，持久化状态）
///
/// 返回 Ok 时插件必须已进入运行态（Activated / Degraded）。wasm-core 对并发重复
/// 激活幂等返回 Ok，但那只表示「已在激活中」；本命令在返回前等待激活收敛，避免
/// 调用方紧接着挂载运行面、请求通道令牌时被「插件未运行」拒绝。
#[tauri::command]
pub async fn plugin_activate(
    webview: tauri::Webview,
    plugin_id: String,
    credential: String,
    plugin_host: State<'_, Arc<PluginHost>>,
) -> crate::Result<()> {
    require_host_surface(
        &plugin_host,
        webview.label(),
        "plugin_activate",
        &credential,
        "plugin activation must be requested by the host frontend",
    )?;
    tracing::info!(plugin_id = %plugin_id, "[API] plugin_activate");
    let result = plugin_host.activate_plugin(&plugin_id, true).await;
    if let Err(ref e) = result {
        tracing::error!(plugin_id = %plugin_id, error = %e, "[API] plugin_activate failed");
        return result;
    }
    if let Err(e) = wait_until_running(&plugin_host, &plugin_id).await {
        tracing::error!(plugin_id = %plugin_id, error = %e, "[API] plugin_activate failed");
        return Err(e);
    }
    Ok(())
}

/// 激活收敛等待上限：大型 wasm 应用首次打开时组件编译可能持续数十秒。
const ACTIVATION_SETTLE_TIMEOUT_SECS: u64 = 120;
/// 激活收敛轮询间隔
const ACTIVATION_SETTLE_POLL_MS: u64 = 100;

/// 激活状态判读（等待循环与单测共用）
#[derive(Debug, PartialEq, Eq)]
enum ActivationSettle {
    /// 运行态（Activated / Degraded）
    Running,
    /// 仍在激活
    Activating,
    /// 失败 / 未进入运行态（附原因）
    Failed(String),
}

fn probe_activation_settle(state: &PluginState) -> ActivationSettle {
    match state {
        PluginState::Activated | PluginState::Degraded { .. } => ActivationSettle::Running,
        PluginState::Activating => ActivationSettle::Activating,
        PluginState::Error { error } => ActivationSettle::Failed(format!("激活失败: {error}")),
        PluginState::Loaded | PluginState::Deactivated | PluginState::NeedsApproval => {
            ActivationSettle::Failed(format!("激活后未进入运行态（当前状态: {state:?}）"))
        }
    }
}

/// 等待插件进入运行态（Activated / Degraded），超时 fail-visible。
async fn wait_until_running(plugin_host: &PluginHost, plugin_id: &str) -> crate::Result<()> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(ACTIVATION_SETTLE_TIMEOUT_SECS);
    loop {
        if plugin_host.is_running(plugin_id).await {
            return Ok(());
        }
        let Some(info) = plugin_host.get_plugin(plugin_id).await else {
            return Err(crate::AppError::Plugin(format!("插件 '{plugin_id}' 在激活过程中消失")));
        };
        match probe_activation_settle(&info.state) {
            ActivationSettle::Running => return Ok(()),
            ActivationSettle::Failed(reason) => {
                return Err(crate::AppError::Plugin(format!(
                    "插件 '{plugin_id}' 激活未完成：{reason}"
                )))
            }
            ActivationSettle::Activating => {}
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(crate::AppError::Plugin(format!(
                "插件 '{plugin_id}' 在 {ACTIVATION_SETTLE_TIMEOUT_SECS} 秒内未完成激活"
            )));
        }
        tokio::time::sleep(Duration::from_millis(ACTIVATION_SETTLE_POLL_MS)).await;
    }
}

/// 停用插件（用户操作，持久化状态）
#[tauri::command]
pub async fn plugin_deactivate(
    webview: tauri::Webview,
    plugin_id: String,
    credential: String,
    plugin_host: State<'_, Arc<PluginHost>>,
) -> crate::Result<()> {
    require_host_surface(
        &plugin_host,
        webview.label(),
        "plugin_deactivate",
        &credential,
        "plugin deactivation must be requested by the host frontend",
    )?;
    tracing::info!(plugin_id = %plugin_id, "[API] plugin_deactivate");
    let result = plugin_host.deactivate_plugin(&plugin_id, true).await;
    if let Err(ref e) = result {
        tracing::error!(plugin_id = %plugin_id, error = %e, "[API] plugin_deactivate failed");
    }
    result
}

/// 批准用户安装插件的权限清单（审批门禁的放行操作）
///
/// 生效权限 = 批准 ∩ manifest 请求；批准与插件目录内容哈希绑定，
/// 目录内容在批准后变化 → 批准自动撤销并回到 NeedsApproval。
#[tauri::command]
pub async fn plugin_approve(
    webview: tauri::Webview,
    plugin_id: String,
    credential: String,
    plugin_host: State<'_, Arc<PluginHost>>,
) -> crate::Result<Vec<String>> {
    require_host_surface(
        &plugin_host,
        webview.label(),
        "plugin_approve",
        &credential,
        "plugin permission approval must be granted by the host frontend",
    )?;
    tracing::info!(plugin_id = %plugin_id, "[API] plugin_approve");
    let result = plugin_host.approve_plugin(&plugin_id).await;
    if let Err(ref e) = result {
        tracing::error!(plugin_id = %plugin_id, error = %e, "[API] plugin_approve failed");
    }
    result
}

/// 获取插件激活状态映射（plugin_id → is_activated）
#[tauri::command]
pub async fn plugin_get_activated_state(
    plugin_host: State<'_, Arc<PluginHost>>,
) -> crate::Result<std::collections::HashMap<String, bool>> {
    Ok(plugin_host.get_activated_state().await)
}

// ==================== Frontend Load Diagnostics ====================

/// 插件前端模块加载诊断上报（宿主内部诊断通道）
///
/// 前端 PluginLoader 在 TS 模块导入/激活成败时调用，把结果写入 tracing 落盘日志
/// （runtime.*.log），使日志能看到插件加载「后端半程之外」的前端半程。仅写日志：
/// 不改插件状态机；也不做存在性/权限校验——诊断通道自身失败会丢日志行，
/// 门禁拒绝只会再丢一次。
///
/// 注意：这是宿主自身的启动期诊断命令，不是插件协议，不受「不加特殊上报 ABI」约束。
#[tauri::command]
pub async fn plugin_frontend_load_report(
    plugin_id: String,
    stage: String,
    ok: bool,
    detail: Option<String>,
) -> crate::Result<()> {
    if ok {
        tracing::info!(
            plugin_id = %plugin_id,
            stage = %stage,
            "[PluginLoader] frontend module load ok"
        );
    } else {
        tracing::error!(
            plugin_id = %plugin_id,
            stage = %stage,
            detail = detail.as_deref().unwrap_or("(no detail)"),
            "[PluginLoader] frontend module load FAILED"
        );
    }
    Ok(())
}

// ==================== Plugin Storage ====================

/// 插件存储：获取值
///
/// 身份：`credential` 决定调用方（宿主面 / 该插件自己）；`plugin_id` 只作目标。
/// 校验通过后再查激活态与 `storage` 权限（查的是**目标插件**的 granted 集）。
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

// ==================== Plugin Terminal（已注销） ====================

// `plugin_terminal_send_input` 随迁移删除：它是「宿主替插件把终端输入导流到 PTY」
// 的桥，会话命令面注销后插件前端改走自家命令通道（`session.input` → 本插件
// `session::input_via_pty`），宿主不再有这条替插件写输入的路径。
//
// 门禁不是被放宽而是被**换掉载体**：插件命令通道（`plugin_invoke`）自带
// 「身份令牌 + 激活」两段，写入侧 `host-pty.write` 的 `pty:io` 权限门仍在
// WIT 层仲裁（插件的 manifest 声明面）。故本条删除不影响输入权限的有效性。

// ==================== Plugin Registry Queries ====================
// ==================== Rust Plugin Command Dispatch ====================

/// 调用 Rust 插件的自定义 command
///
/// 统一路由：前端通过 `invoke('plugin_invoke', { pluginId, command, args, credential })` 调用。
/// **身份由 `credential` 绑定**（审计结论）：插件只能驱动自己的 command（目标必须等于令牌
/// 身份），宿主前端持 loader 会话密钥可驱动任意插件的 command（宿主职权）。
/// 此前该命令只查 `is_activated`，任何插件前端都能以他人 plugin_id 触发其命令副作用。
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

// ==================== Dev Mode ====================

// ==================== File System Auth ====================

/// 回复文件系统授权请求（由前端弹窗调用）
///
/// 决定取值见 [`FsDecision`](wasmnest_wasm_core::security::fs_auth::FsDecision)：
/// `allow_once` / `allow_remember` / `deny` / `deny_always`（固定四态；「记住」只在
/// 「默认」档成立，「总是询问」档的弹窗根本不提供它）。
/// 未知决定值**显性报错**，不兜底成放行（与 [`plugin_network_auth_respond`] 同一口径）。
///
/// **只接受宿主面凭证**（loader 会话密钥，审计结论）：授权请求事件是广播的，插件前端也
/// 能 `listen` 到，若该命令不绑身份，插件就能替用户「同意」自己的文件访问请求——
/// 那是把授权弹窗变成摆设。宿主弹窗 `FsAuthDialog.vue` 持宿主面凭证，插件拿不到。
#[tauri::command]
pub async fn plugin_fs_auth_respond(
    webview: tauri::Webview,
    request_id: String,
    decision: String,
    credential: String,
    plugin_host: State<'_, Arc<PluginHost>>,
    fs_auth: State<'_, Arc<FsAuthChecker>>,
) -> crate::Result<()> {
    use wasmnest_wasm_core::security::fs_auth::FsDecision;
    require_host_surface(
        &plugin_host,
        webview.label(),
        "plugin_fs_auth_respond",
        &credential,
        "file system authorization must be answered by the host frontend",
    )?;
    let decision = FsDecision::parse(&decision).ok_or_else(|| {
        crate::AppError::InvalidInput(format!(
            "未知文件授权决定 '{decision}'（允许 allow_once / allow_remember / deny / deny_always）"
        ))
    })?;
    tracing::info!(
        "[API] plugin_fs_auth_respond: request_id={}, decision={}",
        request_id,
        decision.as_str()
    );
    fs_auth.respond(&request_id, decision).await;
    Ok(())
}

// ==================== Network Auth ====================

/// 回复网络出站授权询问（由前端弹窗调用）
///
/// **不复用 fs 侧的双布尔签名**（固定三态）：网络侧的询问粒度就是 origin，
/// 用户点头的语义是「这个地址可以访问」——不存在「只这一次、别记」的中间档。
/// `allow_once` 落 allow 记录（`source='user'`）、`deny_always` 落 deny 记录、
/// `deny` 不落账。未知决定值**显性报错**，不得兜底成放行（fail-visible）。
///
/// **只接受宿主面凭证**（与 [`plugin_fs_auth_respond`] 同一判据）：询问事件是广播的，
/// 插件前端也能 `listen` 到；不绑身份的话插件就能替用户「同意」自己的出站访问。
#[tauri::command]
pub async fn plugin_network_auth_respond(
    webview: tauri::Webview,
    request_id: String,
    decision: String,
    credential: String,
    plugin_host: State<'_, Arc<PluginHost>>,
    net_auth: State<'_, Arc<wasmnest_wasm_core::security::network_auth::NetworkAuthChecker>>,
) -> crate::Result<()> {
    require_host_surface(
        &plugin_host,
        webview.label(),
        "plugin_network_auth_respond",
        &credential,
        "network authorization must be answered by the host frontend",
    )?;
    let decision = wasmnest_wasm_core::security::network_auth::NetworkDecision::parse(&decision).ok_or_else(|| {
        crate::AppError::InvalidInput(format!(
            "未知网络授权决定 '{decision}'（允许 allow_once / deny / deny_always）"
        ))
    })?;
    tracing::info!(
        "[API] plugin_network_auth_respond: request_id={}, decision={}",
        request_id,
        decision.as_str()
    );
    net_auth.respond(&request_id, decision).await;
    Ok(())
}

/// 回复批量网络出站授权询问（由前端批量弹窗调用）
///
/// 批量决定只有三态：`allow` 逐 origin 落 allow 记录、`deny` 不落账、
/// `deny_always` 逐 origin 落 deny 记录。未知决定值显性报错，不兜底放行。
///
/// **只接受宿主面凭证**（与单 origin 应答同一判据）：询问事件是广播的，
/// 插件前端也能收到；不绑身份的话插件就能替用户批准自己的批量出站访问。
///
/// 未知 / 已作答 / 已超时的 `request_id` 返回失败并记 warn（调用方无需重试）。
#[tauri::command]
pub async fn plugin_network_auth_batch_respond(
    webview: tauri::Webview,
    request_id: String,
    decision: String,
    credential: String,
    plugin_host: State<'_, Arc<PluginHost>>,
    net_auth: State<'_, Arc<wasmnest_wasm_core::security::network_auth::NetworkAuthChecker>>,
) -> crate::Result<()> {
    require_host_surface(
        &plugin_host,
        webview.label(),
        "plugin_network_auth_batch_respond",
        &credential,
        "network authorization must be answered by the host frontend",
    )?;
    let decision =
        wasmnest_wasm_core::security::network_auth::NetworkBatchDecision::parse(&decision).ok_or_else(|| {
            crate::AppError::InvalidInput(format!(
                "未知批量网络授权决定 '{decision}'（允许 allow / deny / deny_always）"
            ))
        })?;
    tracing::info!(
        "[API] plugin_network_auth_batch_respond: request_id={}, decision={}",
        request_id,
        decision.as_str()
    );
    if !net_auth.respond_batch(&request_id, decision).await {
        return Err(crate::AppError::InvalidInput(format!(
            "未知或已失效的批量网络授权请求 '{request_id}'"
        )));
    }
    Ok(())
}

// ==================== 应用授权读模型（授权策略增强） ====================

/// 应用授权读模型：策略 + 授权记录 + 第一方免询问项
///
/// 设置页「应用授权」总览与应用详情页「授权记录」区块共用本命令，不各写一套查询。
/// `plugin_id` 为空 = 总览（全部已安装 wasm 应用）；指定时只返回该应用——未安装 /
/// 未知 id 返回空列表而不是错误：调用方只按列表里的 id 取值，且卸载后残留的策略
/// 与记录不应把界面变成报错页。
///
/// **只接受宿主面凭证**（与 [`plugin_fs_auth_respond`] 同一判据）：授权记录是安全闸门
/// 的配给账，插件面凭证不得用它枚举其它应用的授权情况。
///
/// 只列携带 wasm 后端的应用（`pluginType` 为 backend / full）：授权策略与记录只对经 fs / http 原语的
/// 应用成立，纯宿主侧插件没有可管理的授权面。
#[tauri::command]
pub async fn plugin_auth_overview(
    webview: tauri::Webview,
    plugin_id: Option<String>,
    credential: String,
    plugin_host: State<'_, Arc<PluginHost>>,
    // 第一方免弹窗项的产品清单出厂 lib，读模型经宿主装配的校验器取
    // 只读投影（与 plugin_fs_auth_respond 同一 State，已注册）
    fs_auth: State<'_, Arc<FsAuthChecker>>,
) -> crate::Result<Vec<wasmnest_wasm_core::security::auth_policy::PluginAuthOverview>> {
    use wasmnest_wasm_core::security::auth_policy::AuthPolicyStore;
    require_host_surface(
        &plugin_host,
        webview.label(),
        "plugin_auth_overview",
        &credential,
        "plugin authorization overview must be requested by the host frontend",
    )?;

    let store = AuthPolicyStore::with_ledger(plugin_host.storage().auth_ledger());
    let first_party_projection = fs_auth.first_party_trusted_dirs();
    let mut apps: Vec<HostPluginInfo> = plugin_host
        .list_plugins()
        .await
        .into_iter()
        .filter(|info| info.plugin_type.has_backend())
        .collect();
    if let Some(target) = plugin_id.as_deref() {
        apps.retain(|info| info.id == target);
    }

    let mut out = Vec::with_capacity(apps.len());
    for info in &apps {
        out.push(
            store
                .overview(&info.id, &info.name, first_party_projection.clone())
                .await?,
        );
    }
    tracing::debug!(
        plugin_id = plugin_id.as_deref().unwrap_or("(all)"),
        app_count = out.len(),
        "[API] plugin_auth_overview：读模型已装配"
    );
    Ok(out)
}

/// 设置某应用在某资源上的授权策略档位（三档；设置页策略控件的唯一写入口）
///
/// 管理面命令（宿主面凭证）：档位是安全闸门的松紧，插件面不得替用户改自己的档位。
/// 未知档位值**显性报错**——写面不猜档位：把 `always_allow` 手误写错却静默存成
/// `default`，用户会以为设置成功了（见 `AuthStrategy::parse_wire`）。
#[tauri::command]
pub async fn plugin_auth_set_strategy(
    webview: tauri::Webview,
    plugin_id: String,
    resource: String,
    strategy: String,
    credential: String,
    plugin_host: State<'_, Arc<PluginHost>>,
) -> crate::Result<()> {
    use wasmnest_wasm_core::security::auth_policy::{AuthPolicyStore, AuthResource, AuthStrategy};
    require_host_surface(
        &plugin_host,
        webview.label(),
        "plugin_auth_set_strategy",
        &credential,
        "authorization strategy must be set by the host frontend",
    )?;
    let resource = AuthResource::parse(&resource)
        .ok_or_else(|| crate::AppError::InvalidInput(format!("未知授权资源 '{resource}'（允许 fs / network）")))?;
    let strategy = AuthStrategy::parse_wire(&strategy).ok_or_else(|| {
        crate::AppError::InvalidInput(format!(
            "未知授权档位 '{strategy}'（允许 always_ask / default / always_allow）"
        ))
    })?;

    AuthPolicyStore::with_ledger(plugin_host.storage().auth_ledger())
        .set_strategy(&plugin_id, resource, strategy)
        .await?;
    tracing::info!(
        plugin_id = %plugin_id,
        resource = resource.as_str(),
        strategy = strategy.as_str(),
        "[API] plugin_auth_set_strategy：策略档位已更新（判定侧实时读取）"
    );
    Ok(())
}

/// 撤销某目标的授权（删除该目标的 allow 记录 + 落一条 `deny` 记录）
///
/// 管理面命令（宿主面凭证）：撤销是安全决策——插件面不得替用户撤掉或保留自己的授权。
/// 返回被删除的 allow 行数（0 表示该目标本就没有 allow 记录）。
#[tauri::command]
pub async fn plugin_auth_revoke(
    webview: tauri::Webview,
    plugin_id: String,
    resource: String,
    target: String,
    credential: String,
    plugin_host: State<'_, Arc<PluginHost>>,
) -> crate::Result<usize> {
    use wasmnest_wasm_core::security::auth_policy::{AuthPolicyStore, AuthResource};
    require_host_surface(
        &plugin_host,
        webview.label(),
        "plugin_auth_revoke",
        &credential,
        "authorization revoke must be requested by the host frontend",
    )?;
    let resource = AuthResource::parse(&resource)
        .ok_or_else(|| crate::AppError::InvalidInput(format!("未知授权资源 '{resource}'（允许 fs / network）")))?;

    let removed = AuthPolicyStore::with_ledger(plugin_host.storage().auth_ledger())
        .revoke(&plugin_id, resource, &target)
        .await?;
    tracing::info!(
        plugin_id = %plugin_id,
        resource = resource.as_str(),
        target = %target,
        removed_records = removed,
        "[API] plugin_auth_revoke：已撤销授权并落 deny 记录"
    );
    Ok(removed)
}

/// 移除某目标的 deny 记录（恢复出口：只删 deny，回到未覆盖状态）
///
/// 管理面命令（宿主面凭证）。返回删除的 deny 行数（0 = 本就没有 deny 记录）。
#[tauri::command]
pub async fn plugin_auth_remove_record(
    webview: tauri::Webview,
    plugin_id: String,
    resource: String,
    target: String,
    credential: String,
    plugin_host: State<'_, Arc<PluginHost>>,
) -> crate::Result<usize> {
    use wasmnest_wasm_core::security::auth_policy::{AuthPolicyStore, AuthResource};
    require_host_surface(
        &plugin_host,
        webview.label(),
        "plugin_auth_remove_record",
        &credential,
        "authorization record removal must be requested by the host frontend",
    )?;
    let resource = AuthResource::parse(&resource)
        .ok_or_else(|| crate::AppError::InvalidInput(format!("未知授权资源 '{resource}'（允许 fs / network）")))?;

    let removed = AuthPolicyStore::with_ledger(plugin_host.storage().auth_ledger())
        .remove_deny(&plugin_id, resource, &target)
        .await?;
    tracing::info!(
        plugin_id = %plugin_id,
        resource = resource.as_str(),
        target = %target,
        removed_records = removed,
        "[API] plugin_auth_remove_record：已移除拒绝记录"
    );
    Ok(removed)
}

// ==================== Tests ====================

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

// 卸载命令面由 `plugin/lifecycle.rs` 的带 `keepData` 版本提供（宿主面凭证门 +
// 数据保留策略）；本模块不再保留同名裸臂——同一 crate 内 `#[tauri::command]`
// 生成的宏名全局唯一，且裸臂在迁移前就未注册。

#[cfg(test)]
mod tests {
    //! 本模块（Tauri commands 桥）大部分不可单测的原因：
    //!
    //! 1. 所有 command 函数的第一个/最后一个参数均为
    //!    `State<'_, Arc<PluginHost>>`（或 `State<'_, Arc<FsAuthChecker>>`），
    //!    Tauri 的 `State` 不实现 `From<T>`，且其 `CommandArg` 实现需要
    //!    Tauri 运行时上下文（`StateManager`）才能构造 —— 单元测试无法
    //!    直接调用这些函数。
    //! 2. 启用 `tauri` 的 `test` feature（`tauri::test::mock_builder`）可
    //!    模拟运行时，但需要修改 Cargo.toml（本任务约束：只加测试模块），
    //!    且桥接函数体全部是「权限门禁 + 委托给 PluginHost / FsAuthChecker」
    //!    的薄封装，无独立纯逻辑可提取。
    //! 3. 门禁逻辑（`is_activated` / `permission().check`）与委托目标
    //!    （`list_plugins` / `activate_plugin` / `invoke_rust_command` /
    //!    `storage()` 等）均已在 `host.rs` 测试中直接覆盖（含错误分支的
    //!    错误字符串断言），桥接层只是透传。
    //! 4. 宿主面门禁（既定方案 A 起 `require_host_surface` 委托
    //!    `frontend_channel::require_host_identity`）：其可测逻辑（宿主面凭证放行、
    //!    插件面令牌即使目标是自己也拒绝、跨 webview 域隔离）已在该模块单测覆盖，
    //!    桥接层仍是薄委托（Err 时换用调用方传入的 denial 文案），不另测。
    //!
    //! 结论：不硬造测试；桥接层行为由 host.rs 的宿主测试 + 前端集成测试
    //! 覆盖。`plugin_terminal_send_input` 的写入委托目标（会话窄转发层
    //! `session_gateway::input` → 插件 `session-input`）由 `session_e2e` 闭环用例
    //! 覆盖，桥接层自身只剩门禁三段。
    //!
    //! 若未来启用 tauri test feature，可在此处为 `plugin_storage_*` /
    //! `plugin_terminal_send_input` 的门禁错误分支补测试。
    //!
    //! 例外：`plugin_frontend_load_report` 不依赖任何 State 参数（纯日志透传），
    //! 可直接调用测试；`probe_activation_settle` 是纯状态判读函数，可直接覆盖
    //! 全部 `PluginState` 分支。
    //!
    //! **已注销会话命令面的防回接锁**（扫宿主源码）已随迁移迁
    //! 桌面宿主测试面（`src-tauri/tests/retired_session_command_lock.rs`）——
    //! 它读宿主源码，属平台侧判据；内核测试面只剩 `plugin_frontend_load_report`
    //! 一条纯本地用例。

    /// 激活收敛判读：只有 Activated / Degraded 是运行态；Error 与其他
    /// 非运行终态必须显性失败，不能被等待循环当成「还在激活」而空转到超时。
    #[test]
    fn activation_settle_probe_maps_all_states() {
        use wasmnest_wasm_core::manifest::PluginState;

        assert_eq!(
            super::probe_activation_settle(&PluginState::Activated),
            super::ActivationSettle::Running
        );
        assert_eq!(
            super::probe_activation_settle(&PluginState::Degraded {
                error: "startup failed".into()
            }),
            super::ActivationSettle::Running
        );
        assert_eq!(
            super::probe_activation_settle(&PluginState::Activating),
            super::ActivationSettle::Activating
        );
        assert!(matches!(
            super::probe_activation_settle(&PluginState::Error {
                error: "component instantiate failed".into()
            }),
            super::ActivationSettle::Failed(reason) if reason.contains("component instantiate failed")
        ));
        for state in [
            PluginState::Loaded,
            PluginState::Deactivated,
            PluginState::NeedsApproval,
        ] {
            assert!(
                matches!(
                    super::probe_activation_settle(&state),
                    super::ActivationSettle::Failed(_)
                ),
                "非运行终态 {state:?} 必须判为失败"
            );
        }
    }

    /// 诊断上报命令：ok/error 两条路径都只写 tracing，恒返回 Ok
    #[tokio::test]
    async fn frontend_load_report_always_ok() {
        let ok_report =
            super::plugin_frontend_load_report("com.wasmnest.demo".into(), "import".into(), true, None).await;
        let fail_report = super::plugin_frontend_load_report(
            "com.wasmnest.demo".into(),
            "activate".into(),
            false,
            Some("import timeout".into()),
        )
        .await;
        assert!(ok_report.is_ok());
        assert!(fail_report.is_ok());
    }
}
