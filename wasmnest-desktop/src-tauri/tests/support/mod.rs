//! 宿主侧集成测试共享基建（wasm-core 纯净性收口票 05b，2026-10-06）
//!
//! **为什么存在**：`wasmnest-wasm-core` 内的跨 crate 集成测试（加载真实产品产物
//! `resources/plugins/desktop/*.wasm`）用户裁定全部迁宿主侧 `src-tauri/tests/`。
//! wasm-core 侧同名脚手架（`manager/host/tests/scaffold.rs` / `wasm_flow_test.rs` /
//! `test_support.rs`）随迁移分化：
//! - 机制本体脚手架（无头运行时装配 / 认证注册表闸门 / 夹具读取）留在
//!   `wasmnest_wasm_core::test_support`（常编译 pub，本模块经其消费）；
//! - 宿主装配脚手架（`setup_host`）按**方案 B**（用户 2026-10-06 裁定）改为
//!   `PluginHost::new` **真实装配路径**——wasm-core 内 scaffold 的结构体字面量
//!   构造依赖私有字段访问，lib 侧无法等价；`PluginHost::new` 走 inventory +
//!   真实插件目录扫描，与生产同构。
//!
//! 本模块是 05c 批量迁移（ws_e2e / auth_center_perf / ws_output_perf 等）的共享
//! 底座：`setup_host` / `make_plugin` / `setup_wasm_plugin` 对所有迁出的真实产物
//! 测试二进制可见。

// 本模块按测试二进制**逐份编译**（各测试文件 `mod support;` 独立并入所在 target），
// 每个 target 只用其中子集——子集之外的项在该 target 视角是死代码 / 未用导入，
// 属共享脚手架的固有形态，不是真死代码；target 侧不逐一摘除，统一在此豁免。
#![allow(dead_code)]
#![allow(unused_imports)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio::sync::{Mutex, RwLock};

// 夹具读取 re-export：所有经 `mod support; use support::*;` 的测试文件直接用
// （`plugin_raw_store` / `aot_cache_key` / `runtime_engine` / `spawn_test_owner` 一族
// = 内核私有机制的测试转发面，见 wasm-core `test_support/common.rs` 同名段注释）。
//
// 票 08 批次三：`sdk_fixture_artifact_bytes` / `system_test_artifact_bytes` 自
// wasm-core re-export 改为**本模块自持**（夹具产物住平台仓 `target/fixtures`，
// 能力仓不再读平台目录）。
pub use wasmnest_desktop_lib::wasm_core::test_support::{
    aot_cache_key, capture, host_owner_cleanup_skipped, instance_call_model, instance_shutdown, owner_queue_cap,
    plugin_raw_store, runtime_engine, setup_wasm_runtime_with_setup, spawn_test_owner, OwnerFailureSink,
    OwnerStatsSnapshot, ShutdownReport, TestInstanceDispatcher, TestOwnerHandle,
};

// ==================== 夹具构建器与产物读取（票 08 批次三自能力仓迁入） ====================

pub mod fixture_build;
pub mod fixture_target;
// 平台侧测试读应用仓的集中 resolver（路径解析见该文件头注）
#[path = "app_paths.rs"]
pub mod app_paths;

/// 读 SDK 绑定夹具产物（`<wasmnest-desktop>/target/fixtures/wasm32-wasip3/<profile>/`，
/// 与 `fixture_build::sdk_fixture_artifact` 同路径规则）
///
/// **只读不建**：构建由 `tests/fixture_keeper.rs` 运行期承担（缓存快路径：产物在即
/// 返回）。宿主 e2e 直接消费本函数，不承担重建职责——产物缺失时显性 panic 并点名
/// 先跑 keeper。
pub fn sdk_fixture_artifact_bytes(feature: &str) -> Vec<u8> {
    let dir = fixture_target::dir().join("wasm32-wasip3");
    let profile = if wasmnest_desktop_lib::wasm_core::config::plugin_debug_mode() {
        "debug"
    } else {
        "release"
    };
    let path = dir
        .join(profile)
        .join(format!("wasmnest_plugin_sdk_fixtures.{feature}.{profile}.wasm"));
    std::fs::read(&path).unwrap_or_else(|e| {
        panic!(
            "sdk fixture '{feature}' 产物缺失（{e}）：先跑 `cargo test --test fixture_keeper` \
             构建（落点 {}），再跑本二进制",
            path.display()
        )
    })
}

/// 读 plugin-system-test 夹具产物（`target/fixtures/wasm32-wasip3/release/\
/// wasmnest_plugin_system_test.wasm`，与 `fixture_target::artifact` 同规则；
/// 该夹具固定 release profile——构建器无 debug 分支）
///
/// 只读不建（keeper 见 `tests/fixture_keeper.rs`）。
pub fn system_test_artifact_bytes() -> Vec<u8> {
    let path = fixture_target::artifact("wasm32-wasip3", "release", "wasmnest_plugin_system_test");
    std::fs::read(&path).unwrap_or_else(|e| {
        panic!(
            "system-test fixture 产物缺失（{e}）：先跑 `cargo test --test fixture_keeper` \
             构建（落点 {}），再跑本二进制",
            path.display()
        )
    })
}

/// 会话中心互调 api 清单：读插件工程 manifest（与 `#[plugin_api]` 编译期防漂移
/// 比对同一真源）。宿主测试按它登记注册表——在测试里再抄一份 api 字符串就是
/// 第二真源，桥接锚点漂移会退化成「本来就该被测出来的静默降级」。
///
/// 三仓拆分 §5-E7：bedcode 桌面工程住应用仓 `apps/bedcode/desktop`，经
/// [`app_paths::app_dir`] resolver 解析（`WASMNEST_APPS_ROOT` > 兄弟目录推导；
/// 缺失即 panic，不静默跳过）。
pub fn session_apis() -> Vec<String> {
    let manifest_path = app_paths::app_dir("bedcode", "desktop").join("plugin.json");
    let raw = std::fs::read_to_string(&manifest_path).expect("session plugin.json 可读");
    let manifest: serde_json::Value = serde_json::from_str(&raw).expect("session manifest JSON");
    manifest["api"]
        .as_array()
        .expect("api 数组")
        .iter()
        .map(|v| v.as_str().expect("api 字符串").to_string())
        .collect()
}

/// 构造无头运行时并注入**桌面** guest 事件派发器 + 桌面端事实
///（宿主测试的统一入口）
///
/// 内核 `test_support::setup_wasm_runtime` 不再注入派发器（缺省 `UnwiredGuestEvents`
/// 派发即 fail-visible——票 04 随全 world 绑定删除内核替身、契约面只由宿主实现），
/// 而宿主测试的 `events` 导出投递（`plugin.on_message` 与总线 dispatcher 投递）
/// 必须走生产同款实现：宿主 `plugin/guest_events.rs` 的 `DesktopGuestEvents`
/// （宿主自有绑定；与 `PluginHost::new` 注入的同一实现）。
///
/// 端事实同理由：`plugin/host_facts.rs::DesktopHostFacts`（平台 = 桌面 /
/// `network.port` 读 ServerSupervisor）——与 `PluginHost::new` 生产注入同一实现，
/// 供共享产物激活期 `platform()` 探测与 `config_get` 用例使用。
pub fn setup_wasm_runtime() -> (WasmRuntime, Arc<WasmHostContext>) {
    let (runtime, ctx) = wasmnest_desktop_lib::wasm_core::test_support::setup_wasm_runtime_with_parts(
        wasmnest_desktop_lib::wasm_core::runtime::EngineSetup::new(
            wasmnest_desktop_lib::wasm_core::config::CoreConfig::default(),
        ),
        sqlite_storage_parts(),
    );
    runtime.set_guest_events(Arc::new(wasmnest_desktop_lib::plugin::guest_events::DesktopGuestEvents));
    ctx.set_host_facts(Arc::new(
        wasmnest_desktop_lib::plugin::host::host_facts::DesktopHostFacts,
    ));
    (runtime, ctx)
}

/// 桌面测试持久化面（独立内存库；无头运行时装配用）
fn sqlite_storage_parts() -> wasmnest_desktop_lib::wasm_core::host_api::context::HostStorageParts {
    let db = wasmnest_desktop_lib::db::Database::new(std::path::Path::new(":memory:")).expect("in-memory db");
    db.init_schema().expect("init schema");
    sqlite_storage_parts_for_db(Arc::new(std::sync::Mutex::new(db)))
}

/// 用调用方主库构造宿主持久化装配面（集成测试自建库时复用；与 `setup_host`
/// 同一份五件套绑定，不复制第二份装配语义）
pub fn sqlite_storage_parts_for_db(
    db: Arc<std::sync::Mutex<Database>>,
) -> wasmnest_desktop_lib::wasm_core::host_api::context::HostStorageParts {
    use wasmnest_desktop_lib::wasm_core::host_api::context::HostStorageParts;
    use wasmnest_desktop_lib::wasm_core::storage::PluginStorage;
    use wasmnest_host_sqlite::{
        SqliteAuthLedger, SqliteKvRepository, SqlitePluginDbFactory, SqliteSecretsStore, SqliteSettingsStore,
    };

    HostStorageParts {
        storage: Arc::new(PluginStorage::from_ports(
            Arc::new(SqliteKvRepository::new(db.clone())),
            Arc::new(SqliteAuthLedger::new(db.clone())),
        )),
        settings: Arc::new(SqliteSettingsStore::new(db.clone())),
        secrets: Arc::new(SqliteSecretsStore::new(db)),
        plugin_db_factory: Arc::new(SqlitePluginDbFactory::new()),
        plugin_db_root: Some(wasmnest_desktop_lib::wasm_core::test_support::plugin_db_root()),
        events: None,
        prompts: None,
        paths: Arc::new(wasmnest_desktop_lib::wasm_core::host_api::ports::UnimplementedHostPaths),
    }
}
// 常用类型 re-export（05c 批量迁移文件的公共面；pty 一族见文末 host-pty 段）
pub use wasmnest_desktop_lib::db::Database;
pub use wasmnest_desktop_lib::plugin::domains::pty::HostPtyPorts;
pub use wasmnest_desktop_lib::system::config::AppConfig;
pub use wasmnest_desktop_lib::wasm_core::config::CallModel;
pub use wasmnest_desktop_lib::wasm_core::host_api::context::WasmHostContext;
pub use wasmnest_desktop_lib::wasm_core::manager::host::PluginHost;
pub use wasmnest_desktop_lib::wasm_core::manager::host::{GuestOp, GuestReply};
pub use wasmnest_desktop_lib::wasm_core::manager::types::{LoadedPlugin, PluginSource};
pub use wasmnest_desktop_lib::wasm_core::manifest::{PluginKind, PluginManifest, PluginState, PluginType};
pub use wasmnest_desktop_lib::wasm_core::runtime::{LoadedWasmPlugin, WasmRuntime};
pub use wasmnest_desktop_lib::wasm_core::storage::PluginStorage;

/// 随包内置插件目录（与 pty_session_chain 的 `bundled_plugins_dir` 同规则）
pub fn bundled_plugins_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/plugins/desktop")
}

/// 系统组件 fixture 插件 ID（与 packages/plugin-system-test 的 manifest 一致）
pub const TEST_SYSTEM_PLUGIN_ID: &str = "com.wasmnest.system-test";

/// WASM 测试组件插件 ID（SDK fixture 合集 `plugin-sdk-fixtures`，与 wasm-core
/// host.rs mod tests 的 `TEST_WASM_PLUGIN_ID` 同值）
pub const TEST_WASM_PLUGIN_ID: &str = "com.wasmnest.sdk-test";

// ==================== 宿主装配（方案 B：PluginHost::new 真实路径） ====================

/// 构造无头测试宿主（app_handle = None；**真实装配路径**）
///
/// 与 wasm-core 内 scaffold 的 `setup_host`（结构体字面量 + 私有字段）不同：
/// 本实现走 `PluginHost::new`——inventory 静态注册 + 真实插件目录扫描 +
/// 生产装配链（monitor / owner_sink / 能力域端口 / task engine / 单元执行器）。
/// 随包插件目录指向真实产物 `resources/plugins/desktop`（不建临时副本）。
///
/// 无头差异：app_handle / peer_ctx_provider 传 None（依赖前端事件的宿主能力
/// 降级）；插件私有库根注入进程级临时目录（认证中心私有库真源可达——
/// `PluginHost::new` 不设，生产由 app_handle 派生）。
pub async fn setup_host() -> Arc<PluginHost> {
    let host = PluginHost::new(
        host_storage_parts(),
        &bundled_plugins_dir(),
        &host_user_plugins_dir(),
        host_assembly_parts(),
    )
    .await;

    // 插件安装包读取/展开端口（与生产 bootstrap 同款装配；安装链测试依赖）
    host.set_archive_reader(std::sync::Arc::new(wasmnest_plugin_archive::ZipPluginArchive::new()));

    host
}

/// 构造两段式宿主：只扫描清单，不编译任何 WASM；首次激活时按需加载
///
/// 与 [`setup_host`] 共用同一套持久化 / 端事实装配，唯一差别是构造入口
/// `PluginHost::scan`——用于验证「清单先出、WASM 按需编译」。
pub async fn setup_scanned_host(plugins_dir: &Path) -> Arc<PluginHost> {
    let host = PluginHost::scan(
        host_storage_parts(),
        plugins_dir,
        &host_user_plugins_dir(),
        host_assembly_parts(),
    )
    .await;

    host.set_archive_reader(std::sync::Arc::new(wasmnest_plugin_archive::ZipPluginArchive::new()));

    host
}

/// AppConfig 初始化（与 wasm-core 测试同策略；重复 init 幂等）
fn ensure_test_config() {
    static CONFIG_INIT: std::sync::Once = std::sync::Once::new();
    CONFIG_INIT.call_once(|| {
        let mut config = wasmnest_desktop_lib::system::config::AppConfig::default();
        config.network.port = 8765;
        wasmnest_desktop_lib::system::config::AppConfig::init(config);
    });
}

/// 无头测试宿主的持久化装配面（内存 SQLite + 进程级临时私有库根）
fn host_storage_parts() -> wasmnest_desktop_lib::wasm_core::host_api::context::HostStorageParts {
    ensure_test_config();

    let db = Arc::new(std::sync::Mutex::new(
        Database::new(&PathBuf::from(":memory:")).expect("memory db"),
    ));
    db.lock().expect("db lock").init_schema().expect("init schema");

    let storage = std::sync::Arc::new(wasmnest_desktop_lib::wasm_core::storage::PluginStorage::from_ports(
        std::sync::Arc::new(wasmnest_host_sqlite::SqliteKvRepository::new(db.clone())),
        std::sync::Arc::new(wasmnest_host_sqlite::SqliteAuthLedger::new(db.clone())),
    ));
    let plugin_db_root = std::env::temp_dir().join(format!("wasmnest-hosttest-pluginroot-{}", std::process::id()));
    wasmnest_desktop_lib::wasm_core::host_api::context::HostStorageParts {
        storage,
        settings: std::sync::Arc::new(wasmnest_host_sqlite::SqliteSettingsStore::new(db.clone())),
        secrets: std::sync::Arc::new(wasmnest_host_sqlite::SqliteSecretsStore::new(db)),
        plugin_db_factory: std::sync::Arc::new(wasmnest_host_sqlite::SqlitePluginDbFactory::new()),
        plugin_db_root: Some(plugin_db_root),
        events: None,
        prompts: None,
        paths: std::sync::Arc::new(wasmnest_desktop_lib::wasm_core::host_api::ports::UnimplementedHostPaths),
    }
}

/// 用户插件目录（zip 安装目标；测试用进程级临时目录）
fn host_user_plugins_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("wasmnest-hosttest-userplugins-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("user plugins dir");
    dir
}

/// 无头测试宿主的端事实装配面（桌面 ABI 形态 + 桌面 host facts）
fn host_assembly_parts() -> wasmnest_desktop_lib::wasm_core::manager::host::HostAssemblyParts {
    wasmnest_desktop_lib::wasm_core::manager::host::HostAssemblyParts {
        first_party_dirs: Vec::new(),
        abi: wasmnest_wasm_core::runtime::AbiPolicy {
            form: Some(wasmnest_desktop_lib::wasm_core::runtime::FORM_COMPONENT),
        },
        host_facts: std::sync::Arc::new(wasmnest_desktop_lib::plugin::host::host_facts::DesktopHostFacts),
        platform_picker: None,
        service_registry: None,
    }
}

/// 构造一个最小 LoadedPlugin（manifest 含 storage + terminal:input 权限）
pub fn make_plugin(id: &str, source: PluginSource, state: PluginState) -> LoadedPlugin {
    LoadedPlugin {
        manifest: PluginManifest {
            id: id.to_string(),
            name: format!("Test {}", id),
            version: "1.0.0".to_string(),
            main: "index.ts".to_string(),
            permissions: vec!["storage".to_string(), "terminal:input".to_string()],
            plugin_type: PluginType::Frontend,
            // 余下字段取 Default，避免 SDK 追加可选字段时本夹具编译红
            ..Default::default()
        },
        state,
        extension_path: String::new(),
        activated_at: None,
        source,
    }
}

// ==================== WASM 测试组件装配 ====================

/// 将 SDK fixture 组件实例化并注入宿主（plugins + 装配条目双表）
///
/// 返回插件 ID；组件 invoke 内 host_storage 读回的 key 预写入
/// `component-test-key`。extension_path 指向临时目录（invoke 的
/// resource_dir 注入断言用）。
pub async fn setup_wasm_plugin(host: &PluginHost, tmp_dir: &tempfile::TempDir) -> String {
    setup_wasm_plugin_with_model(host, tmp_dir, CallModel::Mutex).await
}

/// 同上，但显式指定调用模型（两模型对照用例：不必改全局配置，可并行跑）
pub async fn setup_wasm_plugin_with_model(
    host: &PluginHost,
    tmp_dir: &tempfile::TempDir,
    call_model: CallModel,
) -> String {
    let component = host
        .wasm_runtime()
        .compile_component(&sdk_fixture_artifact_bytes("sdk"))
        .expect("compile test component");
    let plugin = host
        .wasm_runtime()
        .instantiate_component(&component, TEST_WASM_PLUGIN_ID, host.wasm_host_ctx().clone(), &[], None)
        .expect("instantiate test component");

    host.storage()
        .set(TEST_WASM_PLUGIN_ID, "component-test-key", serde_json::json!({"k": "v"}))
        .await
        .expect("preset storage key");

    let extension_path = tmp_dir.path().to_string_lossy().to_string();
    host.install_instance(TEST_WASM_PLUGIN_ID, plugin, call_model).await;

    let mut loaded = make_plugin(TEST_WASM_PLUGIN_ID, PluginSource::Wasm, PluginState::Loaded);
    loaded.manifest.rust_library = "wasmnest_plugin_component_test".to_string();
    loaded.extension_path = extension_path;
    host.plugins()
        .write()
        .await
        .insert(TEST_WASM_PLUGIN_ID.to_string(), loaded);

    TEST_WASM_PLUGIN_ID.to_string()
}

/// 实例化系统组件 fixture 并注入宿主（kind=System，探测断言含 host-storage）
pub async fn setup_system_component(host: &PluginHost, tmp_dir: &tempfile::TempDir) -> String {
    let component = host
        .wasm_runtime()
        .compile_component(&system_test_artifact_bytes())
        .expect("compile system test component");
    let plugin = host
        .wasm_runtime()
        .instantiate_component(
            &component,
            TEST_SYSTEM_PLUGIN_ID,
            host.wasm_host_ctx().clone(),
            &[],
            None,
        )
        .expect("instantiate system test component");
    // 实例化探测：plugin-system world 的 host-storage 导出应被识别为可路由能力
    assert_eq!(
        plugin.exported_capabilities(),
        &["host-storage".to_string()],
        "system component must export host-storage capability"
    );

    host.install_instance(TEST_SYSTEM_PLUGIN_ID, plugin, CallModel::Mutex)
        .await;

    let mut loaded = make_plugin(TEST_SYSTEM_PLUGIN_ID, PluginSource::Wasm, PluginState::Loaded);
    loaded.manifest.rust_library = "wasmnest_plugin_system_test".to_string();
    loaded.manifest.kind = PluginKind::BasicService;
    loaded.extension_path = tmp_dir.path().to_string_lossy().to_string();
    host.plugins()
        .write()
        .await
        .insert(TEST_SYSTEM_PLUGIN_ID.to_string(), loaded);

    TEST_SYSTEM_PLUGIN_ID.to_string()
}

// ==================== host-websocket 域测试基建（票 05c 自 runtime.rs mod tests 迁入） ====================

/// WS 客户端类型（tokio-tungstenite 直连 ws://，与集成测试同构）
pub type WsTestClient = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// 探测空闲端口（OS 分配后立即释放，交给宿主服务器绑定）
pub fn ws_pick_free_port() -> u16 {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("probe free port");
    listener.local_addr().expect("probed port").port()
}

/// 读客户端下一条业务帧（跳过心跳帧），超时返回 `None`
pub async fn ws_client_recv(
    client: &mut WsTestClient,
    timeout: std::time::Duration,
) -> Option<tokio_tungstenite::tungstenite::Message> {
    use futures_util::StreamExt;
    use tokio_tungstenite::tungstenite::Message;
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return None;
        }
        match tokio::time::timeout(remaining, client.next()).await {
            Ok(Some(Ok(msg))) => match msg {
                Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => continue,
                other => return Some(other),
            },
            _ => return None,
        }
    }
}

/// 轮询 `ws-list-clients` 直到在线客户端数达到期望（注册表登记为异步）
pub async fn ws_wait_clients(
    plugin: &Arc<Mutex<LoadedWasmPlugin>>,
    endpoint_id: &str,
    expected: usize,
) -> Vec<serde_json::Value> {
    let args = serde_json::json!({ "endpointId": endpoint_id }).to_string();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let raw = {
            let mut guard = plugin.lock().await;
            guard.invoke_command("ws-list-clients", &args).expect("ws-list-clients")
        };
        let clients: Vec<serde_json::Value> = serde_json::from_str::<serde_json::Value>(&raw)
            .expect("ws-list-clients json")["clients"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if clients.len() == expected || std::time::Instant::now() >= deadline {
            return clients;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

/// 读 fixture 的 `ws-state` 快照（锁在返回前释放，避免阻塞帧投递）
pub async fn ws_fixture_state(plugin: &Arc<Mutex<LoadedWasmPlugin>>) -> serde_json::Value {
    let raw = {
        let mut guard = plugin.lock().await;
        guard.invoke_command("ws-state", "{}").expect("ws-state")
    };
    serde_json::from_str::<serde_json::Value>(&raw).expect("ws-state json")
}

/// host-websocket fixture e2e 串行锁
///
/// 三个用例共用 fixture 常量属主 id（`com.wasmnest.ws-test`，宿主侧连接表 / 端点表 /
/// 事件 topic 均按属主**进程级全局**登记），彼此 `purge_for_plugin` 会清掉对方的
/// 连接与端点（并行时现象：握手 404、连接被回收）。libtest 并行执行下必须串行。
static WS_FIXTURE_E2E_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// 取得 fixture e2e 串行锁（跨用例共享全局表；中毒后取回内部值继续）
pub fn lock_ws_fixture_e2e() -> std::sync::MutexGuard<'static, ()> {
    WS_FIXTURE_E2E_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// fixture e2e 兜底超时：把「挂起（疑似死锁）」变成明确失败
///
/// 历史踩点：插件投递任务占住 actix arbiter → 用例无限挂起（无超时则整轮
/// `cargo test` 永不返回）。上限取 60s（正常用例秒级完成）。
pub const WS_E2E_TIMEOUT_SECS: u64 = 60;

/// 以兜底超时驱动 e2e 主体
pub async fn ws_e2e_guard<F>(label: &str, fut: F) -> F::Output
where
    F: std::future::Future,
{
    match tokio::time::timeout(std::time::Duration::from_secs(WS_E2E_TIMEOUT_SECS), fut).await {
        Ok(out) => out,
        Err(_) => {
            panic!("{label}: 超过 {WS_E2E_TIMEOUT_SECS}s 未完成（疑似死锁；检查投递任务是否占住 actix arbiter）")
        }
    }
}

/// 轮询快照直到谓词命中或超时（帧与事件均为异步投递，不能单次读取断言）
pub async fn ws_poll_state(
    plugin: &Arc<Mutex<LoadedWasmPlugin>>,
    pred: impl Fn(&serde_json::Value) -> bool,
    timeout: std::time::Duration,
) -> serde_json::Value {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        let state = ws_fixture_state(plugin).await;
        if pred(&state) || std::time::Instant::now() >= deadline {
            return state;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

/// 快照中是否含指定 kind 的帧（`text` 为 Some 时要求文本一致）
pub fn ws_has_frame(state: &serde_json::Value, kind: &str, text: Option<&str>) -> bool {
    state["frames"]
        .as_array()
        .map(|frames| {
            frames
                .iter()
                .any(|f| f["kind"] == kind && text.map(|t| f["text"] == t).unwrap_or(true))
        })
        .unwrap_or(false)
}

/// 快照中首个指定 kind 帧的载荷长度
pub fn ws_frame_len(state: &serde_json::Value, kind: &str) -> Option<u64> {
    state["frames"]
        .as_array()?
        .iter()
        .find(|f| f["kind"] == kind)?
        .get("len")?
        .as_u64()
}

/// 快照中指定 topic 的事件 payload
pub fn ws_event_payload(state: &serde_json::Value, topic: &str) -> Option<serde_json::Value> {
    state["events"]
        .as_array()?
        .iter()
        .find(|e| e["topic"] == topic)
        .map(|e| e["payload"].clone())
}

/// 正向认证用例的 skip 判定（v33 起认证判定在认证中心插件，无头 harness 装不出
/// 隔离的 AppContext；正向认证覆盖见 `ws_auth_rules.rs` / `http_auth_biometric.rs`）
pub fn positive_auth_needs_dedicated_binary(test: &str) -> bool {
    eprintln!(
        "[skip] {test}: 需要正向认证（中心签发 → 首消息认证 → 业务帧往返），\
         但 v33 之后认证判定在认证中心插件里，宿主侧调用需要 AppContext——\
         无头 harness 装不出隔离的 AppContext。正向认证覆盖见 \
         tests/ws_auth_rules.rs 与 tests/http_auth_biometric.rs。"
    );
    true
}

// ==================== host-pty 域测试基建（票 02 批次 02 自 wasm-core runtime.rs 迁入） ====================
//
// 一族用例（`pty_e2e` / `terminal_output_perf`）共用：fixture 常量属主 id
// （`com.wasmnest.pty-test` / `com.wasmnest.term-perf`）在宿主侧 PTY 注册表按属主
// **进程级全局**登记，彼此 purge 会清对方句柄 ⇒ 用例并行必须串行（libtest 默认并行）。
// 迁宿主的理由：这些用例跨 crate（wasm-core 运行时 + pty-engine 域 + 宿主 adapter），
// 跨 crate 集成测试一律住宿主 `src-tauri/tests/`（wasm-core 已不依赖 pty-engine）。

/// host-pty fixture e2e 串行锁（中毒后取回内部值继续）
static PTY_FIXTURE_E2E_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// 取得 host-pty fixture e2e 串行锁
pub fn lock_pty_fixture_e2e() -> std::sync::MutexGuard<'static, ()> {
    PTY_FIXTURE_E2E_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// 构建 host-pty fixture 插件（合集 `packages/plugin-sdk-fixtures` `feature = "pty"`，ABI v16）
///
/// **只读不建**：产物由 wasm-core 测试（component_e2e / sdk_e2e 等）构建到共享夹具目录
/// `wasmnest-desktop/target/fixtures/wasm32-wasip3/`；缺失即 panic 并提示先跑 wasm-core 测试
/// （与 `sdk_fixture_artifact_bytes` 同口径——宿主测试不承担 fixture 构建）。
pub fn build_pty_test_component() -> Vec<u8> {
    sdk_fixture_artifact_bytes("pty")
}

/// fixture 命令的 error 载荷（`wasm_entry!` 把 guest Err 编码为 `{"error": ...}`
/// 字符串返回，不上抛为 trap）
pub fn pty_command_error(raw: &str) -> String {
    let value: serde_json::Value = serde_json::from_str(raw).expect("command json");
    value["error"]
        .as_str()
        .unwrap_or_else(|| panic!("期望 error 载荷，got: {raw}"))
        .to_string()
}

/// guest error 载荷 → `Some(错误文案)`；成功载荷 → `None`（矩阵分格自带命令名定位）
pub fn pty_error_of(raw: &str) -> Option<String> {
    serde_json::from_str::<serde_json::Value>(raw)
        .expect("command json")
        .get("error")
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

/// 轮询至 PTY 句柄被摘除，返回 `not found` 文案
///
/// kill / 自然退出后引擎进入只读窗口（`EXIT_READ_WINDOW`，环供退出处理器取尾段），
/// 期间 `pty-is-running` 返回 `{running:false}`，窗口到期才摘除并转为不可寻址。
pub async fn wait_pty_handle_retired(plugin: &Arc<Mutex<LoadedWasmPlugin>>, pty_id: &str) -> String {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let raw = {
            let mut guard = plugin.lock().await;
            guard
                .invoke_command("pty-is-running", &serde_json::json!({ "ptyId": pty_id }).to_string())
                .expect("pty-is-running call")
        };
        if let Some(err) = pty_error_of(&raw) {
            return err;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "句柄必须在 5s 内摘除（只读窗口到期），got: {raw}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

/// `data` 字段（list<u8>）→ 文本（PTY 输出含控制字符，按 lossy 处理）
pub fn pty_fetched_text(value: &serde_json::Value) -> String {
    let bytes: Vec<u8> = value
        .get("data")
        .and_then(|d| d.as_array())
        .map(|a| a.iter().filter_map(|v| v.as_u64().map(|n| n as u8)).collect())
        .unwrap_or_default();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// 经 fixture 的 `pty-ring-fetch` 命令按游标拉取一次
pub async fn pty_fixture_fetch(
    plugin: &Arc<Mutex<LoadedWasmPlugin>>,
    pty_id: &str,
    from_offset: u64,
) -> serde_json::Value {
    let args = serde_json::json!({ "ptyId": pty_id, "fromOffset": from_offset, "maxBytes": 4096 }).to_string();
    let raw = {
        let mut guard = plugin.lock().await;
        guard.invoke_command("pty-ring-fetch", &args).expect("pty-ring-fetch")
    };
    serde_json::from_str(&raw).expect("pty-ring-fetch json")
}

/// 轮询拉取直到输出含 `want`（真 PTY 产出异步：断言内容，不断言时序）
pub async fn pty_fetch_until(plugin: &Arc<Mutex<LoadedWasmPlugin>>, pty_id: &str, want: &str) -> serde_json::Value {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let fetched = pty_fixture_fetch(plugin, pty_id, 0).await;
        if pty_fetched_text(&fetched).contains(want) || std::time::Instant::now() >= deadline {
            return fetched;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

/// 加载并激活一个 host-pty fixture 实例（编译组件 + 接线 dispatcher + activate 订阅）
pub async fn pty_activate_fixture(
    runtime: &WasmRuntime,
    ctx: &Arc<WasmHostContext>,
    plugin_id: &str,
) -> Arc<Mutex<LoadedWasmPlugin>> {
    let component = runtime
        .compile_component(&build_pty_test_component())
        .expect("compile pty fixture component");
    let plugin = Arc::new(Mutex::new(
        runtime
            .instantiate_component(&component, plugin_id, Arc::clone(ctx), &[], None)
            .expect("instantiate pty fixture"),
    ));
    ctx.message_bus
        .set_dispatcher(Arc::new(TestInstanceDispatcher {
            instances: Arc::new(RwLock::new(HashMap::from([(plugin_id.to_string(), plugin.clone())]))),
        }))
        .await;
    plugin.lock().await.activate().expect("activate pty fixture");
    plugin
}

/// fixture 命令调用（成功路径）：返回解析后的 JSON 载荷
pub async fn pty_fixture_call(
    plugin: &Arc<Mutex<LoadedWasmPlugin>>,
    command: &str,
    args: serde_json::Value,
) -> serde_json::Value {
    let raw = {
        let mut guard = plugin.lock().await;
        guard
            .invoke_command(command, &args.to_string())
            .unwrap_or_else(|e| panic!("{command} 调用失败: {e}"))
    };
    let value: serde_json::Value = serde_json::from_str(&raw).expect("command json");
    assert!(value.get("error").is_none(), "{command} 期望成功载荷，got: {value}");
    value
}

/// 读 fixture 已收事件列表（`<owner>::pty:exit` 投递事实源）
pub async fn pty_fixture_events(plugin: &Arc<Mutex<LoadedWasmPlugin>>) -> Vec<serde_json::Value> {
    let state = pty_fixture_call(plugin, "pty-state", serde_json::json!({})).await;
    state["events"].as_array().cloned().unwrap_or_default()
}

/// 轮询 fixture 事件直至出现指定 ptyId 的退出事件（宿主→guest 投递异步）
pub async fn pty_wait_exit_event(plugin: &Arc<Mutex<LoadedWasmPlugin>>, pty_id: &str) -> serde_json::Value {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        if let Some(event) = pty_fixture_events(plugin)
            .await
            .into_iter()
            .find(|e| e["payload"]["ptyId"] == pty_id)
        {
            return event;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "属主插件必须在超时前收到 {pty_id} 的 pty:exit 事件"
        );
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}
