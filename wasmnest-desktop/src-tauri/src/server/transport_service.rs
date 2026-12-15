//! `net.transport` 应用作用域服务
//!
//! 把 [`ServerSupervisor`] 的生命周期映射到
//! [`wasmnest_base::service::ScopedService`]：0→1 启动 HTTP 面与 WS 面两个 Actix
//! 实例（各自端口）+ mDNS 广播 + 防休眠 + 指标采样，1→0 全部关停。
//!
//! 键由 `wasmnest-base` 定义（内核按 manifest 声明 acquire 时不能依赖
//! 宿主的 actix 实现），本模块再导出；调用方只 import 常量，不另写字符串。

use std::sync::Arc;

use async_trait::async_trait;
use wasmnest_base::service::{ScopedService, ServiceError, ServiceRegistry};

use crate::server::supervisor::ServerSupervisor;

/// 传输面服务键（真源 = `wasmnest_base::service::TRANSPORT_SERVICE_KEY`）
pub use wasmnest_base::service::TRANSPORT_SERVICE_KEY;

/// 传输面服务实现：只做「怎么起、怎么停」，记账在注册表模板里。
pub struct TransportService {
    supervisor: ServerSupervisor,
}

impl TransportService {
    /// 绑定一个 supervisor 实例（测试隔离用；生产用 [`Self::from_global`]）
    pub fn new(supervisor: ServerSupervisor) -> Self {
        Self { supervisor }
    }

    /// 绑定全局 supervisor（状态与 `get_server_status` 等命令面同源）
    pub fn from_global() -> Self {
        Self::new(ServerSupervisor::global().handle())
    }

    /// 注册到给定注册表（宿主装配点唯一）
    pub fn register(registry: &ServiceRegistry) -> Result<(), ServiceError> {
        registry.register(Arc::new(Self::from_global()))
    }
}

#[async_trait]
impl ScopedService for TransportService {
    fn key(&self) -> &str {
        TRANSPORT_SERVICE_KEY
    }

    async fn start(&self) -> Result<(), String> {
        // 端口以 supervisor 当前配置为准（用户改端口后无需重建服务）
        let status = self.supervisor.get_status_info().await;
        self.supervisor
            .start(status.port, status.ws_port)
            .await
            .map_err(|e| e.to_string())
    }

    async fn stop(&self) -> Result<(), String> {
        self.supervisor.stop().await.map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 服务键必须是机制词汇（前缀 = 机制域，后缀 = 调用方身份或无）
    ///
    /// per-app 实例后键可能形如 `"net.transport:<plugin-id>"`，但前缀段
    /// （`:` 前）必须是机制词汇，不得直接是产品名。
    #[test]
    fn key_is_mechanism_vocabulary() {
        assert_eq!(TRANSPORT_SERVICE_KEY, "net.transport");
        let prefix = TRANSPORT_SERVICE_KEY.split(':').next().unwrap();
        let domain = prefix.split('.').next().unwrap();
        let allowed_domains = ["net", "io", "compute", "storage"];
        assert!(
            allowed_domains.contains(&domain),
            "服务键前缀必须是机制域词汇 ({allowed_domains:?})，实际: {domain:?}"
        );
        // 动态键不得把产品名词硬编码进本模块（交由注册表按调用方拼装）
        let source = include_str!("transport_service.rs");
        let production = source.split("#[cfg(test)]").next().unwrap_or(source);
        for forbidden in ["file-transfer", "bedcode", "com.wasmnest", "FILE_TRANSFER"] {
            assert!(
                !production.contains(forbidden),
                "传输服务模块不得出现产品名词：{forbidden}"
            );
        }
    }

    #[tokio::test]
    async fn start_failure_is_propagated_and_stop_is_idempotent() {
        // 未装配 server ports（无头）：start 必须显性失败，而不是假成功
        let service = TransportService::new(ServerSupervisor::new());
        let error = service.start().await.expect_err("no ports → start must fail");
        assert!(
            error.contains("server lifecycle port unavailable"),
            "错误必须点名缺少端口，实际: {error}"
        );

        // 未运行 stop → 幂等 Ok
        service.stop().await.expect("stop on stopped supervisor must be Ok");
    }
}
