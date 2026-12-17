//! 宿主端事实（平台标识 / 入站服务器端口）——端差异的实现层落点
//!
//! 来源：wasm-core 单形态收口（2026-10-13 用户裁决「将差异放到实现层，也就是宿主」）。
//! 单形态之前这两项端事实写在 wasm-core 里按 `desktop-assembly` 编译期二选一
//! （`host_api::platform::platform_id` 的 `"desktop"` / `"mobile"` 字面量、
//! `host_api::config` 的 `NetworkPort` 臂直读 ServerSupervisor）——按
//! 「桌面这样写、移动那样写就不是机制」的判定口径，应显现在宿主的端事实上。
//! 现在内核只消费 `wasmnest_wasm_core::host_api::ports::HostFactsPort`，
//! 本文件是桌面实现（移动对应实现：
//! `wasmnest-mobile/src-tauri/src/plugin/host_ports.rs`）。
//!
//! 装配点：宿主启动装配时作为 `PluginHost::new` 末参注入，写入宿主上下文
//! （`WasmHostContext::set_host_facts`）——必须在任何插件 `activate()` **之前**：
//! 跨端共享产物 file-transfer 在激活期经 `host-platform.platform()` 探测端值。
//! 运行期消费者还有 `host-config` 的 `network.port` / `network.ws-port`：
//! 两面各自监听自己的端口，插件拼 HTTP 与 WS 地址时各取各的。

use wasmnest_wasm_core::host_api::ports::HostFactsPort;

/// 桌面宿主端事实
pub struct DesktopHostFacts;

impl HostFactsPort for DesktopHostFacts {
    fn platform_id(&self) -> String {
        // 双端契约取值之一（guest 侧 file-transfer 单产物据此分支；取值不再是
        // 内核按 feature 二选一）
        "desktop".to_string()
    }

    fn inbound_server_port(&self) -> Result<String, String> {
        // 入站 HTTP 面的**运行态**端口（端口冲突时可能已重分配）。
        // 服务器未启动时显性报错、不回退配置默认端口：回退会让插件拿到一个看似
        // 合法实则连不上的端口，排查成本远高于一次显式失败。
        let status = wasmnest_wasm_core::runtime_util::block_on_async(
            crate::server::supervisor::ServerSupervisor::global().get_status_info(),
        );
        if status.port > 0 {
            Ok(status.port.to_string())
        } else {
            Err("network.port unavailable: host server not started".to_string())
        }
    }

    fn inbound_ws_port(&self) -> Result<String, String> {
        // 入站 WS 面的运行态端口：与 HTTP 面是两个独立事实，绝不回退到 HTTP 端口。
        let status = wasmnest_wasm_core::runtime_util::block_on_async(
            crate::server::supervisor::ServerSupervisor::global().get_status_info(),
        );
        if status.ws_port > 0 {
            Ok(status.ws_port.to_string())
        } else {
            Err("network.ws-port unavailable: host websocket face not started".to_string())
        }
    }
}
