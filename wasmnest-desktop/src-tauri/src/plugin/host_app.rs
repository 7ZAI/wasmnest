//! 宿主应用句柄的进程级登记（T10 / issue #30）
//!
//! 核心不再暴露 `AppHandle` 访问器：桌面宿主在启动装配时把本端句柄登记一次，
//! 宿主域 adapter 经 [`CtxAppHandle`] 扩展 trait 取用（返回 `'static` 引用，
//! 不跨核心边界、不需要 `as_any` 下转型）。
//!
//! 无头/单测未登记 → `None`：各调用点保持既有「无头降级/拒绝」语义。

use std::sync::{Arc, OnceLock};

/// 进程级唯一应用句柄（装配期登记；单例由宿主生命周期保证）
static APP_HANDLE: OnceLock<Arc<tauri::AppHandle>> = OnceLock::new();

/// 登记本端句柄（重复登记以第一次为准；装配点 = `bootstrap::run`）
pub fn install(app: Arc<tauri::AppHandle>) {
    let _ = APP_HANDLE.set(app);
}

/// 当前句柄（未登记 = 无头/单测）
pub fn get() -> Option<&'static Arc<tauri::AppHandle>> {
    APP_HANDLE.get()
}

/// 宿主域 adapter 的取用面：`ctx.app_handle()`（与旧内核访问器同名，零改动迁移）
pub trait CtxAppHandle {
    fn app_handle(&self) -> Option<&'static Arc<tauri::AppHandle>>;
}

impl CtxAppHandle for wasmnest_wasm_core::host_api::WasmHostContext {
    fn app_handle(&self) -> Option<&'static Arc<tauri::AppHandle>> {
        get()
    }
}
