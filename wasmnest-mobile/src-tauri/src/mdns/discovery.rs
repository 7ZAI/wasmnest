//! mDNS 浏览：经类型中枢订阅局域网 `_wasmnest._tcp.local.` 服务
//!
//! 不直调 `daemon.browse`：同一服务类型全进程只允许一条 browse，直调会覆盖
//! 其他订阅者（peer-net / 插件 browse）的信道。
//!
//! 浏览面经**类型中枢**（全进程对同一服务类型只允许一条
//! `daemon.browse`，由中枢代持并进程内 fan-out）：本模块只挂中枢订阅 + 消费
//! fan-out 事件，`stop` 释放订阅守卫即退订。宿主零 `daemon.browse` /
//! `stop_browse` 直调——旧实现每次 start 直调 browse，按 mdns-sd 单 listener
//! 槽语义会**覆盖同类型其他订阅者**（peer-net / 插件 browse）的信道。

use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::sync::RwLock;

use mdns_sd::{ScopedIp, ServiceEvent};

use super::types::{DiscoveredService, SERVICE_TYPE};
use crate::system::constants::mdns::RECV_TIMEOUT_SECS;

/// 把地址格式化成可直接拼进 `http://host:port` 的 host：IPv6 必须带方括号。
fn format_url_host(ip: &IpAddr) -> String {
    match ip {
        IpAddr::V6(_) => format!("[{ip}]"),
        IpAddr::V4(_) => ip.to_string(),
    }
}

/// 从 mDNS 解析出的地址里挑一个能直接拼进 `http://host:port` 的地址。
///
/// `ScopedIp::Display` 会把 IPv6 scope id 带进字符串（`fe80::…%eth0`），这不是
/// 合法 URL host；链路本地地址也只在单个二层域有效，移动端跨网段拨不通。
/// mDNS 解析是增量的：首条 `ServiceResolved` 可能只有链路本地 IPv6，IPv4 记录
/// 随后才到。因此这里只接受**可用**地址（非回环/链路本地 IPv4，或全局 IPv6），
/// 其余返回 None，由调用方暂不缓存、等后续解析补齐——避免把「扫到但连不上」
/// 的地址当成结果。`to_ip_addr()` 剥掉 scope，IPv6 host 加方括号供 URL 拼接。
fn select_connectable_address(addresses: &HashSet<ScopedIp>) -> Option<String> {
    let mut ip_addrs: Vec<IpAddr> = addresses.iter().map(ScopedIp::to_ip_addr).collect();
    ip_addrs.sort_unstable();

    ip_addrs
        .iter()
        .find_map(|ip| match ip {
            IpAddr::V4(v4)
                if !v4.is_loopback()
                    && !v4.is_link_local()
                    && !v4.is_unspecified()
                    && !v4.is_multicast()
                    && !v4.is_broadcast() =>
            {
                Some(format_url_host(ip))
            }
            _ => None,
        })
        .or_else(|| {
            ip_addrs.iter().find_map(|ip| match ip {
                IpAddr::V6(v6)
                    if !v6.is_loopback()
                        && !v6.is_unicast_link_local()
                        && !v6.is_unspecified()
                        && !v6.is_multicast() =>
                {
                    Some(format_url_host(ip))
                }
                _ => None,
            })
        })
}

/// mDNS 发现管理器
pub struct MdnsDiscovery {
    /// 已发现的服务缓存
    services: Arc<RwLock<HashMap<String, DiscoveredService>>>,
    /// 是否正在扫描
    scanning: Arc<RwLock<bool>>,
    /// 启停串行化，避免并发 stop 在事件循环退出前清空缓存
    lifecycle: tokio::sync::Mutex<()>,
    /// 浏览订阅退订守卫（类型中枢）：`start_inner` 铸造订阅时接管，
    /// [`MdnsDiscovery::stop`] 取走并释放即退订（中枢移除订阅者 → fan-out 通道
    /// 关闭 → 事件循环断连退出）。本类型**不解释**守卫内容（中枢实现细节），
    /// 只做生命周期托管——守卫若丢，订阅会永留中枢表、类型 browse 永不归零。
    browse_guard: std::sync::Mutex<Option<Box<dyn std::any::Any + Send + Sync>>>,
    /// 事件循环句柄：stop 等待其退出后再清缓存，避免旧循环在清空后重新写入。
    event_loop: std::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl MdnsDiscovery {
    /// 创建新的发现管理器
    pub fn new() -> Self {
        Self {
            services: Arc::new(RwLock::new(HashMap::new())),
            scanning: Arc::new(RwLock::new(false)),
            lifecycle: tokio::sync::Mutex::new(()),
            browse_guard: std::sync::Mutex::new(None),
            event_loop: std::sync::Mutex::new(None),
        }
    }

    /// 启动服务发现（生产入口：向前端 emit 发现事件）
    pub async fn start(&self, app_handle: AppHandle) -> crate::Result<()> {
        self.start_inner(Some(app_handle)).await
    }

    /// 无头装配口（跨端互连测试）：与 [`Self::start`] **同一套浏览 / 解析 / 缓存逻辑**，
    /// 只是没有前端可 emit（`app_handle = None` 时前端事件跳过）。
    ///
    /// 存在的理由：`AppHandle` 的运行时类型是 `Wry`，无头进程里构造不出来，而发现链路的
    /// 真实可观测面是服务缓存（`get_services`）——不值得为测试改生产行为。
    pub async fn start_headless(&self) -> crate::Result<()> {
        self.start_inner(None).await
    }

    /// 启动服务发现
    pub async fn start_inner(&self, app_handle: Option<AppHandle>) -> crate::Result<()> {
        let _lifecycle = self.lifecycle.lock().await;
        let mut scanning = self.scanning.write().await;
        if *scanning {
            tracing::warn!("[MdnsDiscovery] Already scanning");
            return Ok(());
        }

        // 浏览经类型中枢：全进程对 `_wasmnest._tcp.local.`
        // 只允许一条 `daemon.browse`（由中枢代持并 fan-out），本处只挂订阅——
        // receiver 交给下方事件循环，守卫留在本管理器（stop 时释放 = 退订）
        let subscription = wasmnest_discovery_engine::subscribe_type(SERVICE_TYPE)
            .map_err(|e| crate::AppError::Internal(format!("Failed to subscribe mDNS type: {e}")))?;
        let (receiver, guard) = subscription.into_parts();
        // 覆盖旧守卫（若有）：前次事件循环已退出时其通道本就断开，替换等于顺手退订，
        // 不会让旧订阅在中枢表里滞留
        *self.browse_guard.lock().expect("mdns browse guard lock poisoned") = Some(guard);

        *scanning = true;

        tracing::info!("[MdnsDiscovery] Started browsing {}", SERVICE_TYPE);

        // 在后台任务中接收 mDNS 事件并转发到前端
        let services = self.services.clone();
        let scanning_flag = self.scanning.clone();
        let event_loop = tokio::spawn(async move {
            // 前端事件出口（无头装配时 `app_handle = None` → 只填缓存，不 emit）
            let emit = |event: &str, payload: serde_json::Value| {
                if let Some(ah) = app_handle.as_ref() {
                    let _ = ah.emit(event, payload);
                }
            };
            loop {
                // 检查是否应该停止
                if !*scanning_flag.read().await {
                    tracing::info!("[MdnsDiscovery] Stopped scanning, exiting event loop");
                    break;
                }

                match receiver.recv_timeout(std::time::Duration::from_secs(RECV_TIMEOUT_SECS)) {
                    Ok(event) => {
                        match event {
                            ServiceEvent::ServiceFound(service_type, instance_name) => {
                                tracing::debug!("[MdnsDiscovery] Found: {} ({})", instance_name, service_type);
                                emit(
                                    "mdns_service_found",
                                    serde_json::json!({
                                        "instance_name": instance_name,
                                    }),
                                );
                            }
                            ServiceEvent::ServiceResolved(info) => {
                                // mDNS 解析增量到达：先只有链路本地 IPv6 时暂不落地，
                                // 等 IPv4 / 全局 IPv6 记录补齐，避免缓存一个拨不通的地址
                                let Some(address) = select_connectable_address(info.get_addresses()) else {
                                    tracing::debug!(
                                        "[MdnsDiscovery] Resolved without connectable address, waiting: {}",
                                        info.get_fullname()
                                    );
                                    continue;
                                };
                                let instance_name = info.get_fullname().to_string();
                                let host_name = info.get_hostname().to_string();
                                let port = info.get_port();

                                let txt_records: HashMap<String, String> = info
                                    .get_properties()
                                    .iter()
                                    .map(|p| (p.key().to_string(), p.val_str().to_string()))
                                    .collect();

                                let platform = txt_records
                                    .get("platform")
                                    .cloned()
                                    .unwrap_or_else(|| "unknown".to_string());
                                let device_name = txt_records
                                    .get("device_name")
                                    .cloned()
                                    .unwrap_or_else(|| host_name.clone());

                                let service = DiscoveredService {
                                    instance_name: instance_name.clone(),
                                    host_name,
                                    address,
                                    port,
                                    txt_records,
                                    platform,
                                    device_name,
                                };

                                tracing::info!(
                                    "[MdnsDiscovery] Resolved: {} at {}:{} (platform={})",
                                    service.device_name,
                                    service.address,
                                    service.port,
                                    service.platform
                                );

                                // 更新缓存
                                services.write().await.insert(instance_name.clone(), service.clone());

                                emit(
                                    "mdns_service_resolved",
                                    serde_json::to_value(&service).unwrap_or(serde_json::Value::Null),
                                );
                            }
                            ServiceEvent::ServiceRemoved(service_type, instance_name) => {
                                tracing::debug!("[MdnsDiscovery] Removed: {} ({})", instance_name, service_type);
                                services.write().await.remove(&instance_name);
                                emit(
                                    "mdns_service_removed",
                                    serde_json::json!({
                                        "instance_name": instance_name,
                                    }),
                                );
                            }
                            ServiceEvent::SearchStarted(service_type) => {
                                tracing::debug!("[MdnsDiscovery] Search started: {}", service_type);
                            }
                            ServiceEvent::SearchStopped(service_type) => {
                                tracing::debug!("[MdnsDiscovery] Search stopped: {}", service_type);
                                break;
                            }
                            // ServiceEvent 是 non-exhaustive，忽略未知变体
                            _ => {}
                        }
                    }
                    Err(flume::RecvTimeoutError::Timeout) => {
                        // 正常超时，继续等待
                    }
                    Err(flume::RecvTimeoutError::Disconnected) => {
                        tracing::warn!("[MdnsDiscovery] Receiver disconnected");
                        break;
                    }
                }
            }

            *scanning_flag.write().await = false;
            tracing::info!("[MdnsDiscovery] Event loop exited");
        });
        *self.event_loop.lock().expect("mdns event loop lock poisoned") = Some(event_loop);

        Ok(())
    }

    /// 停止服务发现
    pub async fn stop(&self) -> crate::Result<()> {
        let _lifecycle = self.lifecycle.lock().await;
        *self.scanning.write().await = false;

        // 事件循环自发退出也会把 scanning 置 false，但守卫与句柄仍由本管理器持有；
        // 因此清理不能以 scanning 为门槛，否则退订与缓存释放会被永久跳过。
        let guard = self
            .browse_guard
            .lock()
            .expect("mdns browse guard lock poisoned")
            .take();
        drop(guard);

        let event_loop = self.event_loop.lock().expect("mdns event loop lock poisoned").take();
        if let Some(event_loop) = event_loop {
            if let Err(error) = event_loop.await {
                tracing::warn!("[MdnsDiscovery] Event loop task failed: {error}");
            }
        }

        self.services.write().await.clear();
        tracing::info!("[MdnsDiscovery] Stopped");
        Ok(())
    }

    /// 获取当前已发现的服务列表
    pub async fn get_services(&self) -> Vec<DiscoveredService> {
        self.services.read().await.values().cloned().collect()
    }

    /// 是否正在扫描
    pub async fn is_scanning(&self) -> bool {
        *self.scanning.read().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scoped(ip: &str) -> ScopedIp {
        ScopedIp::from(ip.parse::<IpAddr>().expect("测试地址应合法"))
    }

    #[test]
    fn prefers_usable_ipv4_over_ipv6() {
        let addrs = HashSet::from([scoped("fe80::1"), scoped("192.168.1.5"), scoped("2409:8a5c::1")]);
        assert_eq!(
            select_connectable_address(&addrs).as_deref(),
            Some("192.168.1.5"),
            "有可用 IPv4 时必须优先，兼容性最好"
        );
    }

    #[test]
    fn ipv4_selection_is_deterministic() {
        let addrs = HashSet::from([scoped("192.168.1.20"), scoped("192.168.1.5")]);
        assert_eq!(select_connectable_address(&addrs).as_deref(), Some("192.168.1.5"));
    }

    #[test]
    fn rejects_unspecified_multicast_and_broadcast() {
        let addrs = HashSet::from([
            scoped("0.0.0.0"),
            scoped("224.0.0.1"),
            scoped("255.255.255.255"),
            scoped("::"),
            scoped("ff02::1"),
        ]);
        assert_eq!(select_connectable_address(&addrs), None);
    }

    #[test]
    fn uses_global_ipv6_when_no_ipv4() {
        let addrs = HashSet::from([scoped("fe80::1"), scoped("2409:8a5c::1")]);
        assert_eq!(
            select_connectable_address(&addrs).as_deref(),
            Some("[2409:8a5c::1]"),
            "无 IPv4 时选全局 IPv6 且带方括号，否则 http:// 拼出的 URL 非法"
        );
    }

    #[test]
    fn link_local_ipv6_is_not_a_connectable_address() {
        let addrs = HashSet::from([scoped("fe80::1")]);
        assert_eq!(
            select_connectable_address(&addrs),
            None,
            "链路本地地址拨不通，必须等后续解析补齐 IPv4 而非落地它"
        );
    }

    #[test]
    fn loopback_addresses_are_not_connectable() {
        let addrs = HashSet::from([scoped("127.0.0.1"), scoped("::1")]);
        assert_eq!(select_connectable_address(&addrs), None);
    }

    #[tokio::test]
    async fn stop_cleans_retained_resources_after_event_loop_exit() {
        let discovery = MdnsDiscovery::new();
        *discovery.scanning.write().await = false;
        *discovery.browse_guard.lock().expect("guard lock") = Some(Box::new(()));
        *discovery.event_loop.lock().expect("event loop lock") = Some(tokio::spawn(async {}));
        discovery.services.write().await.insert(
            "stale".to_string(),
            DiscoveredService {
                instance_name: "stale".to_string(),
                host_name: "stale.local.".to_string(),
                address: "192.168.1.2".to_string(),
                port: 8775,
                txt_records: HashMap::new(),
                platform: "desktop".to_string(),
                device_name: "stale".to_string(),
            },
        );

        discovery.stop().await.expect("stop after spontaneous exit");

        assert!(discovery.get_services().await.is_empty());
        assert!(discovery.browse_guard.lock().expect("guard lock").is_none());
        assert!(discovery.event_loop.lock().expect("event loop lock").is_none());
    }

    #[test]
    fn empty_addresses_yield_none() {
        assert_eq!(select_connectable_address(&HashSet::new()), None);
    }
}
