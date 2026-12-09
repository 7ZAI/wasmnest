//! 声明式 WS 端点 × 真实 `PluginHost` 生命周期（issue #32）
//!
//! 证明生产激活路径把 manifest `contributes.wsEndpoints` 交给宿主激活钩子登记：
//! 激活成功 → 端点可达；停用 → 回收；再次激活 → 重建。

mod support;

use support::*;
use wasmnest_desktop_lib::wasm_core::manifest::WsEndpointContribution;

#[tokio::test(flavor = "multi_thread")]
async fn declared_ws_endpoints_follow_real_plugin_activation_lifecycle() {
    let tmp_dir = tempfile::TempDir::new().expect("temp dir");
    let host = setup_host().await;
    let plugin_id = setup_wasm_plugin(&host, &tmp_dir).await;

    // 真实激活路径的权限门：ws:server + manifest 声明
    wasmnest_desktop_lib::wasm_core::host_api::grant_permissions(host.wasm_host_ctx(), &plugin_id, &["ws:server"]);
    {
        let mut plugins = host.plugins().write().await;
        let plugin = plugins.get_mut(&plugin_id).expect("fixture plugin is registered");
        plugin.manifest.permissions.push("ws:server".to_string());
        plugin.manifest.contributes.ws_endpoints = vec![
            WsEndpointContribution::Path("echo".to_string()),
            WsEndpointContribution::Declared {
                path: "chat".to_string(),
                auth: Some("jwt".to_string()),
            },
            WsEndpointContribution::Path("bad/path".to_string()),
        ];
    }

    let echo = wasmnest_server_websocket::endpoint::mount_path(&plugin_id, "echo");
    let chat = wasmnest_server_websocket::endpoint::mount_path(&plugin_id, "chat");
    let bad = wasmnest_server_websocket::endpoint::mount_path(&plugin_id, "bad/path");

    // manifest 装载 / 注册完成、尚未激活：不得提前开放对外端点（AC1）
    assert!(
        wasmnest_server_websocket::endpoint::find_by_mount(&echo).is_none(),
        "未激活（仅装载 manifest）不得登记声明端点"
    );
    assert!(
        wasmnest_server_websocket::endpoint::find_by_mount(&chat).is_none(),
        "未激活（仅装载 manifest）不得登记 jwt 声明端点"
    );

    // 激活成功 → 合法声明登记，非法路径跳过
    host.activate_plugin(&plugin_id, false)
        .await
        .expect("activate fixture plugin");
    assert!(
        wasmnest_server_websocket::endpoint::find_by_mount(&echo).is_some(),
        "激活成功后缺省档端点必须可达"
    );
    assert!(
        wasmnest_server_websocket::endpoint::find_by_mount(&chat).is_some(),
        "激活成功后 jwt 端点必须可达"
    );
    assert!(
        wasmnest_server_websocket::endpoint::find_by_mount(&bad).is_none(),
        "含 / 的非法路径不得登记"
    );

    // 停用 → 域名停用钩子回收全部端点
    host.deactivate_plugin(&plugin_id, false)
        .await
        .expect("deactivate fixture plugin");
    assert!(
        wasmnest_server_websocket::endpoint::find_by_mount(&echo).is_none(),
        "停用必须回收声明端点"
    );
    assert!(
        wasmnest_server_websocket::endpoint::find_by_mount(&chat).is_none(),
        "停用必须回收声明端点（jwt）"
    );

    // 再激活 → 重建
    host.activate_plugin(&plugin_id, false)
        .await
        .expect("reactivate fixture plugin");
    assert!(
        wasmnest_server_websocket::endpoint::find_by_mount(&echo).is_some(),
        "再激活必须重建声明端点"
    );
    assert!(
        wasmnest_server_websocket::endpoint::find_by_mount(&chat).is_some(),
        "再激活必须重建 jwt 声明端点"
    );

    host.deactivate_plugin(&plugin_id, false)
        .await
        .expect("cleanup deactivate");
    wasmnest_server_websocket::endpoint::purge_for_plugin(&plugin_id);
}
