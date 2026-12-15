//! 桌面浏览器运行时：组件分发、sidecar 生命周期与 CDP 渲染。
//!
//! 浏览器进程是宿主侧通用能力。能力仓 `wasmnest-server-browser` 负责闸门、固定提取
//! 脚本与结果收敛；本模块只补宿主才有的那一半——把组件装好、把进程起对、按端口契约
//! 执行导航与脚本。应用 wasm 只调度，不承载浏览器运行时。
//!
//! 关键约束：
//! - 组件来源只认 `browser-runtime.lock.json` 的 `bytes` / `sha256`，不猜「最新版」；
//! - sidecar 只绑 `127.0.0.1`，每插件独立 `storage-dir`，退出即回收；
//! - 准备预算（下载 / 校验 / 解包）与渲染预算（导航 / 脚本）分开计时，
//!   准备超时不得伪装成渲染超时；
//! - 渲染只执行能力域给出的脚本，不自行拼接，也不把整页 HTML 带回 guest。
//!
//! 子模块边界：`component_store`（锁 / 下载 / 解包）、`sidecar`（进程生命周期）、
//! `cdp`（协议客户端）；本文件只保留编排与端口实现。

mod cdp;
mod component_store;
mod sidecar;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{Mutex, Semaphore};

use wasmnest_server_browser::error::{BrowserError, BrowserErrorKind};
use wasmnest_server_browser::ports::{RenderRequest, RenderedPage};

use cdp::Cdp;
use component_store::ComponentStore;
use sidecar::SidecarManager;

/// 每次渲染最多允许两个并行浏览器上下文。
const MAX_CONTEXTS: usize = 2;

/// 渲染后端：端口层只依赖本 trait，测试可注入替身。
pub trait BrowserRenderService: Send + Sync + 'static {
    /// 按能力域已收敛的请求执行一次渲染。
    fn render(&self, plugin_id: &str, request: &RenderRequest<'_>) -> Result<RenderedPage, BrowserError>;
}

/// 进程级浏览器运行时。
pub struct BrowserRuntime {
    store: ComponentStore,
    contexts: Semaphore,
    plugin_locks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    sidecars: SidecarManager,
}

impl BrowserRuntime {
    /// 从宿主应用数据目录构造；`lock_path` 缺省时在资源目录与源码树里查找。
    pub fn new(root: PathBuf, lock_path: Option<PathBuf>) -> Arc<Self> {
        let store = ComponentStore::new(root.clone(), lock_path);
        Arc::new(Self {
            store,
            contexts: Semaphore::new(MAX_CONTEXTS),
            plugin_locks: Mutex::new(HashMap::new()),
            sidecars: SidecarManager::new(root),
        })
    }

    /// 生产构造：数据目录固定为 `app_data_dir()/browser-runtime`。
    pub fn from_app(app: Option<&tauri::AppHandle>) -> Arc<Self> {
        let base = app
            .and_then(|handle| {
                use tauri::Manager;
                handle.path().app_data_dir().ok()
            })
            .unwrap_or_else(|| std::env::temp_dir().join("wasmnest"));
        let lock_path = component_store::resolve_lock_path(app);
        Self::new(base.join("browser-runtime"), lock_path)
    }

    /// 退出回收：终止全部 sidecar 并删除临时 profile。
    pub async fn shutdown(&self) {
        self.sidecars.shutdown().await;
    }

    async fn plugin_lock(&self, plugin_id: &str) -> Arc<Mutex<()>> {
        let mut map = self.plugin_locks.lock().await;
        Arc::clone(
            map.entry(plugin_id.to_string())
                .or_insert_with(|| Arc::new(Mutex::new(()))),
        )
    }

    async fn render_once(
        &self,
        plugin_id: &str,
        layout: &component_store::RuntimeLayout,
        request: &RenderRequest<'_>,
    ) -> Result<RenderedPage, BrowserError> {
        let ws_url = self.sidecars.sidecar_url(plugin_id, layout).await?;
        let mut cdp = Cdp::connect(&ws_url).await?;
        let result = cdp.render_page(request).await;
        cdp.close().await;
        result
    }

    async fn render_with_retry(
        &self,
        plugin_id: &str,
        layout: &component_store::RuntimeLayout,
        request: &RenderRequest<'_>,
    ) -> Result<RenderedPage, BrowserError> {
        match self.render_once(plugin_id, layout, request).await {
            Ok(page) => Ok(page),
            Err(error) if error.kind() == BrowserErrorKind::Unavailable => {
                tracing::warn!(plugin_id = %plugin_id, "browser sidecar unavailable; restarting once");
                self.sidecars.forget(plugin_id).await;
                self.render_once(plugin_id, layout, request).await
            }
            Err(error) => Err(error),
        }
    }
}

impl BrowserRenderService for BrowserRuntime {
    fn render(&self, plugin_id: &str, request: &RenderRequest<'_>) -> Result<RenderedPage, BrowserError> {
        // 能力域已收敛超时；这里只做宿主侧的执行与再上界。
        let render_budget = Duration::from_millis(u64::from(request.timeout_ms.max(1)));
        wasmnest_wasm_core::runtime_util::block_on_async(async {
            let lock = self.store.read_lock()?;
            let layout = tokio::time::timeout(self.store.install_budget(), self.store.ensure_installed(&lock))
                .await
                .map_err(|_| {
                    BrowserError::new(
                        BrowserErrorKind::Unavailable,
                        "stage=download-timeout: browser component preparation exceeded budget",
                    )
                })??;

            let _permit = self
                .contexts
                .acquire()
                .await
                .map_err(|_| BrowserError::new(BrowserErrorKind::Unavailable, "browser context gate is closed"))?;
            let plugin_lock = self.plugin_lock(plugin_id).await;
            let _serial = plugin_lock.lock().await;

            match tokio::time::timeout(render_budget, self.render_with_retry(plugin_id, &layout, request)).await {
                Ok(result) => result,
                Err(_) => Err(BrowserError::new(
                    BrowserErrorKind::Timeout,
                    format!("render exceeded {} ms", request.timeout_ms),
                )),
            }
        })
    }
}
