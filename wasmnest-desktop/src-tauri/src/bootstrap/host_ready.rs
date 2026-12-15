//! 宿主装配就绪门：后台装配 PluginHost 期间前端命令面的唯一等待点
//!
//! PluginHost 装配（扫描 + 角色驱动层编译激活；业务应用首次打开时按需编译）在 `setup()`
//! 里同步跑会阻塞主线程，webview 的页面加载事件要等 `setup` 返回才送达——开屏动画
//! 因此被推迟到装配结束之后（2026-12-04 实测：进程启动 14:28:52 → 页面 Started
//! 14:29:01.613，后端自报 8839ms）。装配挪到后台线程后，`setup` 立即返回，前端先
//! 加载、开屏先出现；本门让「必须等装配完成」的前端调用（清单拉取 / 壳渲染）挂起
//! 到装配结束，而不是撞上「state 未托管」。
//!
//! **门只解决「等」，不解决「等到之后」**：门是**一次性**等待点，前端放行后拉清单
//! 若仍以「state 未托管」失败（门上限放行 / 旧宿主 / 装配线程卡死后恢复），主屏会
//! 永久停在「无应用」。故装配结束（成功与失败）另发一条
//! [`HOST_ASSEMBLY_SETTLED_EVENT`] 事件，壳据此补一次刷新——2026-12-07 Windows
//! 实测：安装后首启（wasmtime 编译缓存为空，服务层组件现编；业务应用首次打开时
//! 现编）装配曾超过门上限，主屏一个应用都不显示；用户再装一个应用触发壳刷新后，
//! 全部随包应用才一起出现。

use std::sync::Arc;

use tauri::State;
use tokio::sync::watch;

/// 宿主后台装配结束事件（成功 / 失败都发，载荷为空）。
///
/// 与 [`host_ready`] 门的关系：门是「等装配完成」的阻塞点，本事件是「装配已结束」的
/// 广播——前端错过了门（超时放行 / 首拉即失败）也能靠它把清单补回来。
/// 事件名命名口径与 `app://update-progress` 一致（`<域>://<动作>`）。
pub const HOST_ASSEMBLY_SETTLED_EVENT: &str = "host://assembly-settled";

/// 后台装配的「已结束」信号。
///
/// 成功与失败都发信号：失败时前端继续走后续命令，由命令本身把真实错误报出来
/// （fail-visible），而不是让开屏永久停在这里。
pub struct HostReady(watch::Sender<bool>);

impl HostReady {
    pub fn new() -> Self {
        let (tx, _) = watch::channel(false);
        Self(tx)
    }

    /// 后台装配结束（无论成败）：唤醒全部等待者。
    ///
    /// 用 `send_replace` 而非 `send`：此刻可能还没有任何订阅者，`send` 在无接收者时
    /// 不落值，后续 `subscribe` 会读到过期的 `false` 而永久等待。
    pub fn mark_settled(&self) {
        self.0.send_replace(true);
    }

    /// 等后台装配结束（已结束则立即返回）
    pub async fn wait(&self) {
        let mut rx = self.0.subscribe();
        if *rx.borrow() {
            return;
        }
        let _ = rx.changed().await;
    }
}

/// 等宿主后台装配结束。
///
/// 前端首屏（`ShellHost`）在挂载壳子树、拉应用清单之前先等它。
#[tauri::command]
pub async fn host_ready(gate: State<'_, Arc<HostReady>>) -> crate::Result<()> {
    gate.wait().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn 已结束后等待立即返回() {
        let gate = HostReady::new();
        gate.mark_settled();
        // 反例护栏：若 mark_settled 在无订阅者时不落值，这里会永久挂起
        gate.wait().await;
    }

    #[tokio::test]
    async fn 未结束时等待挂起直到信号() {
        let gate = Arc::new(HostReady::new());
        let waiter = Arc::clone(&gate);
        let handle = tokio::spawn(async move { waiter.wait().await });
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        assert!(!handle.is_finished(), "未发信号前不得提前返回");
        gate.mark_settled();
        handle.await.expect("wait task");
    }

    #[tokio::test]
    async fn 多个等待者同时被唤醒() {
        let gate = Arc::new(HostReady::new());
        let waiters: Vec<_> = (0..4)
            .map(|_| {
                let gate = Arc::clone(&gate);
                tokio::spawn(async move { gate.wait().await })
            })
            .collect();
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        gate.mark_settled();
        for waiter in waiters {
            waiter.await.expect("wait task");
        }
    }
}
