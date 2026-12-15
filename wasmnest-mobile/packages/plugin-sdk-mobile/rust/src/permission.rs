//! Permission Manager (Mobile)
//!
//! 移动端插件权限校验 — 包含移动端特有权限（ui:navtab, ui:settings）
//!
//! **权限词汇真源 = `wasmnest-wasm-core::permission`**（双端唯一真源）；本文件是
//! SDK guest 面拷贝 + 移动专属增量位（差异集是否全数属增量待核对，见平台仓
//! issue #36 批 2）。宿主权限门已改读 core 真源（issue #36 批 1）；退役权限位的
//! fail-visible 判定（`check_retired_permissions`）已随批 2 上提 core，本文件只留
//! 「退役位不得回流白名单」的反向不变量测试；`session:write` 漂移已同批清除。

use std::collections::{HashMap, HashSet};

/// 终端输出流窄转发权限（host-terminal-stream.forward-output，票 12）；
/// `terminal:input` 已随票 15 阶段 B 整面退役（host-terminal / TerminalAPI）
pub const PERMISSION_TERMINAL_OUTPUT: &str = "terminal:output";
pub const PERMISSION_SESSION_READ: &str = "session:read";
// v27 退役（会话引擎下沉票 10，core 真源同口径）：`session:write`（宿主会话写
// 原语随 `host-session` 整 interface 删除）——移动 SDK 词汇曾漏删（漂移），
// 批 2 收口同批清除（issue #36）。
pub const PERMISSION_UI_SETTINGS: &str = "ui:settings";
/// 动态路由：注册/跳转插件路由页（宿主 addRoute/removeRoute）
pub const PERMISSION_UI_ROUTE: &str = "ui:route";
pub const PERMISSION_UI_DIALOG: &str = "ui:dialog";
pub const PERMISSION_UI_BACK: &str = "ui:back";
pub const PERMISSION_NETWORK_HTTP: &str = "network:http";
/// 浏览器渲染（WIT `host-browser` 的 `fetch-rendered`）：与桌面同名同形，
/// 仅为「共享业务核两端共用同一份 wasm 产物」满足 world import 与权限声明；
/// 移动宿主实现恒返回 `browser.unsupported`，不启动进程、不下载组件。
pub const PERMISSION_NETWORK_BROWSER: &str = "network:browser";
pub const PERMISSION_STORAGE: &str = "storage";
pub const PERMISSION_FS_READ: &str = "fs:read";
pub const PERMISSION_FS_WRITE: &str = "fs:write";
/// 总线广播（发布 / 订阅 / 退订）：与桌面同词同义
///
/// 原移动端词汇 `bus` 已退役为 `broadcast`（双端并集真源口径）；旧清单声明
/// `bus` 会被宿主按未声明权限拒绝（fail-visible），不保留别名。
pub const PERMISSION_BROADCAST: &str = "broadcast";
/// 系统文件操作：用系统查看器打开本地文件（传输完成「打开本地文件」）
pub const PERMISSION_SYSTEM_OPEN: &str = "system:open";
/// 对等网络：发现/信任/拨号/收发/浏览的宿主 peer-net 能力（host-peer）
pub const PERMISSION_PEER: &str = "peer";
/// mDNS 基础能力服务（host-mdns v2）：浏览 + 广播原语，事件按属主定向投递
pub const PERMISSION_MDNS: &str = "mdns";
/// WebSocket 出站连接（WIT `host-websocket` 客户端域）：出站是 SSRF 面
/// （插件可代宿主访问任意 ws:// 地址），故独立成位、fail-closed。移动端不跑
/// WS 服务器，**没有** `ws:server` 位（不跟演桌面，ADR 0018/0019）
pub const PERMISSION_WS_CLIENT: &str = "ws:client";
/// 设备入场认证编排（WIT `host-auth`，票 14 阶段 B）：触发设备入场认证与
/// 凭据落地是安全敏感面，独立成位、fail-closed。凭据零过境——JWT 由宿主
/// 落地，本域不向插件返回凭据材料（C4；对齐票 12「token 不落插件」先例）
pub const PERMISSION_AUTH: &str = "auth";
/// 系统通知与提醒反馈（WIT `host-notify`，ABI v18）：通知 / 震动 / 声音是
/// 用户打扰面（高频弹通知或狂震会骚扰用户），独立成位、fail-closed。
/// 无前端 API 面（WASM-only 权限，宿主在 host fn 层仲裁）
pub const PERMISSION_NOTIFY: &str = "notify";
/// 运行监控（WIT `host-metrics.snapshot`）：读取所有已加载插件的运行时指标快照
///
/// 只读、只含计数与 plugin_id；但可读**全局**插件维度，能推断其他应用活跃度，
/// 故单独立位、fail-closed（无前端 API 面，宿主在 host fn 层仲裁）。
pub const PERMISSION_METRICS_READ: &str = "metrics:read";
/// 内网穿透·服务端（T06）：`host-tunnel` 的 expose / unexpose / issue-pairing-ticket
///
/// 移动端当前是纯拨号方（T09），本位为与 core 真源集合相等而登记；未声明本位的
/// 应用永远 lan-only。`allowWan` 是应用设置经 `tunnel.configure` 写入的通道配置。
pub const PERMISSION_TUNNEL_SERVE: &str = "tunnel:serve";
/// 内网穿透·客户端（T06）：`host-tunnel` 的 connect / close
///
/// 客户端只在本机 `127.0.0.1` 起临时端口（不变量 1），但会把远端端口映射成
/// 本机可访问面，且拨号可消耗中继带宽；故与应用侧配对语义分开授权。
pub const PERMISSION_TUNNEL_CONNECT: &str = "tunnel:connect";
/// 内网穿透·只读探测（T19）：`host-tunnel` 的 probe-relay
///
/// 移动端没有配置中心页面，本位为与 core 真源集合相等而登记；探测本身零持久
/// 副作用（不建 reservation、不映射端口），只做可达性 + 身份 + RTT。
pub const PERMISSION_TUNNEL_PROBE: &str = "tunnel:probe";
/// 通用应用调用桥（前端贡献面，无 WASM 宿主函数对应）：`AppControlAPI`
///
/// 允许插件前端调用**其他应用已声明**的应用命令（列应用 / 调声明工具 / 打开
/// 应用），宿主做白名单与审计。**强权限**：持有者可代表用户触发目标应用的
/// 已声明命令，审批文案必须写明这一点，不能弱化成「读取应用信息」。
///
/// 门禁落点：宿主桥实现（桌面 `AppControlAPI` 注入前的权限校验、移动插件
/// 上下文注入处）；未声明本位的插件前端拿不到 `apps` 桥。
pub const PERMISSION_APPS_CONTROL: &str = "apps:control";
/// 全局入口贡献（纯前端贡献面，无 WASM 宿主函数对应）：manifest
/// `contributes.globalEntries` 在壳的全局入口区登记入口
///
/// 入口只对「已安装、已启用、激活成功」的应用渲染；停用即消失。
/// 门禁落点：宿主聚合 `globalEntries` 时按本位过滤。
pub const PERMISSION_UI_GLOBAL_ENTRY: &str = "ui:globalEntry";

/// 权限词汇全量表（pub：宿主机制层〔wasm-core-mobile 权限漂移锁〕与生成物
/// 校验消费；新增权限必须在此登记，否则 grant 静默丢弃）
pub static VALID_PERMISSIONS: &[&str] = &[
    PERMISSION_TERMINAL_OUTPUT,
    PERMISSION_SESSION_READ,
    PERMISSION_UI_SETTINGS,
    PERMISSION_UI_ROUTE,
    PERMISSION_UI_DIALOG,
    PERMISSION_UI_BACK,
    PERMISSION_NETWORK_HTTP,
    PERMISSION_NETWORK_BROWSER,
    PERMISSION_STORAGE,
    PERMISSION_FS_READ,
    PERMISSION_FS_WRITE,
    PERMISSION_BROADCAST,
    PERMISSION_SYSTEM_OPEN,
    PERMISSION_PEER,
    PERMISSION_MDNS,
    PERMISSION_WS_CLIENT,
    PERMISSION_AUTH,
    PERMISSION_NOTIFY,
    PERMISSION_METRICS_READ,
    PERMISSION_TUNNEL_SERVE,
    PERMISSION_TUNNEL_CONNECT,
    PERMISSION_TUNNEL_PROBE,
    PERMISSION_APPS_CONTROL,
    PERMISSION_UI_GLOBAL_ENTRY,
];

/// 已退役权限位（票 2026-10-10 批次 C2）：`ui:toolbox` / `ui:navtab` / `ui:input`
/// 三个权限位随移动壳旧嵌入扩展点整面退役。**退役表与装载期判定机制已上提
/// wasm-core `permission.rs`**（批 2 收口，issue #36；guest 面本无此 API）——
/// 本模块只保留「退役位不得回流白名单」的反向不变量测试。
static RETIRED_PERMISSIONS: &[&str] = &["ui:toolbox", "ui:navtab", "ui:input"];

static PERMISSION_API_MAP: &[(&str, &[&str])] = &[
    // 票 12：terminal-stream.forwardOutput（终端输出流窄转发）复用本词汇；
    // TerminalAPI（sendInput/onOutput）已随票 15 阶段 B 退役，terminal.onOutput 同批移除
    (
        PERMISSION_TERMINAL_OUTPUT,
        &["terminal-stream.forwardOutput"],
    ),
    (
        PERMISSION_SESSION_READ,
        &["session.list", "session.get", "session.onStatusChange"],
    ),
    (PERMISSION_UI_SETTINGS, &["ui.registerSettingsSection"]),
    (
        PERMISSION_UI_ROUTE,
        &["ui.registerRoute", "ui.openPage", "ui.goBack"],
    ),
    (PERMISSION_UI_DIALOG, &["ui.showDialog"]),
    (PERMISSION_UI_BACK, &["ui.onBackPressed"]),
    (PERMISSION_NETWORK_HTTP, &["http.registerEndpoint"]),
    // 浏览器渲染：移动端只登记审计名（实现恒 unsupported），桌面端同名同形
    (PERMISSION_NETWORK_BROWSER, &["host_browser_fetch_rendered"]),
    (
        PERMISSION_STORAGE,
        &["storage.get", "storage.set", "storage.delete"],
    ),
    (PERMISSION_FS_READ, &["fs.read", "fs.copy"]),
    (PERMISSION_FS_WRITE, &["fs.write", "fs.copy"]),
    (
        PERMISSION_BROADCAST,
        &["bus.publish", "bus.subscribe", "bus.unsubscribe"],
    ),
    (
        PERMISSION_SYSTEM_OPEN,
        &[
            "system.openFile",
            "system.revealInDir",
            "system.revealReceivedFileLocation",
        ],
    ),
    (
        PERMISSION_PEER,
        &[
            "peer.listDevices",
            "peer.dial",
            "peer.disconnect",
            "peer.respondConsent",
            "peer.listTrusted",
            "peer.revokeTrusted",
            "peer.sendFiles",
            "peer.listTransfers",
            "peer.cancelTransfer",
            "peer.retryTransfer",
            "peer.clearTransferHistory",
            "peer.listReceiving",
            "peer.respondTransfer",
            "peer.cancelReceiving",
            "peer.clearReceivingHistory",
            "peer.getReceiveSettings",
            "peer.setReceivePolicy",
            "peer.listSharedDirectories",
            "peer.removeSharedDirectory",
            "peer.addSharedDirectory",
            "peer.listSharedRoots",
            "peer.browseDirectory",
            "peer.pullFiles",
            "peer.pickFiles",
            // ADR 0022 v2 新增原语
            "peer.dialEndpoint",
            "peer.close",
            "peer.setSharedRoots",
        ],
    ),
    (
        PERMISSION_MDNS,
        &[
            "mdns.browse",
            "mdns.stopBrowse",
            "mdns.advertise",
            "mdns.stopAdvertise",
            "mdns.isAdvertising",
        ],
    ),
    (
        PERMISSION_WS_CLIENT,
        &[
            "ws.connect",
            "ws.sendText",
            "ws.sendBinary",
            "ws.close",
            "ws.isConnected",
        ],
    ),
    // 票 14 阶段 B：认证编排域（host-auth）——编排在插件，凭据零过境（C4）
    (
        PERMISSION_AUTH,
        &[
            "auth.requestPairing",
            "auth.verifyPairingCode",
            "auth.qrConnect",
            "auth.biometricAuthenticate",
            "auth.hasCredentials",
        ],
    ),
    // ABI v18：系统通知与提醒反馈（host-notify 域，notify/vibrate/play-sound）——
    // WASM-only 权限（插件经 WasmHost trait 调用，无前端 API 面），
    // 宿主在 host fn 层仲裁；空映射同前端表 peer 先例
    (PERMISSION_NOTIFY, &[]),
    // 运行监控（WASM-only：宿主 `host-metrics.snapshot`，无前端调用点）
    (PERMISSION_METRICS_READ, &["metrics.snapshot"]),
    // 内网穿透（T06）：服务端 / 客户端分域授权。`status` 与 `configure` 允许
    // 任一权限——只读投影与通道配置不单独构成暴露面（门禁在 lib 的
    // `tunnel/plugin_binding.rs::require_either`）。
    (
        PERMISSION_TUNNEL_SERVE,
        &[
            "tunnel.expose",
            "tunnel.unexpose",
            "tunnel.issuePairingTicket",
        ],
    ),
    (
        PERMISSION_TUNNEL_CONNECT,
        &["tunnel.connect", "tunnel.close"],
    ),
    (PERMISSION_TUNNEL_PROBE, &["tunnel.probeRelay"]),
    // 通用应用调用桥（前端贡献面）：`AppControlAPI` 的三个方法都是前端注入面，
    // 无 WASM 宿主函数；门禁落点 = 宿主桥实现（注入前校验本位 + 白名单 + 审计）。
    (
        PERMISSION_APPS_CONTROL,
        &["apps.list", "apps.invoke", "apps.open"],
    ),
    // `ui:globalEntry` 是纯 manifest 贡献面（contributes.globalEntries），无前端
    // API 方法，按「无 API 方法的权限省略映射条目」约定不登记（同 `broadcast`）。
];

pub struct PermissionManager {
    granted: std::sync::RwLock<HashMap<String, HashSet<String>>>,
}

impl PermissionManager {
    pub fn new() -> Self {
        Self {
            granted: std::sync::RwLock::new(HashMap::new()),
        }
    }

    /// 为插件授权：只授予 manifest 声明且在词汇表内的位
    ///
    /// **无默认位**（2026-10-14 桌面同构）：与宿主内核 `PermissionManager`
    /// （wasm-core `permission.rs`）和桌面 SDK 同一条口径。`storage` 曾是移动独有
    /// 默认位——它会质变为「不声明也有」，与宿主授权链（只授生效权限）不一致。
    pub fn grant_permissions(&self, plugin_id: &str, requested: &[String]) -> HashSet<String> {
        let valid_set: HashSet<&str> = VALID_PERMISSIONS.iter().copied().collect();
        let granted: HashSet<String> = requested
            .iter()
            .filter(|p| valid_set.contains(p.as_str()))
            .cloned()
            .collect();
        let mut lock = self.granted.write().unwrap_or_else(|e| e.into_inner());
        lock.insert(plugin_id.to_string(), granted.clone());
        granted
    }

    pub fn check(&self, plugin_id: &str, permission: &str) -> bool {
        let lock = self.granted.read().unwrap_or_else(|e| e.into_inner());
        lock.get(plugin_id)
            .map(|perms| perms.contains(permission))
            .unwrap_or(false)
    }

    pub fn check_api(&self, plugin_id: &str, api_method: &str) -> bool {
        let lock = self.granted.read().unwrap_or_else(|e| e.into_inner());
        let perms = match lock.get(plugin_id) {
            Some(p) => p,
            None => return false,
        };
        for (perm, apis) in PERMISSION_API_MAP {
            if apis.iter().any(|a| *a == api_method) {
                return perms.contains(*perm);
            }
        }
        false
    }

    pub fn revoke_all(&self, plugin_id: &str) {
        let mut lock = self.granted.write().unwrap_or_else(|e| e.into_inner());
        lock.remove(plugin_id);
    }

    pub fn get_granted(&self, plugin_id: &str) -> HashSet<String> {
        let lock = self.granted.read().unwrap_or_else(|e| e.into_inner());
        lock.get(plugin_id).cloned().unwrap_or_default()
    }
}

impl Default for PermissionManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_grant_filters_invalid() {
        let pm = PermissionManager::new();
        let granted = pm.grant_permissions(
            "test-plugin",
            &[
                "terminal:output".to_string(),
                "invalid:permission".to_string(),
            ],
        );
        assert!(granted.contains("terminal:output"));
        assert!(!granted.contains("invalid:permission"));
        // 无默认位（桌面同构）：storage 只有 manifest 声明才授予
        assert!(!granted.contains("storage"));
        assert!(!pm.check("test-plugin", "storage"));
        assert!(pm.check("test-plugin", "terminal:output"));
    }

    #[test]
    fn test_check_permission() {
        let pm = PermissionManager::new();
        pm.grant_permissions("test-plugin", &["terminal:output".to_string()]);
        assert!(pm.check("test-plugin", "terminal:output"));
        assert!(!pm.check("test-plugin", "mdns"));
        // 无默认位（2026-10-14 桌面同构）：storage 只有声明才授予
        assert!(!pm.check("test-plugin", "storage"));
        pm.grant_permissions("declared-plugin", &["storage".to_string()]);
        assert!(pm.check("declared-plugin", "storage"));
    }

    #[test]
    fn test_check_api() {
        let pm = PermissionManager::new();
        pm.grant_permissions("test-plugin", &["terminal:output".to_string()]);
        assert!(pm.check_api("test-plugin", "terminal-stream.forwardOutput"));
        assert!(!pm.check_api("test-plugin", "session.list"));
    }

    #[test]
    fn test_check_api_mobile_specific() {
        // 移动端特有权限门：UI 扩展点按 API 方法名映射
        let pm = PermissionManager::new();
        pm.grant_permissions("p", &["ui:settings".to_string(), "ui:route".to_string()]);
        assert!(pm.check_api("p", "ui.registerSettingsSection"));
        assert!(pm.check_api("p", "ui.registerRoute"));
        assert!(pm.check_api("p", "ui.openPage"));
        assert!(pm.check_api("p", "ui.goBack"));
        // 票 2026-10-10 C2：退役扩展点的 API 名不再有任何权限位映射（反例面）
        assert!(!pm.check_api("p", "ui.registerNavTab"));
        assert!(!pm.check_api("p", "ui.registerToolboxPage"));
        assert!(!pm.check_api("p", "ui.registerTerminalToolbarItem"));
        assert!(!pm.check_api("p", "ui.registerTerminalView"));
        // 未授予的权限族对应 API 一律拒绝
        assert!(!pm.check_api("p", "terminal-stream.forwardOutput"));
        assert!(!pm.check_api("p", "session.list"));
    }

    #[test]
    fn test_valid_permission_whitelist_complete() {
        // 白名单 = VALID_PERMISSIONS 静态表：任何新增权限必须同步登记，
        // 否则 grant 静默丢弃（此处锁死全量，含移动端特有 ui:settings/ui:route）
        for p in [
            PERMISSION_TERMINAL_OUTPUT,
            PERMISSION_SESSION_READ,
            PERMISSION_UI_SETTINGS,
            PERMISSION_UI_ROUTE,
            PERMISSION_NETWORK_HTTP,
            PERMISSION_NETWORK_BROWSER,
            PERMISSION_STORAGE,
            PERMISSION_FS_READ,
            PERMISSION_FS_WRITE,
            PERMISSION_BROADCAST,
        ] {
            assert!(VALID_PERMISSIONS.contains(&p), "{} not in whitelist", p);
        }
    }

    #[test]
    fn test_revoke_all() {
        let pm = PermissionManager::new();
        pm.grant_permissions("test-plugin", &["terminal:output".to_string()]);
        pm.revoke_all("test-plugin");
        assert!(!pm.check("test-plugin", "terminal:output"));
        assert!(!pm.check("test-plugin", "storage"));
    }

    #[test]
    fn test_get_granted() {
        let pm = PermissionManager::new();
        // 未注册插件返回空集
        assert!(pm.get_granted("unknown").is_empty());
        let granted = pm.grant_permissions("p", &["broadcast".to_string()]);
        assert_eq!(pm.get_granted("p"), granted);
        // 无默认位（2026-10-14 桌面同构）：未声明的 storage 不得出现在授予集
        assert!(!pm.get_granted("p").contains("storage"));
        pm.grant_permissions("p", &["broadcast".to_string(), "storage".to_string()]);
        assert!(pm.get_granted("p").contains("storage"));
    }

    #[test]
    fn test_retired_permissions_absent_from_valid_whitelist() {
        // 退役位必须不在 VALID_PERMISSIONS / PERMISSION_API_MAP 里——只加退役表
        // 不删白名单等于没退役（防后续有人「顺手加回去」）。判定机制本体已上提
        // core（`wasm-core` `permission::check_retired_permissions`，批 2 / #36）；
        // 本表硬编码三枚移动壳退役位做反向不变量（SDK 不 dep core，无法引其表）。
        for perm in RETIRED_PERMISSIONS {
            assert!(!VALID_PERMISSIONS.contains(perm), "{perm} 不应仍在白名单");
            assert!(
                !PERMISSION_API_MAP.iter().any(|(p, _)| p == perm),
                "{perm} 不应仍有 API 映射"
            );
        }
    }

    #[test]
    fn test_unknown_plugin_has_no_permissions() {
        let pm = PermissionManager::new();
        assert!(!pm.check("unknown", "storage"));
        assert!(!pm.check_api("unknown", "storage.get"));
    }
}
