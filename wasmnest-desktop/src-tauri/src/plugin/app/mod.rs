//! 应用生命周期与装配（桌面宿主）
//!
//! - `lifecycle` —— 生命周期编排层（与移动端 `PluginManager` 同构；命令面与编排同处）
//! - `services` —— 应用作用域服务租约薄壳（endpoint 注册 → net.transport）
//! - `assets` —— 应用前端挂载包目录的宿主事实（壳装载 app 整包的路径真源）
//! - `dev_watcher` —— 开发模式产物监听（notify + 前端 dev-reload；debug-only）

pub mod assets;
#[cfg(debug_assertions)]
pub mod dev_watcher;
pub mod lifecycle;
pub mod services;
