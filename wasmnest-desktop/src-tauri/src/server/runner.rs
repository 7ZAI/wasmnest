//! 宿主组合根的服务器运行时
//!
//! 唯一持有 Actix `ServerHandle`、崩溃监控与生命周期事件广播的进程级单例。
//! 能力 crate 只提供 face 与传输机制；启停、句柄与崩溃判定全部收口在这里，
//! 传输面不再兼任服务器引导者。
//!
//! **两个端口、两个服务器实例**：HTTP 面（`network.port`）与 WebSocket 面
//! （`network.ws_port`）各起一个 Actix 服务器，faces 由
//! [`crate::server::composition`] 分别装配。任一面起不来都算启动失败（fail-visible），
//! 不存在「HTTP 起来了、WS 静默缺席」的半启动状态。两个实例共用一个 Actix
//! 运行时线程（同一个 `System`），句柄分别持有、分别停机。

use std::sync::Arc;

use tokio::sync::{broadcast, oneshot, RwLock};
use wasmnest_base::constants::WS_EVENT_BROADCAST_CAPACITY;
use wasmnest_base::error::{AppError, Result};
use wasmnest_base::ports::ServerLifecycleEvent;

/// 一次启动的结果：两面各自的句柄与端口
struct StartedServers {
    http_port: u16,
    ws_port: u16,
    http_handle: actix_web::dev::ServerHandle,
    ws_handle: actix_web::dev::ServerHandle,
}

/// 运行时内部状态
struct RunnerInner {
    /// HTTP 面端口（`None` = 未运行）
    http_port: RwLock<Option<u16>>,
    /// WebSocket 面端口（`None` = 未运行）
    ws_port: RwLock<Option<u16>>,
    /// HTTP 面 Actix 服务器句柄，用于优雅停机
    http_handle: RwLock<Option<actix_web::dev::ServerHandle>>,
    /// WebSocket 面 Actix 服务器句柄，用于优雅停机
    ws_handle: RwLock<Option<actix_web::dev::ServerHandle>>,
    /// 生命周期事件广播（`Stopped` 仅崩溃路径发送）
    event_tx: broadcast::Sender<ServerLifecycleEvent>,
}

impl RunnerInner {
    fn new() -> Self {
        let (event_tx, _) = broadcast::channel(WS_EVENT_BROADCAST_CAPACITY);
        Self {
            http_port: RwLock::new(None),
            ws_port: RwLock::new(None),
            http_handle: RwLock::new(None),
            ws_handle: RwLock::new(None),
            event_tx,
        }
    }

    /// 清空运行态（正常停机与崩溃清理共用）
    async fn clear(&self) {
        *self.http_port.write().await = None;
        *self.ws_port.write().await = None;
        *self.http_handle.write().await = None;
        *self.ws_handle.write().await = None;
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

    /// 启动服务器（HTTP 面与 WS 面各一个端口；已运行 → 显性报错）
    pub async fn start(&self, http_port: u16, ws_port: u16) -> Result<()> {
        if http_port == 0 || ws_port == 0 {
            return Err(AppError::WebSocket(format!(
                "server ports must be non-zero (http_port={http_port}, ws_port={ws_port})"
            )));
        }
        if http_port == ws_port {
            // 同一进程里两个 HttpServer 不可能绑同一个 ip:port；显式拒绝比让
            // 第二个 bind 失败更容易定位（用户配置错，不是运行时故障）
            return Err(AppError::WebSocket(format!(
                "http_port and ws_port must differ (both {http_port})"
            )));
        }
        if self.inner.http_port.read().await.is_some() {
            return Err(AppError::WebSocket("Server already running".to_string()));
        }

        // 网络配置经端口注入（无头装配回退默认值）
        let net_config = match wasmnest_base::ports::get() {
            Some(ports) => ports.config.network(),
            None => wasmnest_base::config::NetworkConfig::default(),
        };

        // Actix actor 需要独立的 System 上下文，不能直接在 tokio runtime 上运行
        let (handle_tx, handle_rx) = oneshot::channel::<std::io::Result<StartedServers>>();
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
                // 两面顺序启动：HTTP 起不来就不该留下 WS 半启动实例
                let (http_handle, http_server) =
                    match crate::server::composition::start_http_server(http_port, &net_config).await {
                        Ok(started) => started,
                        Err(e) => {
                            let _ = handle_tx.send(Err(e));
                            let _ = crash_tx.send(true);
                            return;
                        }
                    };
                let (ws_handle, ws_server) =
                    match crate::server::composition::start_websocket_server(ws_port, &net_config).await {
                        Ok(started) => started,
                        Err(e) => {
                            // WS 起不来 → 回滚已启动的 HTTP 面，不留半启动实例
                            tracing::error!(error = %e, "websocket face failed to start; stopping http face");
                            http_handle.stop(true).await;
                            let _ = handle_tx.send(Err(e));
                            let _ = crash_tx.send(true);
                            return;
                        }
                    };

                let started = StartedServers {
                    http_port,
                    ws_port,
                    http_handle,
                    ws_handle,
                };
                // 调用方 future 被取消时接收端已 drop：send 失败必须停掉刚启动的
                // 服务器，否则句柄丢失后两个实例都成为无人可停的孤儿。
                if let Err(undelivered) = handle_tx.send(Ok(started)) {
                    if let Ok(started) = undelivered {
                        tracing::warn!("Actix server caller dropped before handle delivery; stopping servers");
                        started.http_handle.stop(true).await;
                        started.ws_handle.stop(true).await;
                    }
                    let _ = crash_tx.send(false);
                    return;
                }

                // `block_on` 在两面都停止前不会退出
                let _ = tokio::try_join!(http_server, ws_server);
                let _ = crash_tx.send(false);
            });
        });

        let started = handle_rx
            .await
            .map_err(|_| AppError::WebSocket("Actix server task panicked before returning handle".to_string()))?
            .map_err(|e| AppError::WebSocket(format!("Failed to start Actix server: {}", e)))?;

        *self.inner.http_port.write().await = Some(started.http_port);
        *self.inner.ws_port.write().await = Some(started.ws_port);
        *self.inner.http_handle.write().await = Some(started.http_handle);
        *self.inner.ws_handle.write().await = Some(started.ws_handle);

        tracing::info!(
            http_port = started.http_port,
            ws_port = started.ws_port,
            "Transport servers started (http face + websocket face, independent ports)"
        );

        // Actix 线程异常退出监控：崩溃时清理状态并广播 Stopped
        let inner = self.inner.clone();
        let event_tx = self.inner.event_tx.clone();
        wasmnest_base::error_boundary::spawn_with_error_boundary("actix_crash_monitor", async move {
            let crashed = crash_rx.await.unwrap_or(true);
            if crashed {
                tracing::error!("Actix server thread exited unexpectedly, cleaning up state");
                inner.clear().await;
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

        // 优雅停机 — 两面句柄各自 stop(true)（先 WS 再 HTTP：WS 连接收尾不依赖 HTTP）
        // 用 `as_ref()` 借用而非移动：`ServerHandle::stop` 取 `&self`，尾行还要按
        // 「是否曾持有句柄」决定日志（移动后无法再 is_some）。
        let ws_handle = self.inner.ws_handle.write().await.take();
        if let Some(handle) = ws_handle.as_ref() {
            handle.stop(true).await;
        }
        let http_handle = self.inner.http_handle.write().await.take();
        if let Some(handle) = http_handle.as_ref() {
            handle.stop(true).await;
        }
        if ws_handle.is_some() || http_handle.is_some() {
            tracing::info!("Transport servers stopped via ServerHandle");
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

        self.inner.clear().await;

        // 正常停止不广播 ServerLifecycleEvent::Stopped：该事件仅由 Actix 线程
        // 异常退出 monitor 发送（语义为"崩溃"），supervisor 的 crash monitor
        // 依赖此区分正常停止与崩溃；正常停止的状态更新由调用方自行处理

        tracing::info!("Server runner stopped");
        Ok(())
    }

    /// 服务器是否运行中
    pub async fn is_running(&self) -> bool {
        self.inner.http_port.read().await.is_some()
    }

    /// 当前 HTTP 面端口（未运行 → `None`）
    pub async fn http_port(&self) -> Option<u16> {
        *self.inner.http_port.read().await
    }

    /// 当前 WebSocket 面端口（未运行 → `None`）
    pub async fn ws_port(&self) -> Option<u16> {
        *self.inner.ws_port.read().await
    }

    /// 订阅服务器生命周期事件
    pub fn subscribe(&self) -> broadcast::Receiver<ServerLifecycleEvent> {
        self.inner.event_tx.subscribe()
    }
}
