//! 插件前端加载诊断上报（原 `plugin/api_bridge.rs` 诊断段）
//!
//! 宿主内部诊断通道：前端 PluginLoader 在 TS 模块导入/激活成败时调用，把结果写入
//! tracing 落盘日志（runtime.*.log），使日志能看到插件加载「后端半程之外」的前端半程。
//! 仅写日志：不改插件状态机；也不做存在性/权限校验——诊断通道自身失败会丢日志行，
//! 门禁拒绝只会再丢一次。
//!
//! 注意：这是宿主自身的启动期诊断命令，不是插件协议，不受「不加特殊上报 ABI」约束。

/// 插件前端模块加载诊断上报（宿主内部诊断通道）
#[tauri::command]
pub async fn plugin_frontend_load_report(
    plugin_id: String,
    stage: String,
    ok: bool,
    detail: Option<String>,
) -> crate::Result<()> {
    if ok {
        tracing::info!(
            plugin_id = %plugin_id,
            stage = %stage,
            "[PluginLoader] frontend module load ok"
        );
    } else {
        tracing::error!(
            plugin_id = %plugin_id,
            stage = %stage,
            detail = detail.as_deref().unwrap_or("(no detail)"),
            "[PluginLoader] frontend module load FAILED"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    /// 诊断上报命令：ok/error 两条路径都只写 tracing，恒返回 Ok
    #[tokio::test]
    async fn frontend_load_report_always_ok() {
        let ok_report =
            super::plugin_frontend_load_report("com.wasmnest.demo".into(), "import".into(), true, None).await;
        let fail_report = super::plugin_frontend_load_report(
            "com.wasmnest.demo".into(),
            "activate".into(),
            false,
            Some("import timeout".into()),
        )
        .await;
        assert!(ok_report.is_ok());
        assert!(fail_report.is_ok());
    }
}
