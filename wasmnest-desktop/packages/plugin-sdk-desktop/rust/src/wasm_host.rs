//! WASM 插件侧宿主 API 绑定（Component Model 形态，迁移阶段 B）
//!
//! [`WasmHost`] 以组件 import 后端实现 `host/*` 全部功能 trait，
//! 插件通过这些调用访问宿主能力。编译为 WASM 组件时，调用 wit-bindgen
//! 生成的 import 函数（`crate::wasm::wasmnest::plugin::<iface>::<fn>`），
//! 宿主侧由 `wasm_runtime::component` 的 `add_to_linker` 注册的 Host trait 响应。
//!
//! 与旧 ABI（extern "C" + (ptr,len) 内存搬运）的差异：
//! - 内存搬运由绑定层处理，无 alloc/dealloc 配对，杜绝泄漏
//! - 错误经 WIT `result<T, string>` 透传宿主可读消息（旧 ABI 仅 -1 状态码）
//! - 日志不再附带插件调用点 file/line（WIT host-log 暂无该通道，见契约注释）
//!
//! 插件身份（plugin_id）由宿主侧 Caller state 维护并注入各 import，
//! 插件侧无需持有 —— `WasmHost` 是无状态 unit struct。
//! trait 签名（`host/*` 定义）保持不变，插件业务代码零改动。

use crate::host::{
    AudioDeviceInfo, AudioLevelSnapshot, AudioRingFetch, BrowserCapturedPage, BrowserImageFormat,
    BrowserRenderRequest, BrowserRenderResponse, BrowserWaitUntil, ConfigKey, CryptoKeypair,
    FsDirEntry, FsStat, HostApp, HostAudio, HostAuth, HostBrowser, HostBus, HostClipboard,
    HostConfig, HostConnection, HostCrypto, HostError, HostEvents, HostFs, HostHttp, HostLog,
    HostMdns, HostMetrics, HostNotify, HostPeer, HostPlatform, HostPluginDatabase, HostProcess,
    HostPty, HostPtyStream, HostStorage, HostTask, HostTunnel, HostWebsocket, HostWorker,
    NotifyOptions, PeerNodeConfig, PeerNodeInfo, ProcessSyncResult, PtyRingFetch, TunnelConfig,
    TunnelExposeConfig,
};
use crate::wasm::wasmnest::app::host_app;
use crate::wasm::wasmnest::audio::host_audio;
use crate::wasm::wasmnest::auth_center::host_auth_center;
use crate::wasm::wasmnest::browser::host_browser;
use crate::wasm::wasmnest::clipboard::host_clipboard;
use crate::wasm::wasmnest::connection_registry::host_connection_registry;
use crate::wasm::wasmnest::crypto::host_crypto;
use crate::wasm::wasmnest::fs_desktop::host_fs_desktop;
use crate::wasm::wasmnest::http::host_http;
use crate::wasm::wasmnest::http_endpoint::host_http_endpoint;
use crate::wasm::wasmnest::mdns::host_mdns;
use crate::wasm::wasmnest::notify::host_notify;
use crate::wasm::wasmnest::peer::host_peer;
use crate::wasm::wasmnest::platform_desktop::host_platform_desktop;
use crate::wasm::wasmnest::plugin::host_bus;
use crate::wasm::wasmnest::plugin::host_config;
use crate::wasm::wasmnest::plugin::host_events;
use crate::wasm::wasmnest::plugin::host_fs;
use crate::wasm::wasmnest::plugin::host_log;
use crate::wasm::wasmnest::plugin::host_metrics;
use crate::wasm::wasmnest::plugin::host_platform;
use crate::wasm::wasmnest::plugin::host_plugin_database;
use crate::wasm::wasmnest::plugin::host_storage;
use crate::wasm::wasmnest::plugin::host_worker;
use crate::wasm::wasmnest::process::host_process;
use crate::wasm::wasmnest::pty::host_pty;
use crate::wasm::wasmnest::pty::host_pty_stream;
use crate::wasm::wasmnest::task::host_task;
use crate::wasm::wasmnest::timer::host_timer;
use crate::wasm::wasmnest::tunnel::host_tunnel;
use crate::wasm::wasmnest::ws::host_websocket;
use crate::wasm::wasmnest::ws_server::host_websocket_server;

/// 宿主 API 绑定（WASM 插件侧）
///
/// 无状态 unit struct，通过组件 import 调用宿主注册的 host 接口。
/// 实现了 `host/*` 模块的全部功能 trait（自动获得 `HostApi` 聚合 trait）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WasmHost;

/// 宿主错误 → SDK HostError（WIT `result<T, string>` 的错误串即宿主可读消息）
fn host_err(api: &str, msg: String) -> HostError {
    HostError::custom(-1, format!("{}: {}", api, msg))
}

/// 宿主返回的 JSON 字符串 → serde_json::Value
fn parse_json(api: &str, s: String) -> Result<serde_json::Value, HostError> {
    serde_json::from_str(&s)
        .map_err(|e| HostError::custom(-1, format!("{}: invalid JSON from host: {}", api, e)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_host_err_format() {
        // WIT result<T, string> 的错误串 → HostError：code 固定 -1，消息带 API 名前缀
        let e = host_err("db_execute", "permission denied".to_string());
        assert_eq!(e.code, -1);
        assert_eq!(e.message, "db_execute: permission denied");
    }

    #[test]
    fn test_parse_json_valid() {
        let v = parse_json("storage_get", "{\"k\": 1}".to_string()).unwrap();
        assert_eq!(v, serde_json::json!({ "k": 1 }));
    }

    #[test]
    fn test_parse_json_invalid_reports_api() {
        // 解析失败时错误消息必须包含 API 名，插件据此定位宿主侧问题
        let e = parse_json("session_get", "not json".to_string()).unwrap_err();
        assert_eq!(e.code, -1);
        assert!(e.message.contains("session_get"), "got: {}", e.message);
        assert!(e.message.contains("invalid JSON from host"));
    }
}

// ==================== HostAuth（v15 secret-store + v18 认证记录面） ====================

impl HostAuth for WasmHost {
    fn auth_secret_get(&self, key: &str) -> Result<Option<String>, HostError> {
        host_auth_center::secret_get(key).map_err(|e| host_err("auth_secret_get", e))
    }

    fn auth_secret_set(&self, key: &str, value: &str) -> Result<(), HostError> {
        host_auth_center::secret_set(key, value).map_err(|e| host_err("auth_secret_set", e))
    }

    fn auth_secret_delete(&self, key: &str) -> Result<(), HostError> {
        host_auth_center::secret_delete(key).map_err(|e| host_err("auth_secret_delete", e))
    }

    fn auth_secret_keys(&self) -> Result<Vec<String>, HostError> {
        host_auth_center::secret_keys().map_err(|e| host_err("auth_secret_keys", e))
    }

    fn auth_setting_set(&self, key: &str, value: &str) -> Result<(), HostError> {
        host_auth_center::auth_setting_set(key, value).map_err(|e| host_err("auth_setting_set", e))
    }

    fn auth_link_identity_parts(&self) -> Result<Option<serde_json::Value>, HostError> {
        host_auth_center::link_identity_parts()
            .map_err(|e| host_err("auth_link_identity_parts", e))
            .and_then(|v| match v {
                Some(s) => parse_json("auth_link_identity_parts", s).map(Some),
                None => Ok(None),
            })
    }

    // v33（ADR 0033）：`auth_device_token_issue` / `auth_device_token_verify` 随
    // WIT `host-auth` 两函数一起退役——入场密钥的签发/验签归认证中心自持，宿主不再
    // 持有设备 JWT 密码学。密钥材料仍经 `auth_secret_get/set` 出入（属主隔离）。
    // v34（B-downsink）：`auth_biometric_credential_bound` /
    // `auth_biometric_verify_signature` / `auth_biometric_credential_bind` 随 WIT
    // `host-auth` 三函数一起退役——生物凭证公钥托管与验签执行下沉认证中心插件
    // 私有库（`auth_records::biometric_key_*` + WASM 内 p256），宿主不再持有任何
    // 设备侧凭证材料。

    // ==================== v32：认证中心显式注册 + 组合式认证原语（ADR 0031） ====================
    // 认证中心角色经注册表显式登记（唯一性仲裁在宿主），methods 声明式列表宿主
    // 不解释；auth-method-invoke 零解析窄转发（宿主只校验 method 在注册表内）。

    fn auth_center_register(&self, methods: Vec<String>) -> Result<String, HostError> {
        host_auth_center::auth_center_register(&methods)
            .map_err(|e| host_err("auth_center_register", e))
    }

    fn auth_center_unregister(&self) -> Result<(), HostError> {
        host_auth_center::auth_center_unregister()
            .map_err(|e| host_err("auth_center_unregister", e))
    }

    fn auth_methods_list(&self) -> Result<Vec<String>, HostError> {
        host_auth_center::auth_methods_list().map_err(|e| host_err("auth_methods_list", e))
    }

    fn auth_method_invoke(&self, method: &str, params: &str) -> Result<String, HostError> {
        host_auth_center::auth_method_invoke(method, params)
            .map_err(|e| host_err("auth_method_invoke", e))
    }
}

// ==================== HostStorage ====================

impl HostStorage for WasmHost {
    fn storage_get(&self, key: &str) -> Result<Option<serde_json::Value>, HostError> {
        match host_storage::get(key).map_err(|e| host_err("storage_get", e))? {
            Some(s) => parse_json("storage_get", s).map(Some),
            None => Ok(None),
        }
    }

    fn storage_set(&self, key: &str, value: &serde_json::Value) -> Result<(), HostError> {
        let val_str = serde_json::to_string(value)
            .map_err(|e| HostError::custom(-1, format!("storage_set: serialize failed: {}", e)))?;
        host_storage::set(key, &val_str).map_err(|e| host_err("storage_set", e))
    }

    fn storage_delete(&self, key: &str) -> Result<(), HostError> {
        host_storage::delete(key).map_err(|e| host_err("storage_delete", e))
    }
}

// ==================== HostPluginDatabase ====================

impl HostPluginDatabase for WasmHost {
    fn plugin_db_execute(&self, sql: &str) -> Result<i32, HostError> {
        host_plugin_database::execute(sql)
            .map(|n| n as i32)
            .map_err(|e| host_err("plugin_db_execute", e))
    }

    fn plugin_db_query(&self, sql: &str) -> Result<Option<serde_json::Value>, HostError> {
        match host_plugin_database::query(sql).map_err(|e| host_err("plugin_db_query", e))? {
            Some(s) => parse_json("plugin_db_query", s).map(Some),
            None => Ok(None),
        }
    }

    fn plugin_db_execute_params(
        &self,
        sql: &str,
        params: &[serde_json::Value],
    ) -> Result<i32, HostError> {
        let params_str = serde_json::to_string(params).unwrap_or_else(|_| "[]".to_string());
        host_plugin_database::execute_params(sql, &params_str)
            .map(|n| n as i32)
            .map_err(|e| host_err("plugin_db_execute_params", e))
    }

    fn plugin_db_query_params(
        &self,
        sql: &str,
        params: &[serde_json::Value],
    ) -> Result<Option<serde_json::Value>, HostError> {
        let params_str = serde_json::to_string(params).unwrap_or_else(|_| "[]".to_string());
        match host_plugin_database::query_params(sql, &params_str)
            .map_err(|e| host_err("plugin_db_query_params", e))?
        {
            Some(s) => parse_json("plugin_db_query_params", s).map(Some),
            None => Ok(None),
        }
    }

    fn plugin_db_execute_batch(&self, sqls: &[String]) -> Result<i32, HostError> {
        let sqls_str = serde_json::to_string(sqls).map_err(|e| {
            HostError::custom(
                -1,
                format!("plugin_db_execute_batch: serialize failed: {}", e),
            )
        })?;
        host_plugin_database::execute_batch(&sqls_str)
            .map(|n| n as i32)
            .map_err(|e| host_err("plugin_db_execute_batch", e))
    }
}

// ==================== HostTerminal（v27 已退役） ====================

// `host-terminal` 整 interface 在 ABI v27 删除（票 10）：`send` 是「宿主替插件往
// 交互终端注入按键」的业务面入口，零生产消费者（属主判定查已清空的内核登记）。
// 插件写自家会话输入走自有命令通道（`session.input` → `session::input_via_pty`）。

// ==================== HostSession（v27 已退役） ====================

// `host-session` 整 interface 在 ABI v27 删除（票 10）：会话真源在
// `com.wasmnest.bedcode` 登记域，宿主侧不再有「会话」原语域。
// 插件要用会话能力一律经 `host-pty`（PTY 引擎）与自家登记域。

// ==================== HostConnection ====================

impl HostConnection for WasmHost {
    /// 走 `host-connection`（票 04）：这份宿主 server 的连接事实
    /// 不随会话原语域退役；权限判据是 `connection:read`。
    fn connections_list(&self) -> Result<serde_json::Value, HostError> {
        let raw = host_connection_registry::connections_list()
            .map_err(|e| host_err("connections_list", e))?;
        parse_json("connections_list", raw)
    }
}

// ==================== HostTimer ====================

impl crate::host::HostTimer for WasmHost {
    fn timer_register(&self, interval_secs: u64, command: &str) -> Result<(), HostError> {
        host_timer::register(interval_secs, command).map_err(|e| host_err("timer_register", e))
    }
}

// ==================== HostProcess ====================

impl HostProcess for WasmHost {
    fn process_run(&self, request_json: &str) -> Result<String, HostError> {
        host_process::run(request_json).map_err(|e| host_err("process_run", e))
    }

    fn process_kill(&self, run_id: &str) -> Result<(), HostError> {
        host_process::kill(run_id).map_err(|e| host_err("process_kill", e))
    }

    fn process_run_sync(&self, request_json: &str) -> Result<ProcessSyncResult, HostError> {
        let json =
            host_process::run_sync(request_json).map_err(|e| host_err("process_run_sync", e))?;
        serde_json::from_str(&json)
            .map_err(|e| HostError::custom(-1, format!("process_run_sync: decode failed: {}", e)))
    }
}

// ==================== HostTask ====================

impl HostTask for WasmHost {
    fn execute_batch(&self, plan_json: &str) -> Result<String, HostError> {
        host_task::execute_batch(plan_json).map_err(|e| host_err("execute_batch", e))
    }

    fn submit(&self, plan_json: &str) -> Result<String, HostError> {
        host_task::submit(plan_json).map_err(|e| host_err("submit", e))
    }

    fn task_status(&self, job_id: &str) -> Result<Option<String>, HostError> {
        host_task::status(job_id).map_err(|e| host_err("task_status", e))
    }

    fn cancel(&self, job_id: &str) -> Result<bool, HostError> {
        host_task::cancel(job_id).map_err(|e| host_err("cancel", e))
    }

    fn list_jobs(&self) -> Result<String, HostError> {
        host_task::list_jobs().map_err(|e| host_err("list_jobs", e))
    }
}

// ==================== HostWorker ====================

impl HostWorker for WasmHost {
    fn submit(&self, worker: &str, input: &str) -> Result<String, HostError> {
        host_worker::submit(worker, input).map_err(|e| host_err("worker_submit", e))
    }

    fn cancel(&self, job_id: &str) -> Result<(), HostError> {
        host_worker::cancel(job_id).map_err(|e| host_err("worker_cancel", e))
    }
}

// ==================== HostApp ====================

impl HostApp for WasmHost {
    fn cli_install(&self, file_name: &str, bin_dir: &str) -> Result<String, HostError> {
        let payload = serde_json::json!({ "file_name": file_name, "bin_dir": bin_dir }).to_string();
        host_app::install_cli(&payload).map_err(|e| host_err("cli_install", e))
    }

    fn cli_uninstall(&self, file_name: &str, bin_dir: &str) -> Result<(), HostError> {
        let payload = serde_json::json!({ "file_name": file_name, "bin_dir": bin_dir }).to_string();
        host_app::uninstall_cli(&payload).map_err(|e| host_err("cli_uninstall", e))
    }

    fn plugin_resource_dir(&self) -> Result<String, HostError> {
        host_app::plugin_resource_dir().map_err(|e| host_err("plugin_resource_dir", e))
    }

    fn path_register(&self, dir: &str) -> Result<(), HostError> {
        let payload = serde_json::json!({ "dir": dir, "scope": "user" }).to_string();
        host_app::register_path(&payload).map_err(|e| host_err("path_register", e))
    }

    fn path_unregister(&self, dir: &str) -> Result<(), HostError> {
        let payload = serde_json::json!({ "dir": dir, "scope": "user" }).to_string();
        host_app::unregister_path(&payload).map_err(|e| host_err("path_unregister", e))
    }
}

// ==================== HostEvents ====================

impl HostEvents for WasmHost {
    fn emit_event(&self, event_name: &str, payload: &serde_json::Value) {
        let payload_str = serde_json::to_string(payload).unwrap_or_default();
        host_events::emit(event_name, &payload_str);
    }
}

// ==================== HostNotify（共享域契约 host-notify） ====================

impl HostNotify for WasmHost {
    fn notify(&self, title: &str, body: &str, options: &NotifyOptions) -> Result<(), HostError> {
        let options_json = serde_json::to_string(options)
            .map_err(|e| HostError::custom(-1, format!("notify: serialize options failed: {e}")))?;
        host_notify::notify(title, body, &options_json).map_err(|e| host_err("notify", e))
    }
}

// ==================== HostClipboard（共享域契约 host-clipboard） ====================

impl HostClipboard for WasmHost {
    fn clipboard_read_text(&self) -> Result<Option<String>, HostError> {
        host_clipboard::read_text().map_err(|e| host_err("clipboard_read_text", e))
    }

    fn clipboard_write_text(&self, text: &str) -> Result<(), HostError> {
        host_clipboard::write_text(text).map_err(|e| host_err("clipboard_write_text", e))
    }
}

// ==================== HostBrowser ====================

impl HostBrowser for WasmHost {
    /// WIT 请求的 `allow-private-network` **恒为 false**，且在这里字面写死：
    /// 私网放行只由宿主按用户对该 origin 的既有授权记录裁决，插件不能申请。
    fn browser_fetch_rendered(
        &self,
        request: &BrowserRenderRequest,
    ) -> Result<BrowserRenderResponse, HostError> {
        let wit_request = host_browser::Request {
            url: request.url.clone(),
            wait_until: match request.wait_until {
                BrowserWaitUntil::Load => host_browser::WaitUntil::Load,
                BrowserWaitUntil::DomContentLoaded => host_browser::WaitUntil::DomContentLoaded,
                BrowserWaitUntil::NetworkIdle => host_browser::WaitUntil::NetworkIdle,
            },
            timeout_ms: request.timeout_ms,
            allow_private_network: false,
            // 列表提取不在插件可声明面内；正文容器按请求透传
            extract_list: None,
            extract_page: request
                .extract_page
                .as_ref()
                .map(|page| host_browser::PageSpec {
                    content: page.content.clone(),
                }),
            capture: request
                .capture
                .as_ref()
                .map(|spec| host_browser::CaptureSpec {
                    full_page: spec.full_page,
                    width: spec.width,
                    format: match spec.format {
                        BrowserImageFormat::Png => host_browser::ImageFormat::Png,
                        BrowserImageFormat::Jpeg => host_browser::ImageFormat::Jpeg,
                    },
                    quality: spec.quality,
                }),
        };
        // 错误串原样回传，保留宿主侧的 `browser.*` 前缀，本层不重新分类
        let response = host_browser::fetch_rendered(&wit_request)
            .map_err(|e| host_err("browser_fetch_rendered", e))?;
        Ok(BrowserRenderResponse {
            status: response.status,
            final_url: response.final_url,
            title: response.title,
            text: response.text,
            content_text: response.content_text,
            truncated: response.truncated,
            captured: response.captured.map(|page| BrowserCapturedPage {
                image: page.image,
                width: page.width,
                height: page.height,
                truncated: page.truncated,
            }),
        })
    }
}

// ==================== HostHttp ====================

impl HostHttp for WasmHost {
    fn http_fetch(
        &self,
        request: &serde_json::Value,
    ) -> Result<Option<serde_json::Value>, HostError> {
        let req_str = serde_json::to_string(request)
            .map_err(|e| HostError::custom(-1, format!("http_fetch: serialize failed: {}", e)))?;
        match host_http::fetch(&req_str).map_err(|e| host_err("http_fetch", e))? {
            Some(s) => parse_json("http_fetch", s).map(Some),
            None => Ok(None),
        }
    }

    fn request_egress_consent(&self, request_json: &str) -> Result<String, HostError> {
        host_http::request_egress_consent(request_json)
            .map_err(|e| host_err("request_egress_consent", e))
    }

    /// v29 服务端域：注册插件 HTTP 端点（config-json 原样透传宿主）
    fn http_register_endpoint(&self, config_json: &str) -> Result<String, HostError> {
        host_http_endpoint::register_endpoint(config_json)
            .map_err(|e| host_err("http_register_endpoint", e))
    }

    /// v29 服务端域：注销本插件 HTTP 端点
    fn http_unregister_endpoint(&self, endpoint_id: &str) -> Result<bool, HostError> {
        host_http_endpoint::unregister_endpoint(endpoint_id)
            .map_err(|e| host_err("http_unregister_endpoint", e))
    }
}

// ==================== HostFs ====================

impl HostFs for WasmHost {
    fn fs_read(&self, path: &str) -> Result<Option<String>, HostError> {
        host_fs::read(path).map_err(|e| host_err("fs_read", e))
    }

    fn fs_write(&self, path: &str, data: &str) -> Result<(), HostError> {
        host_fs::write(path, data).map_err(|e| host_err("fs_write", e))
    }

    fn fs_copy(&self, src: &str, dst: &str) -> Result<(), HostError> {
        host_fs::copy(src, dst).map_err(|e| host_err("fs_copy", e))
    }

    fn fs_delete(&self, path: &str) -> Result<(), HostError> {
        host_fs::delete(path).map_err(|e| host_err("fs_delete", e))
    }

    fn fs_exists(&self, path: &str) -> Result<bool, HostError> {
        host_fs::exists(path).map_err(|e| host_err("fs_exists", e))
    }

    fn fs_request_auth(&self, paths: &[String]) -> Result<bool, HostError> {
        let paths_json = serde_json::to_string(paths).map_err(|e| {
            HostError::custom(-1, format!("fs_request_auth: serialize failed: {}", e))
        })?;
        host_fs::request_auth(&paths_json).map_err(|e| host_err("fs_request_auth", e))
    }

    // ==================== v19 追加（票 03 文件浏览域） ====================

    fn fs_read_dir(&self, path: &str) -> Result<Vec<FsDirEntry>, HostError> {
        let json = host_fs_desktop::read_dir(path).map_err(|e| host_err("fs_read_dir", e))?;
        serde_json::from_str(&json)
            .map_err(|e| HostError::custom(-1, format!("fs_read_dir: decode failed: {}", e)))
    }

    fn fs_canonicalize(&self, path: &str) -> Result<Option<String>, HostError> {
        host_fs_desktop::canonicalize(path).map_err(|e| host_err("fs_canonicalize", e))
    }

    fn fs_stat(&self, path: &str) -> Result<Option<FsStat>, HostError> {
        let json = match host_fs_desktop::stat(path).map_err(|e| host_err("fs_stat", e))? {
            Some(json) => json,
            None => return Ok(None),
        };
        serde_json::from_str(&json)
            .map(Some)
            .map_err(|e| HostError::custom(-1, format!("fs_stat: decode failed: {}", e)))
    }
}

// ==================== HostLog ====================

impl HostLog for WasmHost {
    fn log_info(&self, message: &str) {
        host_log::info(message);
    }

    fn log_debug(&self, message: &str) {
        host_log::debug(message);
    }

    fn log_warn(&self, message: &str) {
        host_log::warn(message);
    }

    fn log_error(&self, message: &str) {
        host_log::error(message);
    }

    fn mark_plugin_error(&self, error: &str) {
        host_log::mark_plugin_error(error);
    }
}

// ==================== HostMetrics（运行监控） ====================

impl HostMetrics for WasmHost {
    fn metrics_snapshot(&self) -> Result<serde_json::Value, HostError> {
        let raw = host_metrics::snapshot().map_err(|e| host_err("metrics_snapshot", e))?;
        parse_json("metrics_snapshot", raw)
    }
}

// ==================== HostBus ====================

impl HostBus for WasmHost {
    fn bus_publish(&self, topic: &str, payload: &serde_json::Value) -> Result<(), HostError> {
        let payload_str = serde_json::to_string(payload)
            .map_err(|e| HostError::custom(-1, format!("bus_publish: serialize failed: {}", e)))?;
        host_bus::publish(topic, &payload_str).map_err(|e| host_err("bus_publish", e))
    }

    fn bus_publish_binary(&self, topic: &str, payload: &[u8]) -> Result<(), HostError> {
        host_bus::publish_binary(topic, payload).map_err(|e| host_err("bus_publish_binary", e))
    }

    fn bus_subscribe(&self, topic: &str) -> Result<(), HostError> {
        host_bus::subscribe(topic).map_err(|e| host_err("bus_subscribe", e))
    }

    fn bus_subscribe_binary(&self, topic: &str) -> Result<(), HostError> {
        host_bus::subscribe_binary(topic).map_err(|e| host_err("bus_subscribe_binary", e))
    }

    fn bus_unsubscribe(&self, topic: &str) -> Result<(), HostError> {
        host_bus::unsubscribe(topic).map_err(|e| host_err("bus_unsubscribe", e))
    }
}

// ==================== HostConfig ====================

impl HostConfig for WasmHost {
    fn config_get(&self, key: ConfigKey) -> Result<Option<String>, HostError> {
        // 宿主对不可用的配置项返回 Err（如 home_dir 解析失败），
        // 语义为"无此配置"而非调用错误（与 core ABI 的 -1 语义一致）；
        // 错误内容记录在宿主日志
        Ok(host_config::get(key.as_str()).ok().flatten())
    }
}

// ==================== HostPeer ====================

/// 宿主返回的 JSON 字符串 → Value 的统一包装（peer 接口全部 DTO 走此路径）
fn peer_json(api: &str, s: String) -> Result<serde_json::Value, HostError> {
    parse_json(api, s)
}

fn to_json_string(api: &str, value: &serde_json::Value) -> Result<String, HostError> {
    serde_json::to_string(value)
        .map_err(|e| HostError::custom(-1, format!("{api}: serialize failed: {e}")))
}

impl HostPeer for WasmHost {
    fn peer_dial(&self, endpoint: &serde_json::Value) -> Result<String, HostError> {
        let endpoint_json = to_json_string("peer_dial", endpoint)?;
        host_peer::dial_peer(&endpoint_json).map_err(|e| host_err("peer_dial", e))
    }

    fn peer_dial_addrs(&self, endpoint: &serde_json::Value) -> Result<String, HostError> {
        let endpoint_json = to_json_string("peer_dial_addrs", endpoint)?;
        host_peer::dial_peer_addrs(&endpoint_json).map_err(|e| host_err("peer_dial_addrs", e))
    }

    fn peer_close(&self, handle: &str) -> Result<bool, HostError> {
        host_peer::close(handle).map_err(|e| host_err("peer_close", e))
    }

    fn peer_respond_consent(&self, request_id: &str, accepted: bool) -> Result<bool, HostError> {
        host_peer::respond_consent(request_id, accepted)
            .map_err(|e| host_err("peer_respond_consent", e))
    }

    fn peer_list_trusted(&self) -> Result<serde_json::Value, HostError> {
        peer_json(
            "peer_list_trusted",
            host_peer::list_trusted().map_err(|e| host_err("peer_list_trusted", e))?,
        )
    }

    fn peer_revoke_trusted(&self, node_id: &str) -> Result<bool, HostError> {
        host_peer::revoke_trusted(node_id).map_err(|e| host_err("peer_revoke_trusted", e))
    }

    fn peer_trust_node(
        &self,
        node_id: &str,
        display_name: Option<&str>,
    ) -> Result<bool, HostError> {
        host_peer::trust_node(node_id, display_name).map_err(|e| host_err("peer_trust_node", e))
    }

    fn peer_send_files(
        &self,
        session: &str,
        paths: &[serde_json::Value],
    ) -> Result<String, HostError> {
        let paths_json = to_json_string(
            "peer_send_files",
            &serde_json::to_value(paths).unwrap_or_default(),
        )?;
        // 返回值已收窄为传输句柄字符串（Phase 4），不再包一层 JSON
        host_peer::send_files(session, &paths_json).map_err(|e| host_err("peer_send_files", e))
    }

    fn peer_respond_transfer(&self, batch_id: &str, accept: bool) -> Result<(), HostError> {
        host_peer::respond_transfer(batch_id, accept)
            .map_err(|e| host_err("peer_respond_transfer", e))
    }

    fn peer_set_receive_policy(&self, mode: &str, timeout_secs: u64) -> Result<(), HostError> {
        host_peer::set_receive_policy(mode, timeout_secs)
            .map_err(|e| host_err("peer_set_receive_policy", e))
    }

    fn peer_pause_transfer(&self, batch_id: &str) -> Result<(), HostError> {
        host_peer::pause_transfer(batch_id).map_err(|e| host_err("peer_pause_transfer", e))
    }

    fn peer_resume_transfer(&self, batch_id: &str) -> Result<(), HostError> {
        host_peer::resume_transfer(batch_id).map_err(|e| host_err("peer_resume_transfer", e))
    }

    fn peer_set_shared_roots(&self, dirs: &[serde_json::Value]) -> Result<(), HostError> {
        let dirs_json = to_json_string(
            "peer_set_shared_roots",
            &serde_json::to_value(dirs).unwrap_or_default(),
        )?;
        host_peer::set_shared_roots(&dirs_json).map_err(|e| host_err("peer_set_shared_roots", e))
    }

    fn peer_set_config_snapshot(&self, snapshot_json: &str) -> Result<(), HostError> {
        host_peer::set_config_snapshot(snapshot_json)
            .map_err(|e| host_err("peer_set_config_snapshot", e))
    }

    fn peer_fetch_config(&self, session: &str) -> Result<Option<String>, HostError> {
        host_peer::fetch_config(session).map_err(|e| host_err("peer_fetch_config", e))
    }

    fn peer_list_shared_roots(&self, session: &str) -> Result<serde_json::Value, HostError> {
        peer_json(
            "peer_list_shared_roots",
            host_peer::list_shared_roots(session)
                .map_err(|e| host_err("peer_list_shared_roots", e))?,
        )
    }

    fn peer_browse_directory(
        &self,
        session: &str,
        dir_id: &str,
        rel_path: &str,
    ) -> Result<serde_json::Value, HostError> {
        peer_json(
            "peer_browse_directory",
            host_peer::browse_directory(session, dir_id, rel_path)
                .map_err(|e| host_err("peer_browse_directory", e))?,
        )
    }

    fn peer_pull_files(
        &self,
        session: &str,
        dir_id: &str,
        files: &[serde_json::Value],
    ) -> Result<u32, HostError> {
        let files_json = to_json_string(
            "peer_pull_files",
            &serde_json::to_value(files).unwrap_or_default(),
        )?;
        host_peer::pull_files(session, dir_id, &files_json)
            .map_err(|e| host_err("peer_pull_files", e))
    }

    fn peer_set_download_dir(&self, path: &str) -> Result<(), HostError> {
        host_peer::set_download_dir(path).map_err(|e| host_err("peer_set_download_dir", e))
    }

    fn peer_start_node(&self, config: &PeerNodeConfig) -> Result<bool, HostError> {
        let wit_config = host_peer::PeerNodeConfig {
            data_dir: config.data_dir.clone(),
            device_name: config.device_name.clone(),
            listen_port: config.listen_port,
        };
        host_peer::start_node(&wit_config).map_err(|e| host_err("peer_start_node", e))
    }

    fn peer_stop_node(&self) -> Result<bool, HostError> {
        host_peer::stop_node().map_err(|e| host_err("peer_stop_node", e))
    }

    fn peer_active_transfers(&self) -> Result<serde_json::Value, HostError> {
        peer_json(
            "peer_active_transfers",
            host_peer::active_transfers().map_err(|e| host_err("peer_active_transfers", e))?,
        )
    }

    fn peer_collect_outgoing(
        &self,
        paths: &[serde_json::Value],
    ) -> Result<serde_json::Value, HostError> {
        let paths_json = to_json_string(
            "peer_collect_outgoing",
            &serde_json::to_value(paths).unwrap_or_default(),
        )?;
        peer_json(
            "peer_collect_outgoing",
            host_peer::collect_outgoing(&paths_json)
                .map_err(|e| host_err("peer_collect_outgoing", e))?,
        )
    }

    fn peer_node_info(&self) -> Result<PeerNodeInfo, HostError> {
        let info = host_peer::node_info().map_err(|e| host_err("peer_node_info", e))?;
        Ok(PeerNodeInfo {
            node_id: info.node_id,
            device_name: info.device_name,
            addrs: info.addrs,
            relay_state: info.relay_state,
        })
    }

    fn peer_configure_relay(
        &self,
        relay_addrs: &[String],
        enable: bool,
    ) -> Result<PeerNodeInfo, HostError> {
        let relay_addrs_json = serde_json::to_string(relay_addrs)
            .map_err(|e| host_err("peer_configure_relay", e.to_string()))?;
        let info = host_peer::configure_relay(&relay_addrs_json, enable)
            .map_err(|e| host_err("peer_configure_relay", e))?;
        Ok(PeerNodeInfo {
            node_id: info.node_id,
            device_name: info.device_name,
            addrs: info.addrs,
            relay_state: info.relay_state,
        })
    }
}

// ==================== host-mdns（ADR 0022 v2）====================

impl HostMdns for WasmHost {
    fn mdns_browse(&self, service_type: &str) -> Result<String, HostError> {
        host_mdns::browse(service_type).map_err(|e| host_err("mdns_browse", e))
    }

    fn mdns_stop_browse(&self, browser_id: &str) -> Result<bool, HostError> {
        host_mdns::stop_browse(browser_id).map_err(|e| host_err("mdns_stop_browse", e))
    }

    fn mdns_advertise(&self, config_json: &str) -> Result<String, HostError> {
        host_mdns::advertise(config_json).map_err(|e| host_err("mdns_advertise", e))
    }

    fn mdns_stop_advertise(&self, advertise_id: &str) -> Result<bool, HostError> {
        host_mdns::stop_advertise(advertise_id).map_err(|e| host_err("mdns_stop_advertise", e))
    }

    fn mdns_is_advertising(&self, advertise_id: &str) -> Result<bool, HostError> {
        host_mdns::is_advertising(advertise_id).map_err(|e| host_err("mdns_is_advertising", e))
    }
}

// ==================== host-websocket（ABI v14）====================

impl HostWebsocket for WasmHost {
    fn ws_connect(&self, config_json: &str) -> Result<String, HostError> {
        host_websocket::connect(config_json).map_err(|e| host_err("ws_connect", e))
    }

    fn ws_send_text(&self, handle: &str, text: &str) -> Result<(), HostError> {
        host_websocket::send_text(handle, text).map_err(|e| host_err("ws_send_text", e))
    }

    fn ws_send_binary(&self, handle: &str, payload: &[u8]) -> Result<(), HostError> {
        host_websocket::send_binary(handle, payload).map_err(|e| host_err("ws_send_binary", e))
    }

    fn ws_close(&self, handle: &str, close_json: &str) -> Result<bool, HostError> {
        host_websocket::close(handle, close_json).map_err(|e| host_err("ws_close", e))
    }

    fn ws_is_connected(&self, handle: &str) -> Result<bool, HostError> {
        host_websocket::is_connected(handle).map_err(|e| host_err("ws_is_connected", e))
    }

    fn ws_register_endpoint(&self, config_json: &str) -> Result<String, HostError> {
        host_websocket_server::register_endpoint(config_json)
            .map_err(|e| host_err("ws_register_endpoint", e))
    }

    fn ws_send_text_to_client(
        &self,
        endpoint_id: &str,
        client_id: &str,
        text: &str,
    ) -> Result<(), HostError> {
        host_websocket_server::send_text_to_client(endpoint_id, client_id, text)
            .map_err(|e| host_err("ws_send_text_to_client", e))
    }

    fn ws_send_binary_to_client(
        &self,
        endpoint_id: &str,
        client_id: &str,
        payload: &[u8],
    ) -> Result<(), HostError> {
        host_websocket_server::send_binary_to_client(endpoint_id, client_id, payload)
            .map_err(|e| host_err("ws_send_binary_to_client", e))
    }

    fn ws_broadcast_text(&self, endpoint_id: &str, text: &str) -> Result<u32, HostError> {
        host_websocket_server::broadcast_text(endpoint_id, text)
            .map_err(|e| host_err("ws_broadcast_text", e))
    }

    fn ws_broadcast_binary(&self, endpoint_id: &str, payload: &[u8]) -> Result<u32, HostError> {
        host_websocket_server::broadcast_binary(endpoint_id, payload)
            .map_err(|e| host_err("ws_broadcast_binary", e))
    }

    fn ws_close_client(
        &self,
        endpoint_id: &str,
        client_id: &str,
        close_json: &str,
    ) -> Result<bool, HostError> {
        host_websocket_server::close_client(endpoint_id, client_id, close_json)
            .map_err(|e| host_err("ws_close_client", e))
    }

    fn ws_unregister_endpoint(&self, endpoint_id: &str) -> Result<bool, HostError> {
        host_websocket_server::unregister_endpoint(endpoint_id)
            .map_err(|e| host_err("ws_unregister_endpoint", e))
    }

    fn ws_list_clients(&self, endpoint_id: &str) -> Result<String, HostError> {
        host_websocket_server::list_clients(endpoint_id).map_err(|e| host_err("ws_list_clients", e))
    }

    fn ws_list_endpoints(&self) -> Result<String, HostError> {
        host_websocket_server::list_endpoints().map_err(|e| host_err("ws_list_endpoints", e))
    }

    fn ws_connection_context(
        &self,
        endpoint_id: &str,
        client_id: &str,
    ) -> Result<String, HostError> {
        host_websocket_server::connection_context(endpoint_id, client_id)
            .map_err(|e| host_err("ws_connection_context", e))
    }
}

// ==================== host-audio（v1 插件私有音频采集）====================

impl HostAudio for WasmHost {
    fn audio_list_devices(&self) -> Result<Vec<AudioDeviceInfo>, HostError> {
        host_audio::list_devices()
            .map(|devices| {
                devices
                    .into_iter()
                    .map(|d| AudioDeviceInfo {
                        id: d.id,
                        name: d.name,
                        is_default: d.is_default,
                        max_input_channels: d.max_input_channels,
                        sample_rates: d.sample_rates,
                    })
                    .collect()
            })
            .map_err(|e| host_err("audio_list_devices", e))
    }

    fn audio_status(&self, stream_id: &str) -> Result<String, HostError> {
        host_audio::status(stream_id).map_err(|e| host_err("audio_status", e))
    }

    fn audio_open(&self, config_json: &str) -> Result<String, HostError> {
        host_audio::open(config_json).map_err(|e| host_err("audio_open", e))
    }

    fn audio_start(&self, stream_id: &str) -> Result<(), HostError> {
        host_audio::start(stream_id).map_err(|e| host_err("audio_start", e))
    }

    fn audio_stop(&self, stream_id: &str) -> Result<(), HostError> {
        host_audio::stop(stream_id).map_err(|e| host_err("audio_stop", e))
    }

    fn audio_close(&self, stream_id: &str) -> Result<(), HostError> {
        host_audio::close(stream_id).map_err(|e| host_err("audio_close", e))
    }

    fn audio_ring_fetch(
        &self,
        stream_id: &str,
        from_offset: u64,
        max_bytes: u32,
    ) -> Result<AudioRingFetch, HostError> {
        host_audio::ring_fetch(stream_id, from_offset, max_bytes)
            .map(|r| AudioRingFetch {
                data: r.data,
                next_offset: r.next_offset,
                truncated: r.truncated,
            })
            .map_err(|e| host_err("audio_ring_fetch", e))
    }

    fn audio_level(&self, stream_id: &str) -> Result<Option<AudioLevelSnapshot>, HostError> {
        host_audio::level(stream_id)
            .map(|level| {
                level.map(|l| AudioLevelSnapshot {
                    rms: l.rms,
                    peak: l.peak,
                    window_samples: l.window_samples,
                })
            })
            .map_err(|e| host_err("audio_level", e))
    }
}

// ==================== host-pty（ABI v16 插件私有伪终端）====================

impl HostPty for WasmHost {
    fn pty_spawn(&self, config_json: &str) -> Result<String, HostError> {
        host_pty::spawn(config_json).map_err(|e| host_err("pty_spawn", e))
    }

    fn pty_write(&self, pty_id: &str, data: &[u8]) -> Result<(), HostError> {
        host_pty::write(pty_id, data).map_err(|e| host_err("pty_write", e))
    }

    fn pty_resize(&self, pty_id: &str, cols: u16, rows: u16) -> Result<(), HostError> {
        host_pty::resize(pty_id, cols, rows).map_err(|e| host_err("pty_resize", e))
    }

    fn pty_kill(&self, pty_id: &str) -> Result<(), HostError> {
        host_pty::kill(pty_id).map_err(|e| host_err("pty_kill", e))
    }

    fn pty_ring_fetch(
        &self,
        pty_id: &str,
        from_offset: u64,
        max_bytes: u32,
    ) -> Result<Option<PtyRingFetch>, HostError> {
        host_pty::ring_fetch(pty_id, from_offset, max_bytes)
            .map(|result| {
                result.map(|r| PtyRingFetch {
                    data: r.data,
                    next_offset: r.next_offset,
                    truncated: r.truncated,
                })
            })
            .map_err(|e| host_err("pty_ring_fetch", e))
    }

    fn pty_is_running(&self, pty_id: &str) -> Result<bool, HostError> {
        host_pty::is_running(pty_id).map_err(|e| host_err("pty_is_running", e))
    }
}

// ==================== host-pty-stream（PTY 输出到 WS 客户端的宿主侧搬运）====================

impl HostPtyStream for WasmHost {
    fn pty_stream_attach(
        &self,
        pty_id: &str,
        endpoint_id: &str,
        client_id: &str,
        config_json: &str,
    ) -> Result<String, HostError> {
        host_pty_stream::attach(pty_id, endpoint_id, client_id, config_json)
            .map_err(|e| host_err("pty_stream_attach", e))
    }

    fn pty_stream_ack(&self, stream_id: &str, acked_offset: u64) -> Result<(), HostError> {
        host_pty_stream::ack(stream_id, acked_offset).map_err(|e| host_err("pty_stream_ack", e))
    }

    fn pty_stream_status(&self, stream_id: &str) -> Result<String, HostError> {
        host_pty_stream::status(stream_id).map_err(|e| host_err("pty_stream_status", e))
    }

    fn pty_stream_detach(&self, stream_id: &str) -> Result<String, HostError> {
        host_pty_stream::detach(stream_id).map_err(|e| host_err("pty_stream_detach", e))
    }
}

// ==================== host-crypto（v26 宿主加密引擎原语面） ====================

impl HostCrypto for WasmHost {
    fn aead_encrypt(
        &self,
        algorithm: &str,
        key: &[u8],
        nonce: &[u8],
        plaintext: &[u8],
        aad: Option<&[u8]>,
    ) -> Result<Vec<u8>, HostError> {
        host_crypto::aead_encrypt(algorithm, key, nonce, plaintext, aad)
            .map_err(|e| host_err("crypto_aead_encrypt", e))
    }

    fn aead_decrypt(
        &self,
        algorithm: &str,
        key: &[u8],
        nonce: &[u8],
        ciphertext: &[u8],
        aad: Option<&[u8]>,
    ) -> Result<Vec<u8>, HostError> {
        host_crypto::aead_decrypt(algorithm, key, nonce, ciphertext, aad)
            .map_err(|e| host_err("crypto_aead_decrypt", e))
    }

    fn aead_generate_key(&self, algorithm: &str) -> Result<Vec<u8>, HostError> {
        host_crypto::aead_generate_key(algorithm)
            .map_err(|e| host_err("crypto_aead_generate_key", e))
    }

    fn aead_generate_nonce(&self, algorithm: &str) -> Result<Vec<u8>, HostError> {
        host_crypto::aead_generate_nonce(algorithm)
            .map_err(|e| host_err("crypto_aead_generate_nonce", e))
    }

    fn kdf_derive(
        &self,
        algorithm: &str,
        salt: Option<&[u8]>,
        ikm: &[u8],
        info: &[u8],
        length: u32,
    ) -> Result<Vec<u8>, HostError> {
        host_crypto::kdf_derive(algorithm, salt, ikm, info, length)
            .map_err(|e| host_err("crypto_kdf_derive", e))
    }

    fn key_agreement_generate(&self, algorithm: &str) -> Result<CryptoKeypair, HostError> {
        // 宿主返回 private ‖ public 定长字节（x25519 各 32），前 32 私钥、后 32 公钥
        let bytes = host_crypto::keyagreement_generate(algorithm)
            .map_err(|e| host_err("crypto_keyagreement_generate", e))?;
        if bytes.len() != 64 {
            return Err(HostError::custom(
                -1,
                format!(
                    "crypto_keyagreement_generate: expected 64 bytes, got {}",
                    bytes.len()
                ),
            ));
        }
        let private = bytes[..32].to_vec();
        let public = bytes[32..].to_vec();
        Ok(CryptoKeypair { private, public })
    }

    fn key_agreement_shared(
        &self,
        algorithm: &str,
        local_private: &[u8],
        peer_public: &[u8],
    ) -> Result<Vec<u8>, HostError> {
        host_crypto::keyagreement_shared(algorithm, local_private, peer_public)
            .map_err(|e| host_err("crypto_keyagreement_shared", e))
    }
}

// ==================== host-platform（ADR 0022 v2）====================

impl HostPlatform for WasmHost {
    /// 宿主平台标识（v38，双端共享产物运行期分支用）
    ///
    /// 走 WIT import（宿主才是端值真源——未来若宿主声明新形态，guest 无需重编）；
    /// import 无 result 包装故不可失败。
    fn platform(&self) -> String {
        host_platform::platform()
    }

    fn platform_pick_files(&self) -> Result<Vec<String>, HostError> {
        let v = peer_json(
            "platform_pick_files",
            host_platform::pick_files().map_err(|e| host_err("platform_pick_files", e))?,
        )?;
        serde_json::from_value(v).map_err(|e| {
            HostError::custom(
                -1,
                format!("platform_pick_files: invalid JSON from host: {e}"),
            )
        })
    }

    fn platform_pick_folders(&self) -> Result<Vec<String>, HostError> {
        let v = peer_json(
            "platform_pick_folders",
            // 2026-10-13 功能级统一：多选目录选择器已归 core `host-platform`
            // （原桌面扩展 `host_platform_desktop::pick_folders` 退役）
            host_platform::pick_folders().map_err(|e| host_err("platform_pick_folders", e))?,
        )?;
        serde_json::from_value(v).map_err(|e| {
            HostError::custom(
                -1,
                format!("platform_pick_folders: invalid JSON from host: {e}"),
            )
        })
    }

    fn platform_wsl_distros(&self) -> Result<Vec<String>, HostError> {
        let v = peer_json(
            "platform_wsl_distros",
            host_platform_desktop::wsl_distros()
                .map_err(|e| host_err("platform_wsl_distros", e))?,
        )?;
        serde_json::from_value(v).map_err(|e| {
            HostError::custom(
                -1,
                format!("platform_wsl_distros: invalid JSON from host: {e}"),
            )
        })
    }

    fn platform_local_ipv4_addresses(&self) -> Result<Vec<String>, HostError> {
        let v = peer_json(
            "platform_local_ipv4_addresses",
            host_platform_desktop::local_ipv4_addresses()
                .map_err(|e| host_err("platform_local_ipv4_addresses", e))?,
        )?;
        serde_json::from_value(v).map_err(|e| {
            HostError::custom(
                -1,
                format!("platform_local_ipv4_addresses: invalid JSON from host: {e}"),
            )
        })
    }

    fn platform_reveal_in_dir(&self, path: &str) -> Result<(), HostError> {
        host_platform_desktop::reveal_in_dir(path)
            .map_err(|e| host_err("platform_reveal_in_dir", e))
    }
}

// ==================== HostTunnel（内网穿透，T06） ====================

impl HostTunnel for WasmHost {
    fn tunnel_configure(&self, config: &TunnelConfig) -> Result<bool, HostError> {
        let relay_addrs_json = serde_json::to_string(&config.relay_addrs)
            .map_err(|e| host_err("tunnel_configure", format!("relayAddrs 序列化失败：{e}")))?;
        host_tunnel::configure(&host_tunnel::TunnelConfig {
            allow_wan: config.allow_wan,
            relay_addrs_json,
        })
        .map_err(|e| host_err("tunnel_configure", e))
    }

    fn tunnel_expose(&self, config: &TunnelExposeConfig) -> Result<String, HostError> {
        host_tunnel::expose(&host_tunnel::ExposeConfig {
            port: config.port,
            kind: config.kind.clone(),
            label: config.label.clone(),
            allowed_peers: config.allowed_peers.clone(),
        })
        .map_err(|e| host_err("tunnel_expose", e))
    }

    fn tunnel_unexpose(&self, rule_id: &str) -> Result<bool, HostError> {
        host_tunnel::unexpose(rule_id).map_err(|e| host_err("tunnel_unexpose", e))
    }

    fn tunnel_connect(
        &self,
        node_id: &str,
        port: u16,
        kind: &str,
        addrs: &[String],
        pairing_ticket: Option<String>,
    ) -> Result<serde_json::Value, HostError> {
        let addrs_json = serde_json::to_string(addrs)
            .map_err(|e| host_err("tunnel_connect", format!("addrs 序列化失败：{e}")))?;
        // WIT `option<string>` 的生成参数是 `Option<&str>`：trait 收 `Option<String>`
        // 是为了让插件侧能直接持有票据（不引发生命周期绑定），转借在绑定层做
        let raw = host_tunnel::connect(node_id, port, kind, &addrs_json, pairing_ticket.as_deref())
            .map_err(|e| host_err("tunnel_connect", e))?;
        parse_json("tunnel_connect", raw)
    }

    fn tunnel_close(&self, handle: &str) -> Result<bool, HostError> {
        host_tunnel::close(handle).map_err(|e| host_err("tunnel_close", e))
    }

    fn tunnel_issue_pairing_ticket(&self, port: u16, ttl_secs: u32) -> Result<String, HostError> {
        host_tunnel::issue_pairing_ticket(port, ttl_secs)
            .map_err(|e| host_err("tunnel_issue_pairing_ticket", e))
    }

    fn tunnel_probe_relay(
        &self,
        addrs: &[String],
        timeout_ms: u32,
    ) -> Result<serde_json::Value, HostError> {
        let addrs_json = serde_json::to_string(addrs)
            .map_err(|e| host_err("tunnel_probe_relay", format!("addrs 序列化失败：{e}")))?;
        let raw = host_tunnel::probe_relay(&addrs_json, timeout_ms)
            .map_err(|e| host_err("tunnel_probe_relay", e))?;
        parse_json("tunnel_probe_relay", raw)
    }

    fn tunnel_status(&self) -> Result<serde_json::Value, HostError> {
        let raw = host_tunnel::status().map_err(|e| host_err("tunnel_status", e))?;
        parse_json("tunnel_status", raw)
    }
}
