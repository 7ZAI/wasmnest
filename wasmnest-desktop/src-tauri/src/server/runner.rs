//! 宿主组合根的服务器运行时
//!
//! 唯一持有 Actix `ServerHandle`、崩溃监控与生命周期事件广播的进程级单例。
//! 能力 crate 只提供 face 与传输机制；启停、句柄与崩溃判定全部收口在这里，
//! 传输面不再兼任服务器引导者。
//!
//! HTTP + WS 共用同一端口、同一个 `HttpServer`；faces 由
//! [`crate::server::composition::transport_faces`] 装配后交给
//! `wasmnest_server_core::app::serve`。

use std::sync::Arc;

use tokio::sync::{broadcast, oneshot, RwLock};
use wasmnest_server_base::constants::WS_EVENT_BROADCAST_CAPACITY;
use wasmnest_server_base::error::{AppError, Result};
use wasmnest_server_base::ports::ServerLifecycleEvent;

/// 运行时内部状态
struct RunnerInner {
    /// 服务器端口（`None` = 未运行）
    port: RwLock<Option<u16>>,
    /// Actix Web 服务器句柄，用于优雅停机
    server_handle: RwLock<Option<actix_web::dev::ServerHandle>>,
    /// 生命周期事件广播（`Stopped` 仅崩溃路径发送）
    event_tx: broadcast::Sender<ServerLifecycleEvent>,
}

impl RunnerInner {
    fn new() -> Self {
        let (event_tx, _) = broadcast::channel(WS_EVENT_BROADCAST_CAPACITY);
        Self {
            port: RwLock::new(None),
            server_handle: RwLock::new(None),
            event_tx,
        }
    }
}

/// 进程级服务器运行时
pub struct ServerRunner {
    inner: Arc<RunnerInner>,
}

impl ServerRunner {
    /// 获取全局单例
    pub fn global() -> &'static Self {
        static INSTANCE: std::sync::LazyLock<ServerRunner> = std::sync::LazyLock::new(|| ServerRunner {
            inner: Arc::new(RunnerInner::new()),
        });
        &INSTANCE
    }

    /// 启动服务器（HTTP + WS 统一端口；已运行 → 显性报错）
    pub async fn start(&self, port: u16) -> Result<()> {
        {
            let port_lock = self.inner.port.read().await;
            if port_lock.is_some() {
                return Err(AppError::WebSocket("Server already running".to_string()));
            }
        }

        // 网络配置经端口注入（无头装配回退默认值）
        let net_config = match wasmnest_server_base::ports::get() {
            Some(ports) => ports.config.network(),
            None => wasmnest_server_base::config::NetworkConfig::default(),
        };

        // Actix actor 需要独立的 System 上下文，不能直接在 tokio runtime 上运行
        let (handle_tx, handle_rx) = oneshot::channel::<std::io::Result<actix_web::dev::ServerHandle>>();
        let (crash_tx, crash_rx) = oneshot::channel::<bool>();

        std::thread::spawn(move || {
            let rt = match actix_web::rt::Runtime::new() {
                Ok(rt) => rt,
                Err(e) => {
                    // Runtime 创建失败也必须经 channel 回到调用方，不在生产路径 panic
                    let _ = handle_tx.send(Err(e));
                    let _ = crash_tx.send(true);
                    return;
                }
            };
            rt.block_on(async move {
                let result = crate::server::composition::start_http_server(port, &net_config).await;
                match result {
                    Ok((handle, server)) => {
                        // 调用方 future 被取消时接收端已 drop：send 失败必须停掉
                        // 刚启动的 server，否则句柄丢失后服务器成为无人可停的孤儿实例。
                        // 未交付的值就是仍可用的 ServerHandle（send 失败会原样返回它）。
                        if let Err(undelivered) = handle_tx.send(Ok(handle)) {
                            match undelivered {
                                Ok(handle) => {
                                    tracing::warn!(
                                        "Actix server caller dropped before handle delivery; stopping orphan server"
                                    );
                                    handle.stop(true).await;
                                }
                                Err(e) => {
                                    tracing::error!(
                                        error = %e,
                                        "Actix server caller dropped before startup result delivery"
                                    );
                                }
                            }
                            let _ = crash_tx.send(false);
                            return;
                        }
                        // `block_on` 在 server 停止前不会退出
                        let _ = server.await;
                        let _ = crash_tx.send(false);
                    }
                    Err(e) => {
                        let _ = handle_tx.send(Err(e));
                        let _ = crash_tx.send(true);
                    }
                }
            });
        });

        let handle = handle_rx
            .await
            .map_err(|_| AppError::WebSocket("Actix server task panicked before returning handle".to_string()))?
            .map_err(|e| AppError::WebSocket(format!("Failed to start Actix server: {}", e)))?;

        {
            let mut port_lock = self.inner.port.write().await;
            *port_lock = Some(port);
        }
        {
            let mut handle_lock = self.inner.server_handle.write().await;
            *handle_lock = Some(handle);
        }

        tracing::info!("Actix Web server (HTTP + WS) started on port {}", port);

        // Actix 线程异常退出监控：崩溃时清理状态并广播 Stopped
        let inner = self.inner.clone();
        let event_tx = self.inner.event_tx.clone();
        wasmnest_server_base::error_boundary::spawn_with_error_boundary("actix_crash_monitor", async move {
            let crashed = crash_rx.await.unwrap_or(true);
            if crashed {
                tracing::error!("Actix server thread exited unexpectedly, cleaning up state");
                {
                    let mut port_lock = inner.port.write().await;
                    *port_lock = None;
                }
                {
                    let mut handle_lock = inner.server_handle.write().await;
                    *handle_lock = None;
                }
                let _ = event_tx.send(ServerLifecycleEvent::Stopped);
            }
        });

        let _ = self.inner.event_tx.send(ServerLifecycleEvent::Started);

        Ok(())
    }

    /// 停止服务器（未运行 → 幂等 `Ok`）
    ///
    /// 调用 `ServerHandle::stop(true)` 优雅停机，等待所有 WS actor 的 stopping()
    /// 回调完成；actor stopping() 中已负责 unregister，此处仅做防御性清理残留。
    pub async fn stop(&self) -> Result<()> {
        // 插件端点客户端：优雅停机前统一下发 Close(1001)（停机关闭码）。
        // 此刻 actor 仍在运行 → 消息送达 → 通道层照常上报 client-disconnect
        // （「恰好一次」的停机路径），随后 stop(true) 等待其 stopping() 收尾
        let registry = wasmnest_server_websocket::registry::WsSessionRegistry::global();
        let closed = registry
            .disconnect_all_endpoint_clients(1001, "server shutting down")
            .await;
        if closed > 0 {
            tracing::info!(
                clients = closed,
                "plugin endpoint clients notified before server shutdown"
            );
        }

        // 优雅停机 — stop(true) 会等待所有连接关闭，actor stopping() 在此期间完成
        {
            let mut handle_lock = self.inner.server_handle.write().await;
            if let Some(handle) = handle_lock.take() {
                handle.stop(true).await;
                tracing::info!("Actix Web server stopped via ServerHandle");
            }
        }

        // 防御性清理：actor stopping() 应已清理，此处处理异常残留
        let clients = registry.list_clients().await;
        if !clients.is_empty() {
            tracing::warn!(
                "{} orphaned clients found after server stop, cleaning up",
                clients.len()
            );
            registry.clear_all().await;
        }

        {
            let mut port_lock = self.inner.port.write().await;
            *port_lock = None;
        }

        // 正常停止不广播 ServerLifecycleEvent::Stopped：该事件仅由 Actix 线程
        // 异常退出 monitor 发送（语义为"崩溃"），supervisor 的 crash monitor
        // 依赖此区分正常停止与崩溃；正常停止的状态更新由调用方自行处理

        tracing::info!("Server runner stopped");
        Ok(())
    }

    /// 服务器是否运行中
    pub async fn is_running(&self) -> bool {
        self.inner.port.read().await.is_some()
    }

    /// 订阅服务器生命周期事件
    pub fn subscribe(&self) -> broadcast::Receiver<ServerLifecycleEvent> {
        self.inner.event_tx.subscribe()
    }
}
