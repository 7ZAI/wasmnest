//! 对等网络上下文装配端口的宿主侧登记（T13）
//!
//! 核心不再持 `PeerCtxProvider` 槽与 `PeerCtx` 具体类型：桌面宿主在启动装配时
//! 把本端 provider（捕获 `AppHandle`、按需读 server 端口装配）登记一次，宿主域
//! adapter 经 [`CtxPeerCtx`] 取用。未登记（无头 / 单测）返回 `None`，由能力域
//! 按 `HEADLESS_UNAVAILABLE` 语义显式拒绝——与迁移前的缺席语义逐字一致。

use std::sync::{Arc, OnceLock};

use wasmnest_server_peer_net::PeerCtx;
use wasmnest_wasm_core::host_api::context::WasmHostContext;

/// 对等网络上下文装配端口（宿主侧类型：返回 `PeerCtx` 具体类型；该类型边只在
/// 本宿主成立，核心不再参与）。
pub type PeerCtxProvider = dyn Fn() -> Arc<PeerCtx> + Send + Sync;

/// 进程级唯一 provider（装配期登记；桌面单宿主生命周期保证单例）
static PEER_CTX_PROVIDER: OnceLock<Arc<PeerCtxProvider>> = OnceLock::new();

/// 登记本端 provider（重复登记以第一次为准；装配点 = `bootstrap::run`）
pub fn install(provider: Arc<PeerCtxProvider>) {
    let _ = PEER_CTX_PROVIDER.set(provider);
}

/// 当前 provider（未登记 = 无头 / 单测）
pub fn get() -> Option<&'static Arc<PeerCtxProvider>> {
    PEER_CTX_PROVIDER.get()
}

/// 宿主域 adapter 的取用面：`ctx.peer_ctx_provider()`（与旧内核访问器同名，
/// 调用点零改动迁移）
pub trait CtxPeerCtx {
    fn peer_ctx_provider(&self) -> Option<Arc<PeerCtxProvider>>;
}

impl CtxPeerCtx for WasmHostContext {
    fn peer_ctx_provider(&self) -> Option<Arc<PeerCtxProvider>> {
        get().cloned()
    }
}
