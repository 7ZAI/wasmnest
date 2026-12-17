//! 宿主侧插件能力面：应用生命周期编排 + 能力域接线 + 命令面
//!
//! **为什么存在这个目录**：
//! 内核只留「应用无关的通用引擎」；能力域实现搬进 `packages/` 的能力 crate 后，
//! 剩下**宿主侧那一半**（端口 adapter / 强制引用行 / 白名单条目 / 生命周期接线）
//! 一律落在本目录——每个域一个文件，几样东西**同处**，避免「注册在 A、装配在 B」
//! 的静默漂移。
//!
//! **二级分层**（2026-12-17 按性质拆分，与移动端 `plugin/host_domains` +
//! `plugin/manager` 对齐）：
//! - [`app`] —— 应用生命周期编排与装配（lifecycle / services / assets / dev_watcher）；
//! - [`domains`] —— 能力域宿主接线（端口 adapter + WIT impl，每域一文件）；
//! - [`commands`] —— 前端 invoke 命令面（原 `api_bridge.rs` 按域拆分）；
//! - [`host`] —— 宿主平台缝（句柄 / 事实 / 选择器 / provider 登记）；
//! - 本层根 —— WIT 绑定（[`bindings`]）、guest 事件派发（[`guest_events`]）、
//!   测试上下文（[`test_ctx`]）。
//!
//! 接线口径（host-kit 装配自报面）：
//!
//! - [`wasmnest_host_kit::expect_host_module`]：把本域写进能力模块白名单（与强制
//!   引用行同处；漏一处 ⇒ 装载期 unlisted / missing 方向显性点名）；
//! - `use <crate> as _;`：把该 crate 的 `inventory` 自报静态链进最终二进制；
//! - [`wasmnest_host_kit::submit_domain_ports_installer`]：声明本域的端口装配器，
//!   内核装配链（`install_capability_domain_ports`）在任何插件实例化**之前**遍历调用。
//!
//! 各域形态：pty / http / ws / peer / mdns 是端口 adapter；auth / crypto / task /
//! process / app / timer / connection / api_call 是宿主直连绑定（WIT impl + 域函数
//! 同处；api_call 只做薄转发，编排留内核）；fs / platform / notify 是桌面扩展切片
//! （交集接口拆出桌面独有函数为新 interface：host-fs-desktop /
//! host-platform-desktop）。abi-form 是 guest 导出，SDK 宏 + 宿主 verify_abi 消费，
//! 宿主无实现；实现本体除 fs 三函数（内核 `host_api/fs.rs` 提 pub 双消费者机制）外
//! 随域走宿主。2026-10-13 通知功能统一后：
//! `host-events-desktop` 退役，`notify` 归共享域契约 `host-notify`，桌面实现落
//! `domains/notify.rs`。

pub mod app;
pub mod bindings;
pub mod commands;
pub mod domains;
/// 桌面 guest 事件派发器：`events` 导出的调用契约面
pub mod guest_events;
pub mod host;
/// 宿主侧测试上下文构造（T09；仅 dev/test 构建）
#[cfg(any(test, debug_assertions))]
pub mod test_ctx;

/// 宿主面凭证门（管理类命令只认宿主前端凭证）
///
/// 应用前端与宿主**同 webview、共享同一 Tauri IPC**，所以「命令不带凭证」等价于
/// 「任意应用可调用」——宿主 UI 职权（启停 / 自启 / 界面租约 / 全局设置）必须只认
/// 宿主凭证（2026-11-02 补齐）。失败 fail-visible：**不**降级成「无凭证就
/// 按宿主处理」，否则门禁形同虚设。
pub(crate) fn require_host_frontend(
    plugin_host: &wasmnest_wasm_core::manager::host::PluginHost,
    webview_label: &str,
    credential: &str,
    command: &'static str,
) -> crate::Result<()> {
    plugin_host
        .frontend_channel()
        .require_host_identity(webview_label, credential, command)
        .map_err(|_| {
            tracing::warn!(
                command,
                webview = %webview_label,
                "宿主面命令拒绝了非宿主凭证调用"
            );
            crate::AppError::Plugin(format!("command '{command}' must be requested by the host frontend"))
        })
}
