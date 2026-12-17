//! 生命周期命令面（预授权 / 激活 / 停用 / 审批 / 激活态）——原 `plugin/api_bridge.rs` 生命周期段
//!
//! 与 `app::lifecycle`（桌面宿主侧生命周期编排层）分工：本文件是**前端 invoke 面**，
//! 只做宿主面凭证门 + 委托 wasm-core 原语 + 激活收敛等待；偏好持久化与卸载编排在
//! `app/lifecycle.rs`。

use std::sync::Arc;
use std::time::Duration;
use tauri::State;
use wasmnest_wasm_core::manager::host::PluginHost;
use wasmnest_wasm_core::manifest::PluginState;

use super::identity::require_host_surface;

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

#[cfg(test)]
mod tests {
    //! 激活收敛判读的纯逻辑用例（桥接层其余函数依赖 Tauri `State`，不硬造测试；
    //! 门禁逻辑由 `host.rs` 的宿主测试 + 前端集成测试覆盖）。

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
}
