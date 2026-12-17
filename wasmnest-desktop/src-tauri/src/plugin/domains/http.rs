//! host-http 宿主侧适配器（能力域端口 `HttpPorts` 的宿主实现 + 装配自报）
//!
//! 域机制（入站端点注册表 / 出站 fetch 的执行体 / 跳转与响应体裁决）在
//! `wasmnest-server-http`；本文件是**宿主侧的另一半**——整段迁自内核
//! `host_api/http.rs`。
//!
//! 四件同处（与 pty / mdns / peer / ws 样板一致）：端口实现 / `install` 装配自报 /
//! 白名单声明 + 强制引用行 / 装配器静态。
//!
//! `http.fetch` 任务单元执行器随 T03 迁入本文件（内核只留 `UnitExecutor` 接口与
//! 自报收集）；它执行时经**实例级端口下发通道**（`HostPorts::domain_ports`）取本文件
//! 装入的端口，不再自行构造 adapter。
//!
//! ## 哪些机制**刻意留在宿主**（允许保留的薄壳）
//!
//! - **权限门**（`network:http`）：复用 wasm-core 的 `host_api::check_permission`（同一
//!   份 PermissionManager、同一条拒绝 warn 路径）；
//! - **出站授权闸门整条链**（授权记录库 / 档位策略 / 弹窗询问面）：闸门不应可插拔；
//! - **前端事件面**：`AppHandle::emit` 包装（无 AppHandle ⇒ `event_sink` 返回 `None`，
//!   由能力域对无头流式请求显性报错，不静默丢 chunk）；
//! - **同步↔异步桥**：`runtime_util::block_on_async`（ambient runtime + actix
//!   current_thread 自锁规避都是实测产物，能力域不得复制第二份）。
//!
//! ## 端口句柄的形态
//!
//! 与 pty / mdns / peer / ws 同形：字段存擦除后的 `Arc<dyn HostPorts>`（host-kit 只能
//! 命名它），每次调用 [`downcast_host`] 还原 `WasmHostContext`；类型不符即 panic
//! （装配期编程错误，fail-visible，不静默降级）。

use std::any::Any;
use std::sync::Arc;

use wasmnest_host_kit::ports::{downcast_host, HostPorts};
use wasmnest_host_kit::{HostModule, HostModuleDesc, ModuleEntry, WasmPluginState};
use wasmnest_server_http::plugin_binding::ports::{
    BatchAuthSource, BatchOutboundAuth, BatchOutboundVerdict, BoxedBlocked, HttpEventSink, HttpPorts, OutboundAuth,
};
use wasmnest_wasm_core::security::network_auth::{BatchAuth, OutboundVerdict};

use wasmnest_wasm_core::host_api::check_permission;
use wasmnest_wasm_core::host_api::context::WasmHostContext;
use wasmnest_wasm_core::host_api::ports::TransportEndpointUsage;
use wasmnest_wasm_core::host_api::unit_executor::UnitExecutor;

use crate::plugin::bindings::wasmnest;

// 能力模块白名单条目与强制引用行**必须同处**（本文件），两者不漂移——漏引用 ⇒
// 该 crate 的 inventory 自报静态不进最终二进制（装载期 missing 方向点名）；漏白名单
// ⇒ unlisted 方向点名。判据：白名单条目与强制引用行必须同处，漏一处即装载期点名。
wasmnest_host_kit::expect_host_module!(wasmnest_server_http::plugin_binding::MODULE_NAME);
use crate::plugin::host::host_app::CtxAppHandle;
use wasmnest_server_http as _;

/// 端口的宿主实现
///
/// 生产路径在**开机期**捕获宿主上下文（`PluginHost::new` 已建好），之后每条原语
/// 零查表地取权限门 / 出站授权 / 事件通道（从 `HostPorts` 向下转型回具体上下文）。
pub struct HostHttpPorts {
    /// 宿主上下文（擦除形态；`ctx()` 向下转型取具体类型）
    ctx: Arc<dyn HostPorts>,
}

impl HostHttpPorts {
    /// 端口（生产 / 测试）：从宿主上下文构造
    pub fn from_ctx(ctx: Arc<WasmHostContext>) -> Self {
        Self { ctx }
    }

    /// 向下转型回具体宿主上下文（类型不符即 panic：这是装配期编程错误，不是运行期输入）
    fn ctx(&self) -> &WasmHostContext {
        downcast_host::<WasmHostContext>(self.ctx.as_ref())
    }
}

impl HttpPorts for HostHttpPorts {
    fn check_permission(&self, plugin_id: &str, permission: &str, api: &str) -> bool {
        // 权限门留宿主（安全闸门——闸门不应可插拔）。复用既有
        // `host_api::check_permission`：同一份 PermissionManager、同一条拒绝 warn
        // 路径（结构化字段），不另起一套判定。
        check_permission(self.ctx(), plugin_id, permission, api)
    }

    fn authorize_outbound(&self, plugin_id: &str, url: &str, may_prompt: bool) -> OutboundAuth {
        // 出站授权闸门整条链留宿主。`may_prompt = false` 走「只认记录、
        // 绝不弹窗」那一支——弹窗会占住任务池槽位最短 30s，且用户在错误的时机
        // 看到问题（与 fs 任务单元同款约束）。
        let checker = self.ctx().net_auth();
        let verdict = wasmnest_wasm_core::runtime_util::block_on_async(async {
            if may_prompt {
                checker.authorize_outbound(plugin_id, url).await
            } else {
                checker.authorize_outbound_quiet(plugin_id, url).await
            }
        });
        match verdict {
            // origin 是归一化后的 origin（不含 path / query，凭据红线）
            Ok(verdict) if verdict.is_allowed() => OutboundAuth::Allowed {
                origin: verdict.origin().to_string(),
            },
            Ok(verdict) => OutboundAuth::Denied {
                reason: verdict.reason().to_string(),
                origin: verdict.origin().to_string(),
            },
            Err(e) => OutboundAuth::CheckFailed(e.to_string()),
        }
    }

    fn authorize_outbound_batch(&self, plugin_id: &str, urls: &[String]) -> BatchOutboundAuth {
        // 批量入口只提前询问、不发请求；归一化 / 记录过滤 / 一次弹窗 / 逐 origin
        // 落账全部复用同一份 NetworkAuthChecker 判定链。
        let checker = self.ctx().net_auth();
        let result =
            wasmnest_wasm_core::runtime_util::block_on_async(async { checker.authorize_batch(plugin_id, urls).await });
        match result {
            BatchAuth::Verdicts {
                verdicts,
                dropped_records,
            } => {
                let Some(verdicts) = verdicts.into_iter().map(map_batch_verdict).collect::<Option<Vec<_>>>() else {
                    return BatchOutboundAuth::Internal("unknown batch verdict source".to_string());
                };
                BatchOutboundAuth::Verdicts {
                    verdicts,
                    dropped_records,
                }
            }
            BatchAuth::AlwaysAsk => BatchOutboundAuth::AlwaysAsk,
            BatchAuth::Unavailable(reason) => BatchOutboundAuth::Unavailable(reason),
            BatchAuth::StoreFailed(reason) => BatchOutboundAuth::StoreFailed(reason),
            BatchAuth::Internal(reason) => BatchOutboundAuth::Internal(reason),
        }
    }

    fn event_sink(&self) -> Option<Arc<dyn HttpEventSink>> {
        // 「缺席」与「投递失败」是两件事（能力域据此对无头流式请求显性报错），
        // 故这里返回 `None` 而不是给一个静默丢弃的 sink。
        let handle = self.ctx().app_handle()?;
        Some(Arc::new(AppHandleEventSink { handle: handle.clone() }))
    }

    fn block_on_any(&self, fut: BoxedBlocked) -> Box<dyn Any + Send> {
        // 复用宿主那份唯一的同步↔异步桥（ambient runtime + actix current_thread
        // 自锁规避都是实测产物，能力域不得复制第二份）
        wasmnest_wasm_core::runtime_util::block_on_async(fut)
    }
}

/// 批量裁决来源 → 能力域端口词汇（两处取值逐字一致，未知值显性失败）
fn map_batch_source(raw: &str) -> Option<BatchAuthSource> {
    match raw {
        "record" => Some(BatchAuthSource::Record),
        "always-allow" => Some(BatchAuthSource::AlwaysAllow),
        "user" => Some(BatchAuthSource::User),
        "deny-record" => Some(BatchAuthSource::DenyRecord),
        "user-denied" => Some(BatchAuthSource::UserDenied),
        "user-denied-always" => Some(BatchAuthSource::UserDeniedAlways),
        _ => None,
    }
}

/// 单个批量裁决 → 能力域端口逐项结果
fn map_batch_verdict(verdict: OutboundVerdict) -> Option<BatchOutboundVerdict> {
    match verdict {
        OutboundVerdict::Allow { origin, layer } => Some(BatchOutboundVerdict::Allowed {
            origin,
            source: map_batch_source(layer)?,
        }),
        OutboundVerdict::Deny { origin, reason } => Some(BatchOutboundVerdict::Denied {
            origin,
            source: map_batch_source(reason)?,
        }),
    }
}

/// 前端事件投递（`AppHandle::emit` 包装）
///
/// 失败语义与迁移前一致：流式路径逐 chunk emit 不上抛（一次投递失败不应中断整个
/// 响应），故此处按迁移前的 `let _ =` 处置。
struct AppHandleEventSink {
    handle: Arc<tauri::AppHandle>,
}

impl HttpEventSink for AppHandleEventSink {
    fn emit(&self, event: &str, payload: serde_json::Value) {
        use tauri::Emitter;
        let _ = self.handle.emit(event, payload);
    }
}

// ==================== http.fetch 任务单元执行器（T03 迁宿主） ====================

fn make_http_executor() -> Arc<dyn UnitExecutor> {
    Arc::new(HttpUnitExecutor)
}

wasmnest_wasm_core::submit_unit_executor!("http.fetch", make_http_executor);

/// `http.fetch` 任务单元执行器（kind 匹配 + 本次上下文取端口 + 转调能力域）
///
/// 执行体在 `wasmnest_server_http::plugin_binding::egress`；本类型只做宿主侧接线，
/// 端口经实例级下发通道取**本次调用上下文**的那一份，不构造 adapter、不读进程级
/// 单例。`may_prompt = false`：任务池线程绝不弹窗（与 fs 任务单元同款约束）。
pub(crate) struct HttpUnitExecutor;

impl UnitExecutor for HttpUnitExecutor {
    fn matches(&self, kind: &str) -> bool {
        kind == "http.fetch"
    }

    fn execute(
        &self,
        host_ctx: &Arc<WasmHostContext>,
        owner: &str,
        _kind: &str,
        params: &serde_json::Value,
    ) -> Result<Option<String>, String> {
        let ports: Arc<dyn HttpPorts> =
            wasmnest_host_kit::ports::domain_ports(host_ctx.as_ref(), wasmnest_server_http::plugin_binding::PORTS_KEY)
                .ok_or_else(|| {
                    format!(
                        "host-http ports unavailable for `{owner}` task unit `http.fetch` — \
                         the host must install its domain ports during boot"
                    )
                })?;
        match wasmnest_server_http::plugin_binding::egress::http_fetch(&ports, owner, &params.to_string(), false) {
            Ok(opt) => Ok(opt.map(|v| serde_json::json!(v).to_string())),
            Err(e) => Err(e),
        }
    }
}

/// 传输端点使用面：HTTP/WS 两个注册表的宿主投影
///
/// 内核 `backgroundTransport` 租约只问「该插件启动链路内是否已注册对外端点」；
/// 具体注册表留能力域，宿主在这一条窄口里合并两个 `count_by_owner`。
struct HostTransportEndpointUsage;

impl TransportEndpointUsage for HostTransportEndpointUsage {
    fn has_endpoints(&self, plugin_id: &str) -> bool {
        wasmnest_server_http::registry::count_by_owner(plugin_id) > 0
            || wasmnest_server_websocket::endpoint::count_by_owner(plugin_id) > 0
    }
}

/// 装配回调（host-kit 自报）：开机期装本域端口
///
/// **两处登记**（各登一份等价对象，行为一致）：
/// - **实例级** `WasmHostContext::set_domain_ports`：供插件实例经
///   `wasmnest_host_kit::ports::HostPorts::domain_ports` 取回（能力域 `ports_for` 的第一
///   来源；宿主 `HttpUnitExecutor` 取端口也走这条），使权限判定与出站授权落在**本实例
///   的**权限管理器 / 授权记录库上；
/// - **进程级** `wasmnest_server_http::plugin_binding::install_ports`：供插件实例之外的
///   非实例路径（停用回收转发）使用。
///
/// **必须早于任何插件激活**——内核装配链（`install_capability_domain_ports`）遍历
/// 自报表时调用；guest 一调 `host-http` 原语就取端口，取不到直接 panic（fail-visible）。
fn install(host: Arc<dyn HostPorts>) {
    let ctx = downcast_host::<WasmHostContext>(host.as_ref());
    // 端口对象持一份引用（`ctx` 的向下转型借用仍在用 host，故不移动它）
    let ports: Arc<dyn HttpPorts> = Arc::new(HostHttpPorts { ctx: Arc::clone(&host) });
    ctx.set_domain_ports(wasmnest_server_http::plugin_binding::PORTS_KEY, Arc::clone(&ports));
    wasmnest_server_http::plugin_binding::install_ports(ports);
    // 传输端点使用面与域端口同批装配（早于任何插件激活）：backgroundTransport
    // 租约在激活链路里读取本端口，核心不再直接点名 HTTP/WS 注册表。
    ctx.set_transport_endpoint_usage(Arc::new(HostTransportEndpointUsage));
}

/// 端口装配器静态（与白名单条目 / 强制引用行同处；内核装配链遍历本自报表）
pub static HTTP_PORTS_INSTALLER: wasmnest_host_kit::DomainPortsInstaller = wasmnest_host_kit::DomainPortsInstaller {
    name: wasmnest_server_http::plugin_binding::MODULE_NAME,
    install,
};

wasmnest_host_kit::submit_domain_ports_installer!(HTTP_PORTS_INSTALLER);

// ==================== host-http-endpoint（桌面扩展：WIT 绑定 + 模块自报） ====================
//
// `host-http-endpoint`（桌面服务端域）的 WIT 声明归桌面
// `wit-src/cap-http.wit`（world `cap-http-endpoint`，T-02 落位），`impl Host` 与模块
// 自报落本文件。域引擎 API（权限门 + config 契约解析 + 注册表仲裁）复用
// `wasmnest_server_http::plugin_binding::{http_register_endpoint, http_unregister_endpoint}`
// —— 与服务器自身路由 / 中间件消费的 `registry` 同源，行为逐字不变（逐项盘点见
// Comments：registry / 路由匹配是服务器引擎基础设施，不随 WIT 绑定面外迁）。

wasmnest_host_kit::expect_host_module!(HTTP_ENDPOINT_MODULE_NAME);

/// 能力模块名（白名单键即装载期日志与错误文案里的模块名）
pub const HTTP_ENDPOINT_MODULE_NAME: &str = "http-endpoint";

/// 本域提供的 WIT 接口（必须与桌面 wit-src 契约逐字一致；改错即 guest import 失配）
pub const HTTP_ENDPOINT_MODULE_INTERFACES: &[&str] = &["wasmnest:http-endpoint@0.0.1/host-http-endpoint"];

/// 本域的权限位（与前端面 `http.registerEndpoint` 同权限位，真源内核 `permission.rs`）
pub const HTTP_ENDPOINT_MODULE_PERMISSIONS: &[&str] = &["network:http"];

/// 能力模块描述符（机制面：接口路径 / 权限位 / ABI 下界；**禁带产品名词**）
///
/// `abi_min = 29`：服务端域两条原语在 ABI v29 追加。
const HTTP_ENDPOINT_DESC: HostModuleDesc = HostModuleDesc {
    name: HTTP_ENDPOINT_MODULE_NAME,
    interfaces: HTTP_ENDPOINT_MODULE_INTERFACES,
    permissions: HTTP_ENDPOINT_MODULE_PERMISSIONS,
    abi_min: 29,
};

/// host-http-endpoint 能力模块（桌面服务端域 2 函数）
pub struct HttpEndpointModule;

impl HostModule for HttpEndpointModule {
    fn desc(&self) -> HostModuleDesc {
        HTTP_ENDPOINT_DESC
    }

    fn register(&self, linker: &mut wasmtime::component::Linker<WasmPluginState>) -> wasmtime::Result<()> {
        type HasSelf = wasmtime::component::HasSelf<WasmPluginState>;
        wasmnest::http_endpoint::host_http_endpoint::add_to_linker::<WasmPluginState, HasSelf>(linker, |s| s)
    }
}

/// 静态单例（供 `inventory::submit!` 取址）
static HTTP_ENDPOINT_MODULE: HttpEndpointModule = HttpEndpointModule;

inventory::submit! {
    ModuleEntry { module: &HTTP_ENDPOINT_MODULE }
}

// WIT 层：入站路由注册两条原语 → 服务器引擎 API（薄转发，与迁移前 impl 逐字同源）
impl wasmnest::http_endpoint::host_http_endpoint::Host for WasmPluginState {
    fn register_endpoint(&mut self, config_json: String) -> Result<String, String> {
        // 只登记路由，不启动监听器：路由表独立于服务器，boot 期注册（认证中心等
        // 基础设施）不构成对外可见性。传输面由应用界面挂载触发
        // （`plugin_surface_open`，见 `plugin/services.rs`）。
        wasmnest_server_http::plugin_binding::http_register_endpoint(
            &wasmnest_server_http::plugin_binding::ports_for(self),
            &self.plugin_id,
            &config_json,
        )
    }

    fn unregister_endpoint(&mut self, endpoint_id: String) -> Result<bool, String> {
        wasmnest_server_http::plugin_binding::http_unregister_endpoint(
            &wasmnest_server_http::plugin_binding::ports_for(self),
            &self.plugin_id,
            &endpoint_id,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 执行器自报：宿主 crate 的 `submit_unit_executor!` 能被内核收集面看到
    ///
    /// 这是原「HTTP 执行器在核心」结构锁迁移后的**宿主侧正向锚点**：执行器必须
    /// 真的在宿主二进制里自报 `http.fetch`，而不是仅存在于源码文本。
    #[test]
    fn http_fetch_executor_is_self_reported_and_claims_only_fetch() {
        let names: Vec<&str> = wasmnest_wasm_core::host_api::unit_executor::collected_unit_executors()
            .map(|entry| entry.name)
            .collect();
        assert!(
            names.contains(&"http.fetch"),
            "宿主必须自报 http.fetch 执行器，实际: {names:?}"
        );
        let executor = HttpUnitExecutor;
        assert!(executor.matches("http.fetch"));
        assert!(!executor.matches("fs.read"));
        assert!(!executor.matches("http.register-endpoint"));
    }

    /// 端口缺失必须显性报错（fail-visible：不 panic、不静默空转）
    #[test]
    fn missing_domain_ports_fail_loudly() {
        // `build_host_ctx_at` 不装域端口；执行器的实例级通道必然为空。
        let ctx = crate::plugin::test_ctx::build_host_ctx_at(None);
        let err = HttpUnitExecutor
            .execute(
                &ctx,
                "com.wasmnest.probe",
                "http.fetch",
                &serde_json::json!({ "url": "http://127.0.0.1:1/" }),
            )
            .expect_err("未装域端口的上下文必须显性报错，不得静默返回空结果");
        assert!(
            err.contains("host-http ports unavailable"),
            "报错必须点名端口缺失与来源要求：{err}"
        );
    }

    /// 白名单声明、接口路径、权限位三件与能力域描述符逐字一致
    ///
    /// `expected_host_modules()` 含本模块名即证明 `expect_host_module!` 行仍在且被收集
    /// （漏了 ⇒ 装载期 unlisted 点名；本用例让它在单测就红）。
    #[test]
    fn host_module_declaration_matches_capability_domain_desc() {
        let module_name = wasmnest_server_http::plugin_binding::MODULE_NAME;
        assert!(
            wasmnest_host_kit::expected_host_modules().contains(&module_name),
            "能力模块白名单缺 {module_name}（expect_host_module! 行被删 / 未收集）"
        );
        assert_eq!(module_name, "http", "白名单键即装载期日志与错误文案里的模块名");
        assert_eq!(
            wasmnest_server_http::plugin_binding::MODULE_INTERFACES,
            &["wasmnest:http@0.0.2/host-http"],
            "接口路径必须与 WIT 契约逐字一致（改错即 guest import 失配；ADR 0052 D4 后服务端域归宿主路径 B 模块）"
        );
        assert_eq!(
            wasmnest_server_http::plugin_binding::MODULE_PERMISSIONS,
            &["network:http"],
            "权限位必须与契约 / SDK 权限表逐字一致（装载期一致性核对用）"
        );
    }

    /// 桌面直连绑定模块声明：接口路径 / 权限位 / 白名单三件与 WIT 契约逐字一致
    #[test]
    fn http_endpoint_host_module_declaration_matches_contract() {
        assert!(
            wasmnest_host_kit::expected_host_modules().contains(&HTTP_ENDPOINT_MODULE_NAME),
            "能力模块白名单缺 {HTTP_ENDPOINT_MODULE_NAME}（expect_host_module! 行被删 / 未收集）"
        );
        assert_eq!(HTTP_ENDPOINT_MODULE_NAME, "http-endpoint");
        assert_eq!(
            HTTP_ENDPOINT_MODULE_INTERFACES,
            &["wasmnest:http-endpoint@0.0.1/host-http-endpoint"]
        );
        assert_eq!(HTTP_ENDPOINT_MODULE_PERMISSIONS, &["network:http"]);
        assert_eq!(HTTP_ENDPOINT_DESC.name, HTTP_ENDPOINT_MODULE_NAME);
        assert_eq!(HTTP_ENDPOINT_DESC.interfaces, HTTP_ENDPOINT_MODULE_INTERFACES);
        assert_eq!(HTTP_ENDPOINT_DESC.permissions, HTTP_ENDPOINT_MODULE_PERMISSIONS);
    }

    /// 装配器静态被内核装配链遍历到（自报 → 装 → 取回，三段闭环）
    ///
    /// 两条通道都断言：进程级 `ports()` 可取回；实例级 `domain_ports` 也装了同一份
    /// ——后者正是宿主 `HttpUnitExecutor` 执行 `http.fetch` 时的取端口路径。
    #[test]
    fn submitted_installer_is_wired_into_the_boot_chain() {
        let (_, ctx) = wasmnest_wasm_core::test_support::setup_wasm_runtime();
        // 进程级：取回端口即证明安装过（内部 panic 文案会点名「host must call install_ports」）
        let ports = wasmnest_server_http::plugin_binding::ports::ports();
        // 实例级：容器在场且能还原成域端口（缺了 ⇒ 单元执行器执行期显性报错）
        // 强类型取用（issue #19）：key 的类型参数就是域端口 trait object，
        // 装配 / 取用两侧由编译器对齐
        let typed =
            wasmnest_host_kit::ports::domain_ports(ctx.as_ref(), wasmnest_server_http::plugin_binding::PORTS_KEY);
        assert!(
            typed.is_some(),
            "宿主 adapter 必须在实例上下文上登记端口（HttpUnitExecutor 靠它取端口）"
        );
        // 点位：权限门对未授权插件 fail-closed（复用宿主 check_permission 的 fail-safe 分支）
        assert!(
            !ports.check_permission("com.wasmnest.never-granted", "network:http", "host_http.test"),
            "未授权插件必须被权限门拒绝"
        );
    }
}
