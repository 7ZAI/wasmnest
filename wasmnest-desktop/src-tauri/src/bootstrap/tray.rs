//! 系统托盘装配（显示 / 隐藏 / 退出）
//!
//! 从模块入口拆出；由 `run` 的 setup 闭包调用，仅对 bootstrap 组合根可见。
//!
//! Linux 的托盘点击依赖 `tray-icon` 的 ksni（StatusNotifierItem）后端：默认
//! libappindicator 后端不派发任何点击事件，只提供右键菜单。点击事件到达后统一
//! 显示并聚焦主窗口（Windows 同时支持 Click / DoubleClick）。

use crate::Result;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::Manager;

/// 托盘「退出」请求标记：本次 `CloseRequested` 跳过「后台运行」偏好，按直接退出处理
pub(super) static TRAY_QUIT_REQUESTED: AtomicBool = AtomicBool::new(false);

/// 装配托盘菜单：显示 / 隐藏主窗口、退出宿主
///
/// 退出项先走窗口关闭（触发 `CloseRequested` → 生命周期钩子 → 确认弹窗），
/// 只有主窗口不存在时才直接 `app.exit(0)`——托盘退出不能绕过优雅关闭流程。
pub(super) fn setup_tray(app: &tauri::AppHandle) -> Result<()> {
    use tauri::{
        menu::{Menu, MenuItem},
        tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    };

    let show_item = MenuItem::with_id(app, "show", "显示窗口", true, None::<&str>)?;
    let hide_item = MenuItem::with_id(app, "hide", "隐藏窗口", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;

    let menu = Menu::with_items(app, &[&show_item, &hide_item, &quit_item])?;

    let _tray = TrayIconBuilder::new()
        .icon(app.default_window_icon().unwrap().clone())
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
            "hide" => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.hide();
                }
            }
            "quit" => {
                // 尝试关闭主窗口（触发 CloseRequested → 生命周期钩子 → 确认弹窗）；
                // 窗口已隐藏时先显示再关闭。标记来源：本次是明确退出，
                // 避免被「后台运行」偏好拦成隐藏。
                if let Some(window) = app.get_webview_window("main") {
                    TRAY_QUIT_REQUESTED.store(true, Ordering::SeqCst);
                    let _ = window.show();
                    let _ = window.set_focus();
                    let _ = window.close();
                } else {
                    // 无窗口时直接退出
                    app.exit(0);
                }
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            // 左键单击显示窗口；Windows 额外提供双击事件（Linux KSNI 只有 Activate，
            // 双击会至少触发一次左键激活，同样落到本分支）。
            let show_window = matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            );
            if show_window {
                let app = tray.app_handle();
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
        })
        .build(app)?;

    tracing::info!("System tray initialized");
    Ok(())
}
