//! 宿主侧测试上下文构造（T09 / issue #29）
//!
//! T09 起核心不再持主库连接、也不再提供 `test_support::build_host_ctx_at`：
//! 真实 SQLite 仓储是**宿主**的装配事实。本模块保留原 helper 的签名，供宿主域
//! 单测（fs / ws / http / auth / notify / task / timer / process / app / clipboard /
//! connection）零改动取上下文。
//!
//! 只用于 dev/test 构建（`debug_assertions`）：release 二进制不编入。

use std::path::Path;
use std::sync::Arc;

use wasmnest_host_sqlite::{
    Database, SqliteAuthLedger, SqliteKvRepository, SqlitePluginDbFactory, SqliteSecretsStore, SqliteSettingsStore,
};
use wasmnest_wasm_core::bus::MessageBus;
use wasmnest_wasm_core::host_api::context::NoopCapabilityProvider;
use wasmnest_wasm_core::host_api::context::{HostStorageParts, WasmHostContext};
use wasmnest_wasm_core::permission::PermissionManager;
use wasmnest_wasm_core::security::fs_auth::FsAuthChecker;
use wasmnest_wasm_core::storage::PluginStorage;

/// 构造轻量宿主上下文（内存库默认；`Some(path)` = 文件后备库，持久化用例用）
pub fn build_host_ctx_at(db_path: Option<&Path>) -> Arc<WasmHostContext> {
    let db = match db_path {
        Some(path) => Database::new(path).expect("open db"),
        None => Database::new(Path::new(":memory:")).expect("in-memory db"),
    };
    db.init_schema().expect("init schema");
    let db = Arc::new(std::sync::Mutex::new(db));

    let storage = Arc::new(PluginStorage::from_ports(
        Arc::new(SqliteKvRepository::new(db.clone())),
        Arc::new(SqliteAuthLedger::new(db.clone())),
    ));
    let parts = HostStorageParts {
        storage: storage.clone(),
        settings: Arc::new(SqliteSettingsStore::new(db.clone())),
        secrets: Arc::new(SqliteSecretsStore::new(db)),
        plugin_db_factory: Arc::new(SqlitePluginDbFactory::new()),
        plugin_db_root: Some(std::env::temp_dir().join(format!("wasmnest-plugin-dbs-{}", std::process::id()))),
        events: None,
        prompts: None,
        paths: Arc::new(wasmnest_wasm_core::host_api::ports::UnimplementedHostPaths),
    };
    let permission = Arc::new(PermissionManager::new());
    let fs_auth = Arc::new(FsAuthChecker::new(storage, None, Vec::new()));
    Arc::new(WasmHostContext::new(
        parts,
        permission,
        fs_auth,
        Arc::new(MessageBus::new()),
        Arc::new(NoopCapabilityProvider),
    ))
}
