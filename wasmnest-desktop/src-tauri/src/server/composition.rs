//! 宿主壳组合根
//!
//! `wasmnest_base::transport::serve_face` 只认 [`TransportFace`]，内核不再反向认识传输面。
//! 本文件是宿主侧**唯一**同时看见两个传输面的装配点（组合物豁免点的归宿）：
//! 两个面的 face 实现都已随面下沉进各自 crate，
//! 这里只剩「各把一条 face 交给 `serve_face`」的纯壳——谁都不认识谁，横向依赖在
//! 清单层面就不成立。
//!
//! **两个端口**：HTTP 面与 WebSocket 面各起一个 Actix 服务器实例，各监听自己的
//! 端口（`network.port` / `network.ws_port`）。对等面（隧道 `kind=http` 后端）是唯一
//! 的多 face 组合：一个 loopback 入口同时装配两面，见 [`transport_faces`]。
//!
//! 另含链路加密的启动薄壳：`wasmnest-server-link-crypto` 不认识 `tauri::AppHandle`
//! 与宿主 `Database`，数据目录与主库连接在此解析后传入。
//!
//! **端口注册表的唯一装配点**：`install_server_ports` 是
//! 进程内**唯一**调 `wasmnest_base::ports::init` 的函数——GUI bootstrap
//! （`lib.rs` setup）与无头 harness（`wasmnest-test/cross-end-tests` 的 `desktop_ctx`）都走它。
//! 曾出现过「只有 GUI 装配、无头 rig 不装配」的分裂，症状是网关
//! `ports::get() == None` 判 `PassThrough`，插件注册的全部宿主别名一律 404
//! 无头 rig 与 GUI 的同装配不变量由 `wasmnest-test/cross-end-tests` 的
//! `rig_assembles_the_same_server_ports_face_as_gui_boot` 钉住。

use std::sync::Arc;
use wasmnest_base::config::NetworkConfig;
use wasmnest_base::transport::TransportFace;

use crate::db::Database;

// ==================== 端口注册表装配 ====================

/// 装配全局 server 端口（宿主壳实现注入进 `wasmnest_base::ports`）
///
/// 无头 / 单测装配面（无 `AppHandle`）：路径面回退 `AppContext::try_global()`，
/// 总线面 late-bound（见 [`crate::server::ports_impl::assemble`]）。
///
/// 幂等语义沿用 `ports::init`：重复装配 panic（装配点唯一，重复即装配面分裂）。
pub fn install_server_ports() {
    install_server_ports_with(None);
}

/// 装配全局 server 端口并带上宿主句柄（GUI bootstrap 调用）
///
/// 句柄直取给路径面：端口**可能早于 `AppContext` 注册**被装配——插件激活发生在
/// `PluginHost::new` 内部（激活期 guest 立刻调 `host-*` 原语），而组合根在其返回后
/// 才注册 `AppContext`。只靠全局取句柄会让这段窗口内的路径解析恒定失败
/// （2026-10-07 实机：file-transfer 的 `host-peer.start-node` 落在窗口内，
/// peer 节点起不来 → 桌面端不广播 → 移动端发现不到桌面）。
///
/// 仍然保留 late-bound 的总线面：真实总线在 `PluginHost` 构造时创建，早于端口装配
/// 但晚于部分端口使用方，钉死会指向占位总线。
pub fn install_server_ports_with(app_handle: Option<Arc<tauri::AppHandle>>) {
    wasmnest_base::ports::init(crate::server::ports_impl::assemble(app_handle));
}

// ==================== 传输面装配 ====================

/// HTTP 面的 face（公开面：自己的监听端口）
pub fn http_transport_face() -> Arc<dyn TransportFace> {
    Arc::new(wasmnest_server_http::HttpTransportFace)
}

/// WebSocket 面的 face（公开面：自己的监听端口，不挂在 HTTP 端口上）
pub fn websocket_transport_face() -> Arc<dyn TransportFace> {
    Arc::new(wasmnest_server_websocket::WebSocketTransportFace)
}

/// 对等面装配的 faces（顺序 = actix 中间件由外向内；http 的 `TrafficFilter` 落在最内层）
///
/// 只给内网穿透的 loopback 入口用：隧道的 `kind=http` 后端是一个入口，
/// 同一入口必须同时承载 HTTP 与 WS（客户端按同一个逻辑端口接入）。
pub fn transport_faces() -> Vec<Arc<dyn TransportFace>> {
    vec![http_transport_face(), websocket_transport_face()]
}

/// 插件是否已注册传输面端点（HTTP 或 WS 任一）
///
/// 端点注册表按面分离（http `registry` / ws `endpoint`），组合根之外不得同时认识
/// 两个面；端点事实统一经本函数查询。
pub fn plugin_has_endpoints(plugin_id: &str) -> bool {
    wasmnest_server_http::registry::count_by_owner(plugin_id) > 0
        || wasmnest_server_websocket::endpoint::count_by_owner(plugin_id) > 0
}

/// 启动 HTTP 面的服务器（只装配 HTTP 面，只监听 `port`）
///
/// 返回 `ServerHandle` 用于优雅停机；调用方通过 oneshot channel 取 handle，
/// 然后继续 await server 保持运行。
pub async fn start_http_server(
    port: u16,
    config: &NetworkConfig,
) -> std::io::Result<(
    actix_web::dev::ServerHandle,
    impl std::future::Future<Output = std::io::Result<()>>,
)> {
    wasmnest_base::transport::serve_face(port, config, http_transport_face()).await
}

/// 启动 WebSocket 面的服务器（只装配 WS 面，只监听 `ws_port`）
///
/// 与 [`start_http_server`] 是两个独立实例：WS 面不依赖 HTTP 面是否启动，
/// 也不与它共用端口。
pub async fn start_websocket_server(
    ws_port: u16,
    config: &NetworkConfig,
) -> std::io::Result<(
    actix_web::dev::ServerHandle,
    impl std::future::Future<Output = std::io::Result<()>>,
)> {
    wasmnest_base::transport::serve_face(ws_port, config, websocket_transport_face()).await
}

// ==================== 链路加密启动装配 ====================

/// 启动期链路加密装配薄壳：解析应用数据目录与主库连接后交加密域
///
/// 必须在 `supervisor.start` 之前完成：第一条流量就要按应用策略裁决。
/// 数据目录解析失败 = 建不出链路身份，本启动期加密不可用（`required` 策略由
/// 核心逐条 error 留痕并按明文执行）；静默换钥比不可用更糟，故直接报错，
/// 不阻断宿主启动。
pub async fn init_link_crypto_at_startup(app_handle: &tauri::AppHandle) {
    use tauri::Manager;

    let dir = app_handle.path().app_data_dir();
    let db = app_handle.state::<Arc<std::sync::Mutex<Database>>>();
    let guard = db.lock().unwrap_or_else(|e| {
        tracing::error!("main db lock poisoned; recovering inner guard for link crypto init");
        e.into_inner()
    });

    match dir {
        Ok(dir) => wasmnest_server_link_crypto::init_at_startup(&dir, guard.conn()),
        Err(e) => tracing::error!("app data dir unavailable ({e}), link crypto stays off this boot"),
    }
}

/// 命令层链路身份指纹薄壳：core 只接数据目录，`AppHandle` → 目录解析留在宿主
pub fn link_crypto_identity_fingerprint(app_handle: &tauri::AppHandle) -> crate::Result<String> {
    use tauri::Manager;
    let dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| crate::AppError::Internal(format!("app data dir unavailable for link identity: {e}")))?;
    wasmnest_server_link_crypto::ensure_identity_fingerprint(&dir)
}
