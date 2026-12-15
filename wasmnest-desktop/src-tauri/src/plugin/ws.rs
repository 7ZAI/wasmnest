//! host-websocket 宿主侧适配器（能力域端口 `WsPorts` 的宿主实现 + 装配自报）
//!
//! 域机制（15 条 `host-websocket` 原语 + 出站连接 / 服务端端点 / 在线客户端三面）在
//! `wasmnest-server-websocket`；本文件是**宿主侧的另一半**——整文件迁自内核
//! `host_api/ws.rs`（原文件已删除）。
//!
//! 四件同处（与 pty / mdns / peer 样板一致）：端口实现 / `install` 装配自报 / 白名单声明 +
//! 强制引用行 / 装配器静态。
//!
//! ## 两种构造（与 pty/mdns/peer 不同的地方）
//!
//! - [`HostWsPorts::from_ctx`] / [`HostWsPorts::from_erased`]：**完整端口**（权限门走
//!   宿主 `PermissionManager`）——生产路径，开机装配用；
//! - [`HostWsPorts::from_bus`]：**帧投递专用窄端口**（只绑总线、无权限管理器 ⇒ 权限门
//!   恒拒，fail-safe）——供「只拿到总线」的调用点使用（`bus::HostBusPort` 的帧回灌路径
//!   与端点登记）。这条构造是**总线侧 plumbing**，随本 adapter 一并住宿主。
//!
//! ## 哪些机制**刻意留在宿主**（允许保留的薄壳）
//!
//! - **权限门**：复用 wasm-core 的 `host_api::check_permission`（同一份 PermissionManager、
//!   同一条拒绝 warn 路径）；
//! - **消息总线**：`publish` / 帧回灌的订阅方隔离与投递任务派生都是总线裁决；
//! - **同步↔异步桥**：`runtime_util::block_on_async`（ambient runtime + actix
//!   current_thread 自锁规避都是实测产物，能力域不得复制第二份）。
//!
//! ## 端口句柄的形态
//!
//! 完整端口持擦除后的 `Option<Arc<dyn HostPorts>>`（host-kit 只能命名它），权限判定时
//! [`downcast_host`] 还原 `WasmHostContext`；类型不符即 panic（装配期编程错误，
//! fail-visible）。与 pty / mdns / peer 同形。

use std::any::Any;
use std::sync::Arc;

use wasmnest_base::ports::BusPort;
use wasmnest_host_kit::ports::{downcast_host, HostPorts};
use wasmnest_host_kit::{HostModule, HostModuleDesc, ModuleEntry, WasmPluginState};
use wasmnest_server_websocket::plugin_binding::ports::{BoxedBlocked, FrameDispatch, WsFrameTarget, WsPorts};
use wasmnest_ws_client_engine::ports::{BoxedTask, ReconnectPolicy, WsClientPorts, WsTask};

use wasmnest_wasm_core::bus::{HostBusPort, MessageBus, WsFrameDispatch};
use wasmnest_wasm_core::host_api::check_permission;
use wasmnest_wasm_core::host_api::context::WasmHostContext;

use crate::plugin::bindings::wasmnest;

// 能力模块白名单条目与强制引用行**必须同处**（本文件），两者不漂移——漏引用 ⇒
// 该 crate 的 inventory 自报静态不进最终二进制（装载期 missing 方向点名）；漏白名单
// ⇒ unlisted 方向点名。判据：白名单条目与强制引用行必须同处，漏一处即装载期点名。
wasmnest_host_kit::expect_host_module!(wasmnest_server_websocket::plugin_binding::MODULE_NAME);
use wasmnest_server_websocket as _;

/// 端口的宿主实现
pub struct HostWsPorts {
    /// 插件消息总线（状态事件发布 + `events-ws` 帧投递的 dispatcher 来源）
    bus: Arc<MessageBus>,
    /// 宿主上下文（擦除形态；权限判定时向下转型；`from_bus` 构造下为 `None` ⇒ 权限门恒拒）
    ctx: Option<Arc<dyn HostPorts>>,
}

impl HostWsPorts {
    /// 完整端口（测试 / 同进程调用点）：从**具体**宿主上下文构造（零转型成本在构造侧）
    pub fn from_ctx(ctx: Arc<WasmHostContext>) -> Self {
        let bus = ctx.message_bus().clone();
        Self { bus, ctx: Some(ctx) }
    }

    /// 完整端口（装配路径）：从**擦除后的**宿主上下文构造
    ///
    /// 装配回调只拿得到 `Arc<dyn HostPorts>`（host-kit 的类型擦除通道），故总线在构造期
    /// 向下转型取一次，权限判定留给 [`HostWsPorts::check_permission`] 每次调用转型。
    pub fn from_erased(host: Arc<dyn HostPorts>) -> Self {
        let bus = downcast_host::<WasmHostContext>(host.as_ref()).message_bus().clone();
        Self { bus, ctx: Some(host) }
    }

    /// 帧投递专用窄端口：只绑定总线，无权限管理器（权限门恒拒，fail-safe）
    ///
    /// 供「只拿到总线」的调用点使用：`bus::HostBusPort` 的帧回灌路径与内核端点登记。
    pub fn from_bus(bus: Arc<MessageBus>) -> Self {
        Self { bus, ctx: None }
    }
}

/// 端点帧出口工厂（装配期由本域登记到 server 端口面）。
///
/// server 只消费中立 trait `EndpointFrameSink`，不认识本域 `WsPorts` 类型；
/// 出口按**当下的**总线现造（late-bound 总线要求出口与总线同源）。
pub fn endpoint_frame_sink_factory() -> crate::server::ports_impl::FrameSinkFactory {
    Arc::new(|bus| {
        wasmnest_server_websocket::plugin_binding::endpoint_frame_sink(Arc::new(HostWsPorts::from_bus(Arc::clone(bus))))
    })
}

impl WsPorts for HostWsPorts {
    fn check_permission(&self, plugin_id: &str, permission: &str, api: &str) -> bool {
        // 权限门留宿主（安全闸门——闸门不应可插拔）。复用 wasm-core 的
        // `host_api::check_permission`：同一份 PermissionManager、同一条拒绝 warn 路径。
        let Some(host) = self.ctx.as_ref() else {
            // 无权限管理器上下文（帧投递专用窄端口）⇒ 拒绝。拿不到权限管理器就不放行
            //（fail-safe，与既有 check_permission 的无上下文分支同向）。
            return false;
        };
        check_permission(
            downcast_host::<WasmHostContext>(host.as_ref()),
            plugin_id,
            permission,
            api,
        )
    }

    fn publish(&self, topic: &str, payload: serde_json::Value) {
        // sender 恒为 `"host"`（与迁移前 `publish_ws` 逐字一致：宿主是事件源，
        // 订阅侧按精确 topic 分发）
        self.bus.publish(topic, "host", payload);
    }

    fn bus_port(&self) -> Arc<dyn BusPort> {
        // 端点登记的总线端口：帧投递侧用**绑定到本总线**的窄出口（无权限管理器）。
        // 内核只认中立 trait `EndpointFrameSink`（issue #17），本域把端口包装成它。
        Arc::new(HostBusPort::new(
            Arc::clone(&self.bus),
            wasmnest_server_websocket::plugin_binding::endpoint_frame_sink(Arc::new(Self::from_bus(Arc::clone(
                &self.bus,
            )))),
        ))
    }

    fn dispatch_frame(
        &self,
        plugin_id: &str,
        target: WsFrameTarget<'_>,
        kind: &str,
        payload: Vec<u8>,
    ) -> FrameDispatch {
        // `events-ws` 帧回灌不经 topic 订阅，直接按属主寻址投给插件实例
        //（`MessageBus::dispatcher` 的唯一非总线消费者）。
        let Some(dispatcher) = block_on_dispatcher(&self.bus) else {
            return FrameDispatch::Unavailable;
        };
        let frame = match target {
            WsFrameTarget::Client(handle) => WsFrameDispatch::Client {
                handle: handle.to_string(),
                kind: kind.to_string(),
                payload,
            },
            WsFrameTarget::EndpointClient { endpoint_id, client_id } => WsFrameDispatch::EndpointClient {
                endpoint_id: endpoint_id.to_string(),
                client_id: client_id.to_string(),
                kind: kind.to_string(),
                payload,
            },
        };
        match dispatcher.dispatch_ws_frame(plugin_id, &frame) {
            Ok(true) => FrameDispatch::Delivered,
            Ok(false) => FrameDispatch::NotExported,
            Err(e) => FrameDispatch::Failed(e.to_string()),
        }
    }

    fn block_on_any(&self, fut: BoxedBlocked) -> Box<dyn Any + Send> {
        // 复用宿主唯一的同步↔异步桥（`block_on_async`，重入安全，避免嵌套 block_on 死锁）
        wasmnest_wasm_core::runtime_util::block_on_async(fut)
    }
}

/// 取当前注入的投递器（未注入 = 两阶段初始化中间态 → `None`，不 panic）
///
/// `MessageBus::dispatcher` 是 `async` 方法（`RwLock` 读），而能力域的 `dispatch_frame`
/// 是同步端口方法 ⇒ 走宿主同一个桥读一次。
fn block_on_dispatcher(bus: &Arc<MessageBus>) -> Option<Arc<dyn wasmnest_wasm_core::bus::MessageDispatcher>> {
    wasmnest_wasm_core::runtime_util::block_on_async(async move { bus.dispatcher().await })
}

/// 装配回调（host-kit 自报）：开机期装本域端口
///
/// **两处登记**（各登一份等价对象，行为一致）：
/// - **实例级** `WasmHostContext::set_domain_ports`：供插件实例经
///   `wasmnest_host_kit::ports::HostPorts::domain_ports` 取回，使端口与**本实例的**
///   权限管理器 / 消息总线绑定（多上下文场景下不会读到别人的总线）；
/// - **进程级** `wasmnest_server_websocket::plugin_binding::install_ports`：供插件实例
///   之外的非实例路径（停用回收转发）使用。
///
/// **必须早于任何插件激活**（激活发生在 `PluginHost::new` 内部）——内核装配链
/// （`install_capability_domain_ports`）遍历自报表时调用；guest 一调 `host-websocket`
/// 原语就取端口，取不到直接 panic（fail-visible）。
fn install(host: Arc<dyn HostPorts>) {
    let ctx = downcast_host::<WasmHostContext>(host.as_ref());
    // 进程级端点帧出口工厂：server 组合根只消费中立 trait，不认识本域端口类型。
    // 幂等（多实例装配保留第一份等价工厂）；登记时机早于任何插件激活与帧投递。
    crate::server::ports_impl::set_frame_sink_factory(endpoint_frame_sink_factory());
    // 端口对象持一份引用（`ctx` 的向下转型借用仍在用 host，故不移动它）
    let ports: Arc<dyn WsPorts> = Arc::new(HostWsPorts::from_erased(Arc::clone(&host)));
    ctx.set_domain_ports(wasmnest_server_websocket::plugin_binding::PORTS_KEY, Arc::clone(&ports));
    wasmnest_server_websocket::plugin_binding::install_ports(ports);
}

/// 端口装配器静态（与白名单条目 / 强制引用行同处；内核装配链遍历本自报表）
pub static WS_PORTS_INSTALLER: wasmnest_host_kit::DomainPortsInstaller = wasmnest_host_kit::DomainPortsInstaller {
    name: wasmnest_server_websocket::plugin_binding::MODULE_NAME,
    install,
};

wasmnest_host_kit::submit_domain_ports_installer!(WS_PORTS_INSTALLER);

/// 回收某插件的全部 WS 资源（显式回收入口 / 测试用）
///
/// 两侧一并回收：入站端点与在线客户端（`server-websocket`）+ 出站客户端连接
/// （`ws-client-engine`）。**停用回收的常规路径已走各自的自报钩子**
/// （服务端 `server-websocket::plugin_binding::HOOKS`、客户端本文件
/// `WS_CLIENT_PURGE_HOOKS`），本函数供显式入口与测试复用（幂等）。
pub fn purge_for_plugin(plugin_id: &str) -> usize {
    let ingress = wasmnest_server_websocket::plugin_binding::purge_for_plugin(
        plugin_id,
        &wasmnest_server_websocket::plugin_binding::ports::ports(),
    );
    let egress = wasmnest_ws_client_engine::engine::purge_for_plugin(plugin_id);
    ingress + egress
}

// ==================== 声明端点激活钩子（#32） ====================

/// 激活成功期：登记 manifest 声明的 WS 端点（生命周期随激活）
///
/// 核心在激活成功分支只做权限门 + 声明下发；本函数完成端点表登记。路径 / 认证
/// 档位非法时保持既有 `warn!` + 跳过（不阻断激活，端点不可达）；`ws:server`
/// 权限门在核心与本函数各校验一次（同一份 `PermissionManager`，双保险）。
fn register_declared_ws_endpoints(host: &dyn HostPorts, plugin_id: &str, declarations_json: &str) {
    let ctx = downcast_host::<WasmHostContext>(host);
    if !check_permission(
        ctx,
        plugin_id,
        wasmnest_wasm_core::permission::PERMISSION_WS_SERVER,
        "host-websocket.register-endpoint",
    ) {
        tracing::warn!(
            plugin_id = %plugin_id,
            "manifest declared ws endpoints skipped: missing ws:server permission"
        );
        return;
    }
    let endpoints: Vec<wasmnest_wasm_core::manifest::WsEndpointContribution> =
        match serde_json::from_str(declarations_json) {
            Ok(endpoints) => endpoints,
            Err(error) => {
                tracing::error!(
                    plugin_id = %plugin_id,
                    error = %error,
                    "manifest declared ws endpoints payload is not valid; not registered"
                );
                return;
            }
        };

    // 端点登记的总线端口：帧投递侧必须绑定本实例总线（多上下文不串）。
    let bus_port = HostWsPorts::from_bus(ctx.message_bus().clone()).bus_port();
    use wasmnest_server_websocket::wire::EndpointAuth;
    for endpoint in &endpoints {
        let path = endpoint.path().trim();
        if path.is_empty()
            || path.contains('/')
            || path.contains('.')
            || path.chars().count() > wasmnest_base::constants::PLUGIN_WS_ENDPOINT_PATH_MAX_LEN
        {
            tracing::warn!(
                plugin_id = %plugin_id,
                declared = %endpoint.path(),
                "manifest declared ws endpoint path invalid, endpoint not registered (unreachable by design)"
            );
            continue;
        }
        let auth = match EndpointAuth::parse_with(endpoint.auth_raw(), EndpointAuth::None) {
            Ok(auth) => auth,
            Err(error) => {
                tracing::warn!(
                    plugin_id = %plugin_id,
                    declared = %endpoint.path(),
                    error = %error,
                    "manifest declared ws endpoint has invalid auth, not registered"
                );
                continue;
            }
        };
        match wasmnest_server_websocket::endpoint::register(plugin_id, path, auth, None, None, Arc::clone(&bus_port)) {
            Ok(entry) => tracing::info!(
                plugin_id = %plugin_id,
                endpoint_id = %entry.endpoint_id,
                mount_path = %entry.mount_path,
                auth = auth.as_str(),
                "manifest-declared ws endpoint registered"
            ),
            Err(error) => tracing::warn!(
                plugin_id = %plugin_id,
                declared = %endpoint.path(),
                error = %error,
                "plugin ws endpoint registration failed"
            ),
        }
    }
}

/// 声明端点激活钩子：与 server-websocket 的停用回收 `HOOKS` 分名（后者只管 purge）
static WS_DECLARED_ENDPOINTS_HOOKS: wasmnest_host_kit::DomainHooks = wasmnest_host_kit::DomainHooks {
    name: "ws-declared-endpoints",
    on_manifest_load: None,
    on_plugin_activate: Some(register_declared_ws_endpoints),
    on_plugin_purge: None,
};

wasmnest_host_kit::submit_hooks!(WS_DECLARED_ENDPOINTS_HOOKS);

// ==================== host-websocket-server（桌面扩展：WIT 绑定 + 模块自报） ====================
//
// `host-websocket-server`（桌面服务端域，入站端点 10 函数）的
// WIT 声明归桌面 `wit-src/cap-ws.wit`（world `cap-ws-server`，T-02 落位），`impl Host`
// 与模块自报落本文件。域引擎 API（端点表 / 连接通道 / 属主仲裁 / 回收）
// 仍住 `wasmnest-server-websocket`——被服务器自身（`conn` / `websocket_manager` /
// 路由）与 `ws_e2e` 消费，是服务器引擎基础设施。

wasmnest_host_kit::expect_host_module!(WS_SERVER_MODULE_NAME);

/// 能力模块名（白名单键即装载期日志与错误文案里的模块名）
pub const WS_SERVER_MODULE_NAME: &str = "ws-server";

/// 本域提供的 WIT 接口（必须与桌面 wit-src 契约逐字一致；改错即 guest import 失配）
pub const WS_SERVER_MODULE_INTERFACES: &[&str] = &["wasmnest:ws-server@0.0.1/host-websocket-server"];

/// 本域的权限位（服务端域需 `ws:server`）
pub const WS_SERVER_MODULE_PERMISSIONS: &[&str] = &["ws:server"];

/// 能力模块描述符（只描述机制，禁带产品名词）
const WS_SERVER_DESC: HostModuleDesc = HostModuleDesc {
    name: WS_SERVER_MODULE_NAME,
    interfaces: WS_SERVER_MODULE_INTERFACES,
    permissions: WS_SERVER_MODULE_PERMISSIONS,
    abi_min: 14,
};

/// host-websocket-server 能力模块（桌面服务端域 10 函数）
pub struct WsServerModule;

impl HostModule for WsServerModule {
    fn desc(&self) -> HostModuleDesc {
        WS_SERVER_DESC
    }

    fn register(&self, linker: &mut wasmtime::component::Linker<WasmPluginState>) -> wasmtime::Result<()> {
        type HasSelf = wasmtime::component::HasSelf<WasmPluginState>;
        wasmnest::ws_server::host_websocket_server::add_to_linker::<WasmPluginState, HasSelf>(linker, |s| s)
    }
}

/// 静态单例（供 `inventory::submit!` 取址）
static WS_SERVER_MODULE: WsServerModule = WsServerModule;

inventory::submit! {
    ModuleEntry { module: &WS_SERVER_MODULE }
}

// ==================== host-websocket 客户端域（WIT 绑定 + 端口） ====================
//
// 出站客户端机制（连接表 / reader-writer / 心跳 / 重连 / 帧信封）整面在
// `wasmnest-ws-client-engine`；本段是桌面宿主的另一半——provider 侧 WIT 绑定
// （独立 world `cap-ws`，与移动宿主各绑一份、机制同源）与 `WsClientPorts` 端口
// 实现（权限门 / 总线条 / 运行时任务 / 全局退避）。

mod client_binding {
    //! 客户端 `host-websocket` 的 provider 侧绑定（world `cap-ws`）
    //!
    //! 与宿主全 world 的 `crate::plugin::bindings::wasmnest` 是**同名但不同类型**
    //! 的两份生成物：那个 world 的客户端 ws `Host` 不由桌面实现，本模块独立
    //! `add_to_linker` 注册同一个 interface —— 桌面只保留这一份注册点。
    wasmtime::component::bindgen!({
        path: "../../../wasmnest-lib/wasmnest-ws-client-engine/wit/ws.wit",
        world: "cap-ws",
        exports: { default: async },
    });
}

/// 客户端宿主端口：权限门快照 + 总线 + 运行时任务 + 全局退避
pub struct HostWsClientPorts {
    bus: Arc<MessageBus>,
    /// 宿主上下文（擦除形态；入站帧定向投递时还原 dispatcher）
    host: Arc<dyn HostPorts>,
    /// `ws:client` 权限快照（构造时向 PermissionManager 结算；引擎每次原语入口复问）
    permitted: bool,
}

impl HostWsClientPorts {
    /// 测试 / 同进程调用点：从具体宿主上下文构造客户端端口
    pub fn from_ctx(ctx: Arc<WasmHostContext>, plugin_id: &str) -> Arc<dyn WsClientPorts> {
        let host: Arc<dyn HostPorts> = ctx;
        Self::build(host, plugin_id)
    }

    fn from_state(state: &WasmPluginState) -> Arc<dyn WsClientPorts> {
        Self::build(state.host.clone(), &state.plugin_id)
    }

    fn build(host: Arc<dyn HostPorts>, plugin_id: &str) -> Arc<dyn WsClientPorts> {
        let ctx = downcast_host::<WasmHostContext>(host.as_ref());
        let bus = ctx.message_bus().clone();
        let permitted = check_permission(
            ctx,
            plugin_id,
            wasmnest_wasm_core::permission::PERMISSION_WS_CLIENT,
            "host_websocket",
        );
        Arc::new(Self { bus, host, permitted })
    }
}

/// 宿主运行时任务包装（tokio JoinHandle → 引擎 `WsTask`）
struct RuntimeTask(tokio::task::JoinHandle<()>);

impl WsTask for RuntimeTask {
    fn cancel(&self) {
        self.0.abort();
    }
}

/// 桌面退避策略（引擎仅在 config 声明 `auto-reconnect` 时使用）
///
/// 桌面插件当下不声明自动重连；策略仍需实现端口契约。指数退避 + 上限钳制，
/// 参数由引擎按宿主边界投影后传入。
struct DesktopReconnectPolicy {
    attempt: std::sync::atomic::AtomicU32,
    base_ms: u64,
    max_ms: u64,
}

#[async_trait::async_trait]
impl ReconnectPolicy for DesktopReconnectPolicy {
    async fn start(&self) -> Option<()> {
        Some(())
    }

    async fn get_delay(&self) -> std::time::Duration {
        let attempt = self.attempt.fetch_add(1, std::sync::atomic::Ordering::Relaxed).min(16);
        let delay = self.base_ms.saturating_mul(1u64 << attempt);
        std::time::Duration::from_millis(delay.min(self.max_ms))
    }

    async fn on_success(&self) {
        self.attempt.store(0, std::sync::atomic::Ordering::Relaxed);
    }
}

impl WsClientPorts for HostWsClientPorts {
    fn check_permission(&self, _plugin_id: &str) -> bool {
        self.permitted
    }

    fn global_token(&self) -> String {
        // 桌面无全局会话 token（jwt-auth 代发是移动端独有能力）
        String::new()
    }

    fn reconnect_bounds(&self) -> (u64, u64) {
        (1000, 60_000)
    }

    fn reconnect_policy(&self, _max_retries: u32, base_ms: u64, max_ms: u64) -> Box<dyn ReconnectPolicy> {
        Box::new(DesktopReconnectPolicy {
            attempt: std::sync::atomic::AtomicU32::new(0),
            base_ms,
            max_ms,
        })
    }

    fn publish(&self, topic: &str, payload: serde_json::Value) {
        self.bus.publish(topic, "host", payload);
    }

    fn publish_binary(&self, topic: &str, payload: Vec<u8>) {
        self.bus.publish_binary(topic, "host", payload);
    }

    /// 桌面 SDK 的私有命名空间是 `<owner>::ws:<event>`（`::` 分隔），
    /// 与引擎默认的移动形状不同；topic 形状由宿主总线契约决定，经端口注入。
    fn event_topic(&self, plugin_id: &str, event: &str) -> String {
        wasmnest_server_websocket::wire::owned_topic(plugin_id, event)
    }

    /// 入站帧 topic 与事件 topic 同源（桌面 SDK 的二进制 topic 形状）
    fn message_topic(&self, plugin_id: &str) -> String {
        wasmnest_server_websocket::wire::owned_topic(plugin_id, wasmnest_ws_client_engine::wire::WS_MESSAGE)
    }

    /// 桌面消费面 = `events-ws` 导出回调（插件实例定向投递，不经总线）
    ///
    /// 复用服务端帧投递的 dispatcher 与降级结算（未导出 → 丢弃 + 首次 warn +
    /// 计数）；移动端不覆写，仍走默认的属主私有二进制 topic。
    fn deliver_frame(&self, plugin_id: &str, handle: &str, kind: &str, payload: Vec<u8>) {
        let ws_ports = HostWsPorts::from_erased(Arc::clone(&self.host));
        let target = WsFrameTarget::Client(handle);
        let label = target.label();
        let outcome = ws_ports.dispatch_frame(plugin_id, target, kind, payload);
        wasmnest_base::ws_frame::settle(plugin_id, &label, outcome);
    }

    fn spawn(&self, task_name: &'static str, task: BoxedTask) -> Arc<dyn WsTask> {
        let handle =
            tokio::runtime::Handle::try_current().expect("ws client background task must run inside the host runtime");
        Arc::new(RuntimeTask(
            wasmnest_wasm_core::runtime_util::spawn_with_error_boundary_on(&handle, task_name, task),
        ))
    }
}

impl client_binding::wasmnest::ws::host_websocket::Host for WasmPluginState {
    fn connect(&mut self, config_json: String) -> Result<String, String> {
        let ports = HostWsClientPorts::from_state(self);
        let owner = self.plugin_id.clone();
        wasmnest_wasm_core::runtime_util::block_on_async(async move {
            wasmnest_ws_client_engine::engine::connect(&ports, &owner, &config_json).await
        })
    }

    fn send_text(&mut self, handle: String, text: String) -> Result<(), String> {
        let ports = HostWsClientPorts::from_state(self);
        wasmnest_ws_client_engine::engine::send_text(&ports, &self.plugin_id, &handle, &text)
    }

    fn send_binary(&mut self, handle: String, payload: Vec<u8>) -> Result<(), String> {
        let ports = HostWsClientPorts::from_state(self);
        wasmnest_ws_client_engine::engine::send_binary(&ports, &self.plugin_id, &handle, payload)
    }

    fn close(&mut self, handle: String, close_json: String) -> Result<bool, String> {
        let ports = HostWsClientPorts::from_state(self);
        wasmnest_ws_client_engine::engine::close(&ports, &self.plugin_id, &handle, &close_json)
    }

    fn is_connected(&mut self, handle: String) -> Result<bool, String> {
        let ports = HostWsClientPorts::from_state(self);
        wasmnest_ws_client_engine::engine::is_connected(&ports, &self.plugin_id, &handle)
    }
}

/// 客户端 WIT 模块（`wasmnest:ws/host-websocket`，5 条原语）
pub struct WsClientModule;

impl HostModule for WsClientModule {
    fn desc(&self) -> HostModuleDesc {
        wasmnest_server_websocket::plugin_binding::DESC
    }

    fn register(&self, linker: &mut wasmtime::component::Linker<WasmPluginState>) -> wasmtime::Result<()> {
        type HasSelf = wasmtime::component::HasSelf<WasmPluginState>;
        client_binding::wasmnest::ws::host_websocket::add_to_linker::<WasmPluginState, HasSelf>(linker, |s| s)
    }
}

/// 静态单例（供 `inventory::submit!` 取址）
static WS_CLIENT_MODULE: WsClientModule = WsClientModule;

inventory::submit! {
    ModuleEntry { module: &WS_CLIENT_MODULE }
}

/// 停用回收：出站客户端连接 / 重连会话（只碰属主）
fn purge_ws_client(plugin_id: &str) {
    let reclaimed = wasmnest_ws_client_engine::engine::purge_for_plugin(plugin_id);
    tracing::debug!(
        plugin_id = %plugin_id,
        count = reclaimed,
        "host-websocket: 出站客户端停用回收完成"
    );
}

/// 客户端域生命周期钩子（与服务端 `websocket` 钩子分名，二者各自回收自己的资源）
static WS_CLIENT_PURGE_HOOKS: wasmnest_host_kit::DomainHooks = wasmnest_host_kit::DomainHooks {
    name: "ws-client-purge",
    on_manifest_load: None,
    on_plugin_activate: None,
    on_plugin_purge: Some(purge_ws_client),
};

wasmnest_host_kit::submit_hooks!(WS_CLIENT_PURGE_HOOKS);

// WIT 层：服务端域 10 条原语 → 服务器引擎 API（薄转发，与迁移前 impl 逐字同源）
impl wasmnest::ws_server::host_websocket_server::Host for WasmPluginState {
    fn register_endpoint(&mut self, config_json: String) -> Result<String, String> {
        // 只登记端点，不启动监听器：传输面由应用界面挂载触发
        // （`plugin_surface_open`，与 HTTP 端点同一 key / 同一 holder）。
        wasmnest_server_websocket::plugin_binding::ws_register_endpoint(
            &wasmnest_server_websocket::plugin_binding::ports_for(self),
            &self.plugin_id,
            &config_json,
        )
    }

    fn send_text_to_client(&mut self, endpoint_id: String, client_id: String, text: String) -> Result<(), String> {
        wasmnest_server_websocket::plugin_binding::ws_send_text_to_client(
            &wasmnest_server_websocket::plugin_binding::ports_for(self),
            &self.plugin_id,
            &endpoint_id,
            &client_id,
            &text,
        )
    }

    fn send_binary_to_client(
        &mut self,
        endpoint_id: String,
        client_id: String,
        payload: Vec<u8>,
    ) -> Result<(), String> {
        wasmnest_server_websocket::plugin_binding::ws_send_binary_to_client(
            &wasmnest_server_websocket::plugin_binding::ports_for(self),
            &self.plugin_id,
            &endpoint_id,
            &client_id,
            &payload,
        )
    }

    fn broadcast_text(&mut self, endpoint_id: String, text: String) -> Result<u32, String> {
        wasmnest_server_websocket::plugin_binding::ws_broadcast_text(
            &wasmnest_server_websocket::plugin_binding::ports_for(self),
            &self.plugin_id,
            &endpoint_id,
            &text,
        )
    }

    fn broadcast_binary(&mut self, endpoint_id: String, payload: Vec<u8>) -> Result<u32, String> {
        wasmnest_server_websocket::plugin_binding::ws_broadcast_binary(
            &wasmnest_server_websocket::plugin_binding::ports_for(self),
            &self.plugin_id,
            &endpoint_id,
            &payload,
        )
    }

    fn close_client(&mut self, endpoint_id: String, client_id: String, close_json: String) -> Result<bool, String> {
        wasmnest_server_websocket::plugin_binding::ws_close_client(
            &wasmnest_server_websocket::plugin_binding::ports_for(self),
            &self.plugin_id,
            &endpoint_id,
            &client_id,
            &close_json,
        )
    }

    fn unregister_endpoint(&mut self, endpoint_id: String) -> Result<bool, String> {
        wasmnest_server_websocket::plugin_binding::ws_unregister_endpoint(
            &wasmnest_server_websocket::plugin_binding::ports_for(self),
            &self.plugin_id,
            &endpoint_id,
        )
    }

    fn list_clients(&mut self, endpoint_id: String) -> Result<String, String> {
        wasmnest_server_websocket::plugin_binding::ws_list_clients(
            &wasmnest_server_websocket::plugin_binding::ports_for(self),
            &self.plugin_id,
            &endpoint_id,
        )
    }

    fn list_endpoints(&mut self) -> Result<String, String> {
        wasmnest_server_websocket::plugin_binding::ws_list_endpoints(
            &wasmnest_server_websocket::plugin_binding::ports_for(self),
            &self.plugin_id,
        )
    }

    fn connection_context(&mut self, endpoint_id: String, client_id: String) -> Result<String, String> {
        wasmnest_server_websocket::plugin_binding::ws_connection_context(
            &wasmnest_server_websocket::plugin_binding::ports_for(self),
            &self.plugin_id,
            &endpoint_id,
            &client_id,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 白名单声明、接口路径、权限位三件与能力域描述符逐字一致
    #[test]
    fn host_module_declaration_matches_capability_domain_desc() {
        let module_name = wasmnest_server_websocket::plugin_binding::MODULE_NAME;
        assert!(
            wasmnest_host_kit::expected_host_modules().contains(&module_name),
            "能力模块白名单缺 {module_name}（expect_host_module! 行被删 / 未收集）"
        );
        assert_eq!(module_name, "websocket", "白名单键即装载期日志与错误文案里的模块名");
        assert_eq!(
            wasmnest_server_websocket::plugin_binding::MODULE_INTERFACES,
            &["wasmnest:ws@0.0.1/host-websocket"],
            "接口路径必须与 WIT 契约逐字一致（改错即 guest import 失配；ADR 0052 D4 后服务端域归宿主路径 B 模块）"
        );
        assert_eq!(
            wasmnest_server_websocket::plugin_binding::MODULE_PERMISSIONS,
            &["ws:client"],
            "权限位必须与契约 / SDK 权限表逐字一致（服务端位随实现归宿主模块）"
        );
    }

    /// 桌面直连绑定模块声明：接口路径 / 权限位 / 白名单三件与 WIT 契约逐字一致
    #[test]
    fn ws_server_host_module_declaration_matches_contract() {
        assert!(
            wasmnest_host_kit::expected_host_modules().contains(&WS_SERVER_MODULE_NAME),
            "能力模块白名单缺 {WS_SERVER_MODULE_NAME}（expect_host_module! 行被删 / 未收集）"
        );
        assert_eq!(WS_SERVER_MODULE_NAME, "ws-server");
        assert_eq!(
            WS_SERVER_MODULE_INTERFACES,
            &["wasmnest:ws-server@0.0.1/host-websocket-server"]
        );
        assert_eq!(WS_SERVER_MODULE_PERMISSIONS, &["ws:server"]);
        assert_eq!(WS_SERVER_DESC.name, WS_SERVER_MODULE_NAME);
        assert_eq!(WS_SERVER_DESC.interfaces, WS_SERVER_MODULE_INTERFACES);
        assert_eq!(WS_SERVER_DESC.permissions, WS_SERVER_MODULE_PERMISSIONS);
    }

    /// 声明端点激活钩子必须自报且唯一（漏接 / 重复都显性可见）
    #[test]
    fn ws_declared_endpoints_hook_is_collected_once() {
        let names = wasmnest_host_kit::DomainHooksRegistry::collected().names();
        assert_eq!(
            names.iter().filter(|name| **name == "ws-declared-endpoints").count(),
            1,
            "声明端点激活钩子必须恰好收集一次，实际: {names:?}"
        );
    }

    /// 合法声明登记（缺省 none / 显式 jwt 透传），非法路径跳过
    #[test]
    fn declared_ws_endpoints_register_only_valid_entries() {
        let ctx = crate::plugin::test_ctx::build_host_ctx_at(None);
        let plugin_id = "com.wasmnest.probe.ws-declared-valid";
        wasmnest_wasm_core::host_api::grant_permissions(ctx.as_ref(), plugin_id, &["ws:server"]);
        let declarations = serde_json::json!([
            { "path": "echo" },
            { "path": "chat", "auth": "jwt" },
            { "path": "bad/path" }
        ])
        .to_string();
        register_declared_ws_endpoints(ctx.as_ref(), plugin_id, &declarations);

        use wasmnest_server_websocket::wire::EndpointAuth;
        let echo = wasmnest_server_websocket::endpoint::find_by_mount(
            &wasmnest_server_websocket::endpoint::mount_path(plugin_id, "echo"),
        )
        .expect("echo 声明应登记");
        assert_eq!(echo.auth, EndpointAuth::None, "缺省档 = none");
        let chat = wasmnest_server_websocket::endpoint::find_by_mount(
            &wasmnest_server_websocket::endpoint::mount_path(plugin_id, "chat"),
        )
        .expect("chat 声明应登记");
        assert_eq!(chat.auth, EndpointAuth::Jwt, "显式 jwt 原样登记");
        assert!(
            wasmnest_server_websocket::endpoint::find_by_mount(&wasmnest_server_websocket::endpoint::mount_path(
                plugin_id, "bad/path"
            ))
            .is_none(),
            "含 / 的声明不得登记（fail-visible）"
        );
        wasmnest_server_websocket::endpoint::purge_for_plugin(plugin_id);
    }

    /// 无 ws:server 权限：声明不得登记
    #[test]
    fn declared_ws_endpoints_require_permission() {
        let ctx = crate::plugin::test_ctx::build_host_ctx_at(None);
        let plugin_id = "com.wasmnest.probe.ws-declared-denied";
        let declarations = serde_json::json!([{ "path": "guarded" }]).to_string();
        register_declared_ws_endpoints(ctx.as_ref(), plugin_id, &declarations);
        assert!(
            wasmnest_server_websocket::endpoint::find_by_mount(&wasmnest_server_websocket::endpoint::mount_path(
                plugin_id, "guarded"
            ))
            .is_none(),
            "无 ws:server 权限不得登记端点"
        );
    }

    /// 注册表真实下发：激活钩子 → 登记，停用钩子 → 回收，再次激活 → 重登记
    ///
    /// 这是核心 `dispatch_declared_ws_endpoints` 与宿主钩子之间的端到端接线证据
    /// （不是直接调用 hook 函数）。
    #[test]
    fn domain_hooks_registry_drives_declared_ws_activation_and_purge() {
        // 先安装宿主 WS 端口（`on_plugin_purge` 的能力域回收路径需要进程级端口）
        let _runtime = wasmnest_wasm_core::test_support::setup_wasm_runtime();
        let ctx = crate::plugin::test_ctx::build_host_ctx_at(None);
        let plugin_id = "com.wasmnest.probe.ws-declared-registry";
        wasmnest_wasm_core::host_api::grant_permissions(ctx.as_ref(), plugin_id, &["ws:server"]);
        let declarations = serde_json::json!([{ "path": "echo" }]).to_string();
        let mount = wasmnest_server_websocket::endpoint::mount_path(plugin_id, "echo");

        let called = wasmnest_host_kit::DomainHooksRegistry::collected().on_plugin_activate(
            ctx.as_ref(),
            plugin_id,
            &declarations,
        );
        assert!(called >= 1, "宿主必须至少有一个激活钩子处理声明端点");
        assert!(
            wasmnest_server_websocket::endpoint::find_by_mount(&mount).is_some(),
            "激活钩子必须登记声明端点"
        );

        wasmnest_host_kit::DomainHooksRegistry::collected().on_plugin_purge(plugin_id);
        assert!(
            wasmnest_server_websocket::endpoint::find_by_mount(&mount).is_none(),
            "停用钩子必须回收声明端点"
        );

        let called = wasmnest_host_kit::DomainHooksRegistry::collected().on_plugin_activate(
            ctx.as_ref(),
            plugin_id,
            &declarations,
        );
        assert!(called >= 1);
        assert!(
            wasmnest_server_websocket::endpoint::find_by_mount(&mount).is_some(),
            "再次激活必须重登记声明端点"
        );
        wasmnest_server_websocket::endpoint::purge_for_plugin(plugin_id);
    }

    /// 停用回收后重新激活：同一钩子再次登记成功（deactivate→activate 不丢）
    #[test]
    fn declared_ws_endpoint_rebuilds_after_purge() {
        let ctx = crate::plugin::test_ctx::build_host_ctx_at(None);
        let plugin_id = "com.wasmnest.probe.ws-declared-rebuild";
        wasmnest_wasm_core::host_api::grant_permissions(ctx.as_ref(), plugin_id, &["ws:server"]);
        let declarations = serde_json::json!([{ "path": "echo" }]).to_string();
        let mount = wasmnest_server_websocket::endpoint::mount_path(plugin_id, "echo");

        register_declared_ws_endpoints(ctx.as_ref(), plugin_id, &declarations);
        assert!(wasmnest_server_websocket::endpoint::find_by_mount(&mount).is_some());
        wasmnest_server_websocket::endpoint::purge_for_plugin(plugin_id);
        assert!(wasmnest_server_websocket::endpoint::find_by_mount(&mount).is_none());
        register_declared_ws_endpoints(ctx.as_ref(), plugin_id, &declarations);
        assert!(
            wasmnest_server_websocket::endpoint::find_by_mount(&mount).is_some(),
            "停用回收后重新激活必须重建声明端点"
        );
        wasmnest_server_websocket::endpoint::purge_for_plugin(plugin_id);
    }

    /// 装配器静态被内核装配链遍历到（自报 → 装 → 取回，三段闭环）
    #[test]
    fn submitted_installer_is_wired_into_the_boot_chain() {
        let (_, _ctx) = wasmnest_wasm_core::test_support::setup_wasm_runtime();
        // 取回端口即证明安装过（内部 panic 文案会点名「host must call install_ports」）
        let ports = wasmnest_server_websocket::plugin_binding::ports::ports();
        // 点位：窄端口的权限门恒拒（无权限管理器——fail-safe，不静默放行）
        let narrow = HostWsPorts::from_bus(Arc::new(wasmnest_wasm_core::bus::MessageBus::new()));
        assert!(
            !narrow.check_permission("com.wasmnest.never-granted", "ws:client", "host_websocket.test"),
            "帧投递窄端口没有权限管理器 ⇒ 权限门必须恒拒"
        );
        // 完整端口（本夹具的实例级端口）同样对未授权插件 fail-closed
        assert!(
            !ports.check_permission("com.wasmnest.never-granted", "ws:client", "host_websocket.test"),
            "未授权插件必须被权限门拒绝（复用宿主 check_permission 的 fail-safe 分支）"
        );
    }
}
