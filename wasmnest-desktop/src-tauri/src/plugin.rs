//! 宿主侧插件能力面：能力域端口 adapter 与宿主侧能力实现
//!
//! **为什么存在这个目录**：
//! 内核只留「应用无关的通用引擎」；能力域实现搬进 `packages/` 的能力 crate 后，
//! 剩下**宿主侧那一半**（端口 adapter / 强制引用行 / 白名单条目 / 生命周期接线）
//! 一律落在本目录——每个域一个文件，几样东西**同处**，避免「注册在 A、装配在 B」
//! 的静默漂移。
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
//! 本目录 `notify.rs`。

pub mod api_bridge;
pub mod api_call;
pub mod app;
/// 应用前端挂载包目录的宿主事实（壳装载 app 整包的路径真源）
pub mod assets;
/// 音频采集（host-audio）能力域端口 adapter 与装配自报
pub mod audio;
pub mod auth;
pub mod bindings;
/// 浏览器渲染（host-browser 能力域端口 adapter + 装配自报）
pub mod browser;
/// 宿主侧窄口适配器（T10；`bootstrap/run.rs` 在**生产装配**里注入
/// `HostStorageParts`，故本模块不得门控——release 也要编入）
pub mod host_adapters;
/// 宿主应用句柄登记（T10）
pub mod host_app;
/// 宿主侧测试上下文构造（T09；仅 dev/test 构建）
#[cfg(any(test, debug_assertions))]
pub mod test_ctx;

/// 剪贴板（共享域契约 `host-clipboard` 的桌面实现）
pub mod clipboard;
pub mod connection;
pub mod crypto;
/// 开发模式插件产物监听（notify + 前端 dev-reload 事件）：平台驱动住宿主
#[cfg(debug_assertions)]
pub mod dev_watcher;
pub mod fs;
/// 桌面 guest 事件派发器：`events` 导出的调用契约面
pub mod guest_events;
/// 宿主端事实（平台标识 / 入站服务器端口）——wasm-core 单形态收口后从内核迁出的
/// 端差异实现（内核只持 `HostFactsPort` 端口词汇）
pub mod host_facts;
pub mod http;
/// 外部应用包安装的选取与识别（原生对话框 + peek 应用 id；安装本体在 api_bridge 凭证门内）
pub mod install_picker;
/// 宿主侧插件生命周期编排层（与移动端 PluginManager 同构；2026-10-17 lifecycle-sync）
pub mod lifecycle;
pub mod mdns;
/// 通知（共享域契约 `host-notify` 的桌面实现；2026-10-13 自 events.rs 统一迁来）
pub mod notify;
pub mod peer;
/// 对等网络上下文装配端口的宿主侧登记（provider 捕获本端句柄；核心零 `PeerCtx` 类型）
pub mod peer_ctx;
pub mod platform;
/// 平台选择器（`host-platform.pick-*` 的桌面实现：原生对话框）——与 `host_facts`
/// 同批从内核迁出的端差异实现（内核只持 `PlatformPickerPort` 端口词汇）
pub mod platform_picker;
pub mod process;
pub mod pty;
/// 应用作用域服务租约的宿主侧 acquire 薄壳（endpoint 注册 → net.transport）
pub mod services;
pub mod task;
pub mod timer;
/// 内网穿透（`host-tunnel`）：端口 adapter + 对等面启动器 + 装配自报
pub mod tunnel;
pub mod ws;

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
