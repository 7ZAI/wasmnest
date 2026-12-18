//! 主窗口关闭守卫：统一裁决「直接退出 / 后台运行（托盘）/ 询问用户」
//!
//! 所有关闭入口（自绘标题栏关闭键、系统 Alt+F4、托盘「退出」）都先阻止默认关闭，
//! 再按「是否有应用在运行」与用户持久化的关闭偏好决定下一步：
//!
//! - 有应用在运行：始终交给前端展示未关闭应用确认，不因偏好静默退出；
//! - 无应用在运行：`ask` 交给前端弹关闭方式选择，`quit` 直接优雅退出，
//!   `tray` 仅隐藏主窗口（进程驻留系统托盘）。
//!
//! 托盘「退出」是用户明确的退出意图：本次请求跳过 `tray` 偏好直接退出。

use std::sync::atomic::Ordering;

use tauri::{Emitter, Manager};

use crate::system::config::{AppConfig, CloseBehavior};
use crate::system::{constants, lifecycle, shutdown};
use crate::wasm_core::manifest::PluginState;

/// 主窗口关闭的裁决结果
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CloseIntent {
    /// 有应用在运行：前端展示未关闭应用确认面
    ConfirmRunningApps,
    /// 无应用运行且偏好「每次询问」：前端展示关闭方式选择面
    Ask,
    /// 直接走有界优雅退出
    Quit,
    /// 仅隐藏主窗口到系统托盘
    HideToTray,
}

/// 根据运行态、关闭偏好与来源裁决关闭方式
///
/// `has_running_apps` 为真时始终先确认（偏好只决定「没有应用在运行」时的行为）；
/// `from_tray`（托盘菜单「退出」）覆盖 `tray` 偏好，避免点了退出却只隐藏窗口。
#[must_use]
pub(super) fn decide_close_intent(has_running_apps: bool, behavior: CloseBehavior, from_tray: bool) -> CloseIntent {
    if has_running_apps {
        return CloseIntent::ConfirmRunningApps;
    }
    if from_tray {
        return CloseIntent::Quit;
    }
    match behavior {
        CloseBehavior::Ask => CloseIntent::Ask,
        CloseBehavior::Quit => CloseIntent::Quit,
        CloseBehavior::Tray => CloseIntent::HideToTray,
    }
}

/// 注册主窗口关闭守卫
///
/// 装配完成后注册；装配期关窗不需要守卫——此时还没有运行中会话。
pub(super) fn register_main_window_close_guard(app_handle: &tauri::AppHandle) {
    let Some(window) = app_handle.get_webview_window("main") else {
        tracing::warn!("main window not found; close guard not registered");
        return;
    };
    let close_app_handle = app_handle.clone();
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            // 始终先阻止默认关闭：异步任务里要读配置 / 执行钩子，不能在同步回调
            // 中 block_on（Tokio 运行时繁忙时死锁）。
            api.prevent_close();

            let ah = close_app_handle.clone();
            tauri::async_runtime::spawn(async move {
                let should_close = lifecycle::lifecycle_registry().run_window_close_hooks().await;
                // 关窗钩子按存活 PTY 判据（会话引擎事实）；再叠加插件运行态，
                // 覆盖「应用已运行但没有终端会话」的形态（如新闻 / 监控类应用），
                // 与前端「未关闭应用」清单保持同一口径（只算业务应用，服务型除外）。
                let has_running_apps = !should_close || has_running_business_apps().await;
                let from_tray = super::tray::TRAY_QUIT_REQUESTED.swap(false, Ordering::SeqCst);
                let behavior = if has_running_apps {
                    CloseBehavior::Ask
                } else {
                    read_close_behavior(&ah)
                };

                match decide_close_intent(has_running_apps, behavior, from_tray) {
                    CloseIntent::ConfirmRunningApps => emit_close_confirmation(&ah).await,
                    CloseIntent::Ask => {
                        if let Err(e) = ah.emit(constants::WINDOW_CLOSE_CHOICE_REQUESTED, ()) {
                            tracing::error!(error = %e, "Failed to emit window-close-choice-requested");
                        }
                    }
                    CloseIntent::Quit => {
                        // 隐式关窗没有前端进度面，先隐藏窗口给出即时反馈。
                        shutdown::begin_graceful_shutdown(&ah, shutdown::ShutdownFeedback::HideWindow);
                    }
                    CloseIntent::HideToTray => hide_main_window(&ah),
                }
            });
        }
    });
}

/// 是否存在运行中的业务应用（Activated / Degraded；服务型角色不算）
///
/// 关闭路径在宿主装配完成后才会触发；取不到全局上下文时保守返回 false，
/// 由 `run_window_close_hooks` 的存活 PTY 判据兜底。
async fn has_running_business_apps() -> bool {
    let Some(ctx) = crate::system::app_context::AppContext::try_global() else {
        return false;
    };
    ctx.plugin_host().list_plugins().await.iter().any(|plugin| {
        plugin.kind.is_business_app() && matches!(plugin.state, PluginState::Activated | PluginState::Degraded { .. })
    })
}

/// 读取持久化的关闭偏好
///
/// 直接读配置文件而不是全局 `AppConfig` 单例：单例是启动快照，设置页 / 关闭
/// 弹窗里的「不再提示」修改必须在下一次点关闭时立即生效。
fn read_close_behavior(app_handle: &tauri::AppHandle) -> CloseBehavior {
    let loaded = crate::commands::config_path::config_path(app_handle).and_then(|path| AppConfig::load(&path));
    match loaded {
        Ok(config) => config.ui.close_behavior,
        Err(error) => {
            tracing::warn!(
                error = %error,
                "Window close: failed to read close behavior; defaulting to ask"
            );
            CloseBehavior::Ask
        }
    }
}

/// 通知前端展示「未关闭的应用」确认面
///
/// payload = 插件登记域视图数组原样透传（`session-list {filter:"running"}`）——
/// 「哪些状态算运行中需要确认」的判据在插件会话域，宿主零字段读取只取
/// `sessions` 数组做 emit；**失败回退空列表**——关闭路径不能被插件异步调用阻塞。
async fn emit_close_confirmation(app_handle: &tauri::AppHandle) {
    let ctx = crate::system::app_context::AppContext::global();
    let host_ctx = ctx.plugin_host().wasm_host_ctx();
    let running = match crate::utils::session_gateway::running_views(host_ctx).await {
        Ok(reply) => reply
            .get("sessions")
            .and_then(|s| s.as_array())
            .cloned()
            .unwrap_or_else(|| {
                tracing::warn!(
                    error = %reply,
                    "window close payload: reply missing sessions array, fallback to empty list"
                );
                Vec::new()
            }),
        Err(e) => {
            tracing::warn!(
                error = %e,
                "window close payload: plugin running list unavailable, fallback to empty list"
            );
            Vec::new()
        }
    };

    tracing::info!(
        count = running.len(),
        "Window close requested with {} running session(s), emitting to frontend",
        running.len()
    );

    if let Err(e) = app_handle.emit(constants::WINDOW_CLOSE_REQUESTED, &running) {
        tracing::error!(error = %e, "Failed to emit window-close-requested");
    }
}

/// 隐藏主窗口（进程与系统托盘继续存活）
fn hide_main_window(app_handle: &tauri::AppHandle) {
    let Some(window) = app_handle.get_webview_window("main") else {
        tracing::warn!("main window not found; cannot hide to tray");
        return;
    };
    if let Err(e) = window.hide() {
        tracing::warn!(error = %e, "Failed to hide main window to tray");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn running_apps_always_confirm_before_any_close() {
        for behavior in [CloseBehavior::Ask, CloseBehavior::Quit, CloseBehavior::Tray] {
            assert_eq!(
                decide_close_intent(true, behavior, false),
                CloseIntent::ConfirmRunningApps,
                "有应用运行时不能因偏好静默退出（behavior={behavior:?}）"
            );
            assert_eq!(
                decide_close_intent(true, behavior, true),
                CloseIntent::ConfirmRunningApps,
                "托盘退出在有应用运行时同样先确认（behavior={behavior:?}）"
            );
        }
    }

    #[test]
    fn no_apps_follows_saved_behavior() {
        assert_eq!(decide_close_intent(false, CloseBehavior::Ask, false), CloseIntent::Ask);
        assert_eq!(
            decide_close_intent(false, CloseBehavior::Quit, false),
            CloseIntent::Quit
        );
        assert_eq!(
            decide_close_intent(false, CloseBehavior::Tray, false),
            CloseIntent::HideToTray
        );
    }

    #[test]
    fn tray_quit_overrides_tray_behavior() {
        assert_eq!(
            decide_close_intent(false, CloseBehavior::Tray, true),
            CloseIntent::Quit,
            "托盘菜单「退出」不能退化成隐藏窗口"
        );
        assert_eq!(
            decide_close_intent(false, CloseBehavior::Ask, true),
            CloseIntent::Quit,
            "托盘菜单「退出」不再弹关闭方式选择"
        );
    }
}
