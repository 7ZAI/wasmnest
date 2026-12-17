//! 应用启动主流程：Tauri builder / setup 装配 / invoke handler / RunEvent 循环
//!
//! 从模块入口拆出的 Application Setup 整段（模块入口只放声明与再导出）；
//! `run` / `run_with` 经 `bootstrap.rs` → lib.rs 再导出，外部路径
//! `wasmnest_desktop_lib::run{,_with}` 不变。日志接线 / 托盘 / 前端通道会话钩子
//! 分住同目录的 logging / tray / frontend_channel。

#[cfg(debug_assertions)]
use crate::bench_channel;
use crate::wasm_core;
use crate::{commands, plugin, plugin_updates, server, system};
use std::sync::Arc;
use tauri::{Emitter, Manager};
use wasmnest_host_sqlite::Database;

use super::frontend_channel::frontend_channel_session_hook;
use super::logging::init_logging;
use super::tray::setup_tray;
// 原生右键菜单抑制是 **Linux 专用**（Windows WebView2 / macOS WKWebView 由前端
// capture 阶段 preventDefault 覆盖）：这三个项在 context_menu.rs 里都带
// #[cfg(target_os = "linux")]，装配侧的注册与窗口销毁钩子也在同一 cfg 里。
// 少了这一行 cfg，非 Linux 目标会 E0432 unresolved import（首次三平台发布实测）。
#[cfg(target_os = "linux")]
use super::context_menu::{context_menu_ledger, forget_context_menu_label, native_context_menu_guard};

/// 应用启动时间，用于计算启动耗时
pub struct AppStartTime(pub(crate) std::time::Instant);

/// 宿主读取插件目录的环境变量名（启动流程的唯一读取点，`run_with` 也写它）
pub(crate) const PLUGINS_DIR_ENV: &str = "WASMNEST_PLUGINS_DIR";

/// 用户安装应用目录的环境变量名（覆盖 `app_data_dir()/plugins`）。
///
/// 存在理由：dev 与安装版共用同一个 `identifier`（`com.wasmnest.app`），
/// `app_data_dir` 因此完全相同——安装版 zip 装进用户目录的副本会与 dev 构建的
/// 内置产物争同一 id。内核裁决只看 semver（`load_builtin_and_user`：同更新源且
/// 用户副本版本严格新于内置才允许覆盖），而 dev 分支按 versioning 纪律不 bump，
/// 版本号停在上一发布值，于是「发布 tag 装出来的副本」恒新于「dev 源码构建」，
/// 运行的是旧代码却显示更高版本（2026-12-07 实测：内置 0.0.2 / 用户 0.0.3）。
///
/// 设为独立目录即隔离 dev 与安装版的用户安装面；未设置时行为逐字不变。
pub(crate) const USER_PLUGINS_DIR_ENV: &str = "WASMNEST_USER_PLUGINS_DIR";

/// 用户安装应用目录在 `app_data_dir` 下的默认子目录名。
///
/// dev 构建用 `plugins-dev` 与安装版 `plugins` 分开：不设该隔离时，dev 与安装版
/// 争同一目录，dev 运行的是安装版留下的旧副本（见 [`USER_PLUGINS_DIR_ENV`]）。
/// 判据用 `tauri::is_dev()`（= `!custom-protocol`），因此 `pnpm run tauri:dev`、
/// 裸 `tauri dev`、`cargo tauri dev` 三条路径一致生效——不依赖启动脚本注入。
fn default_user_plugins_subdir() -> &'static str {
    if tauri::is_dev() {
        "plugins-dev"
    } else {
        "plugins"
    }
}

/// 解析用户安装应用目录：显式覆盖优先，否则 `app_data_dir/<dev?plugins-dev:plugins>`。
///
/// 与 [`PLUGINS_DIR_ENV`] 同口径：空字符串等同「未设置」（回退默认），
/// 但拼错的路径只告警不阻断——用户安装目录缺失是合法状态（全新安装尚未装任何
/// 应用），阻断启动的收益远小于代价。
pub(crate) fn resolve_user_plugins_dir(app_data_dir: impl Into<std::path::PathBuf>) -> std::path::PathBuf {
    let from_env = std::env::var(USER_PLUGINS_DIR_ENV)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from);
    match from_env {
        Some(dir) => {
            tracing::info!("User plugins dir from {USER_PLUGINS_DIR_ENV}: {:?}", dir);
            dir
        }
        None => app_data_dir.into().join(default_user_plugins_subdir()),
    }
}

/// 把外部插件目录写进宿主启动环境，返回写入的目录。
///
/// 空路径必须显性失败：启动流程把空字符串与「未设置」同等对待（回退内置插件目录），
/// 静默回退会让调用方误以为自己的目录已生效（「不静默降级」口径）。
pub(crate) fn apply_plugins_dir_env(plugins_dir: impl Into<std::path::PathBuf>) -> std::path::PathBuf {
    let dir = plugins_dir.into();
    assert!(
        !dir.as_os_str().is_empty(),
        "run_with: plugins_dir 不能为空（空值会被宿主当作未设置而回退内置插件目录）"
    );
    std::env::set_var(PLUGINS_DIR_ENV, &dir);
    dir
}

/// 以指定插件目录启动宿主（通用 runtime crate 的注入入口）。
///
/// 与 [`run`] 的唯一差别：启动前把 `plugins_dir` 写入 `WASMNEST_PLUGINS_DIR`；
/// 宿主其余行为（内置目录回退、asset scope 动态放行、发布链路）逐字不变。
/// 每个进程只应调用一次（Tauri 事件循环只能初始化一次）。
pub fn run_with(plugins_dir: impl Into<std::path::PathBuf>) {
    apply_plugins_dir_env(plugins_dir);
    run();
}

pub fn run() {
    let app_start = AppStartTime(std::time::Instant::now());
    let start = app_start.0;

    let mut builder = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_os::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(frontend_channel_session_hook());

    // Linux：正式版抑制 WebView 原生右键菜单的页面加载钩子（dev 注册但空转）
    #[cfg(target_os = "linux")]
    {
        builder = builder.plugin(native_context_menu_guard());
        // 窗口销毁即丢弃其去重记录：同一会话关窗后重开得到的是全新 webview 实例，
        // 但 label 复用（`terminal-${session.id}`），不清理则新窗口永不被连接信号。
        builder = builder.on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::Destroyed) {
                forget_context_menu_label(context_menu_ledger(), window.label());
            }
        });
    }

    // WDIO 测试插件仅 debug 构建注册（release 不编译该依赖、不注册该插件）
    #[cfg(debug_assertions)]
    {
        builder = builder.plugin(tauri_plugin_wdio::init());
    }

    let app = builder
        .setup(move |app| {
            app.manage(app_start);

            // P0 PoC：仅在 debug + Linux 且显式设置 WASMNEST_LOGIN_SPIKE 时开窗
            #[cfg(all(debug_assertions, target_os = "linux"))]
            crate::login_spike::maybe_spawn(app.handle());

            // 平台条件默认窗口尺寸：tauri.conf.json 全局默认 1300×900 适配
            // Windows/macOS（字符渲染密度与 DPI 匹配），Linux（WebKitGTK）在
            // 此放大到 1560×1080（曾全局改大导致 Windows 默认窗口过大，见
            // b33e5d99 反例，改为仅 Linux 生效）。set_size 失败仅降级为全局
            // 默认小窗，不阻断启动。
            #[cfg(target_os = "linux")]
            {
                if let Some(win) = app.get_webview_window("main") {
                    // 目标窗口尺寸（逻辑像素）：Linux 下才放大，Windows/macOS 沿用全局默认
                    let target = tauri::LogicalSize::new(1560.0f64, 1080.0f64);
                    // 居中位置用目标尺寸一次性原子计算，替代 set_size 后 center()：
                    // center() 内部读 outer_size() 缓存，在 set_size 异步请求（tao
                    // window_requests 通道）执行前仍是旧值 1300×900，且 GTK resize
                    // 左上角锚定，导致窗口扩大后中心点偏向右下、补偿失效。
                    // 位置与尺寸同源于 target，与请求执行顺序无关。
                    let monitor = win
                        .current_monitor()
                        .ok()
                        .flatten()
                        .or_else(|| win.primary_monitor().ok().flatten());
                    if let Some(monitor) = monitor {
                        let scale = monitor.scale_factor();
                        let work_area = *monitor.work_area();
                        // 物理像素计算，语义与 tauri 内部 calculate_window_center_position
                        // 一致（work_area 居中，避开 Dock / 任务栏）
                        let target_phys = target.to_physical::<u32>(scale);
                        let x = (work_area.size.width as i32 - target_phys.width as i32) / 2 + work_area.position.x;
                        let y = (work_area.size.height as i32 - target_phys.height as i32) / 2 + work_area.position.y;
                        if let Err(e) = win.set_size(target) {
                            tracing::warn!(error = %e, "Linux 默认窗口尺寸调整失败，沿用全局默认");
                        }
                        if let Err(e) = win.set_position(tauri::PhysicalPosition::new(x, y)) {
                            // 定位失败不阻断启动：仅记录，窗口回落 WM 默认放置
                            tracing::warn!(error = %e, "Linux 默认窗口居中定位失败，沿用窗口管理器默认位置");
                        }
                    } else {
                        // 无显示器信息（极端环境）：仅调整尺寸，位置交给窗口管理器
                        if let Err(e) = win.set_size(target) {
                            tracing::warn!(error = %e, "Linux 默认窗口尺寸调整失败，沿用全局默认");
                        }
                    }
                }
            }

            // 注：正式版禁用右键原生菜单（Linux WebKitGTK context-menu 信号）由
            // native_context_menu_guard 插件的页面加载钩子统一处理，覆盖每个 webview。

            let app_handle = app.handle();

            // 启动早期日志通道：build_logging 之前（config 复制/加载、dev reset）的日志
            // 写入 bootstrap.log（release 构建启动失败证据不丢），init_logging 之后由
            // runtime 文件接管；初始化失败仅降级为控制台（eprintln），不阻断启动
            let log_dir = app_handle.path().app_log_dir().expect("Failed to get log directory");
            if let Err(e) = system::logging::bootstrap_init(&log_dir) {
                eprintln!("[logging] bootstrap channel init failed: {e}");
            }

            let config_path = app_handle
                .path()
                .app_data_dir()
                .expect("Failed to get app data dir")
                .join("config.properties");

            // 首次启动时从打包资源复制默认配置到 AppData
            // 后续启动直接使用 AppData 中的配置，用户修改不会丢失
            if !config_path.exists() {
                if let Ok(resource_path) = app_handle
                    .path()
                    .resolve("resources/config.properties", tauri::path::BaseDirectory::Resource)
                {
                    if resource_path.exists() {
                        if let Some(parent) = config_path.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        match std::fs::copy(&resource_path, &config_path) {
                            Ok(_) => system::logging::bootstrap_log(
                                tracing::Level::INFO,
                                format!("Default config copied from resource to {}", config_path.display()),
                            ),
                            Err(e) => system::logging::bootstrap_log(
                                tracing::Level::ERROR,
                                format!("Failed to copy default config: {e}, using built-in defaults"),
                            ),
                        }
                    }
                }
            }

            // 先加载配置，再初始化日志系统，使日志行为可配置
            let app_config = crate::system::config::AppConfig::load(&config_path).unwrap_or_else(|e| {
                system::logging::bootstrap_log(
                    tracing::Level::ERROR,
                    format!("Failed to load config, using defaults: {e}"),
                );
                crate::system::config::AppConfig::default()
            });

            // 初始化日志系统（依赖已加载的 LogConfig）
            init_logging(app.handle(), &app_config.log)?;

            // 初始化全局配置单例
            crate::system::config::AppConfig::init(app_config.clone());

            // 开屏首帧的深浅色：静态首屏（public/splash.css）早于任何 JS，只认
            // prefers-color-scheme，读不到 AppConfig.ui.theme。这里趁 webview 还没绘制，
            // 把设置翻译成窗口主题（Linux = GTK prefer-dark-theme）让媒体查询直接对上，
            // 三段开屏（静态首帧 → SplashLoading → 壳）才是同一套深浅色。
            // 窗口主题在创建窗口前设定，静态首屏就不会先闪一帧错色。
            if let Some(window) = app.get_webview_window("main") {
                system::appearance::apply_window_appearance(&window, &app_config.ui.theme);
            }

            // 同步 PowerManager 开关状态到配置值
            crate::system::power::power_manager().set_enabled(app_config.network.prevent_sleep);

            // 启动电源唤醒监听：Windows 显示器长时间熄灭/锁屏后，WebView2 可能黑屏且不自愈，
            // 系统唤醒时强制窗口重绘（1px 抖动 + 最小化/还原，迫使 WebView2 重建交换链）
            crate::system::power_wake::spawn_wake_monitor(app_handle.clone());

            // 保存 resource_dir 供 AppContext 与插件资源加载使用
            let resource_dir = app_handle.path().resource_dir().expect("Failed to get resource dir");

            // 解析桌面端插件目录
            // dev 模式下 resolve 指向 target/debug/resources/...（Tauri 不自动复制资源）
            // 生产模式下 resolve 指向安装目录的 resources/...（打包时已包含）
            // 因此 dev 模式回退到源码目录
            let plugins_dir = {
                // 外部指定优先（wasm-app 工程 dev：`WASMNEST_PLUGINS_DIR`）
                //
                // 宿主以**构建产物**（`tauri build --debug` 的可运行 app image）分发时，
                // 不再有「平台仓源码目录」可 fallback：各 wasm-app 把自己的产物写进
                // 该目录（`<dir>/<appId>/…`），宿主侧 PluginDevWatcher 监听它触发热重载。
                // 未设置本变量时行为**逐字不变**（发布链路与平台仓 dev 均不受影响）。
                let from_env = std::env::var(PLUGINS_DIR_ENV)
                    .ok()
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty())
                    .map(std::path::PathBuf::from);
                match from_env {
                    Some(dir) => {
                        if dir.exists() {
                            tracing::info!("Plugin dir from WASMNEST_PLUGINS_DIR: {:?}", dir);
                        } else {
                            // fail-visible：拼错路径会得到一个空应用列表，必须喊出来
                            tracing::error!(
                                "WASMNEST_PLUGINS_DIR 指向的目录不存在，内置应用将为空: {:?}",
                                dir
                            );
                        }
                        dir
                    }
                    None => {
                        let resolved = app_handle
                            .path()
                            .resolve("resources/plugins/desktop", tauri::path::BaseDirectory::Resource)
                            .expect("Failed to resolve plugins directory");
                        if resolved.exists() {
                            resolved
                        } else {
                            // dev 模式 fallback：使用源码目录
                            let manifest_dir =
                                std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR not set");
                            let fallback = std::path::PathBuf::from(manifest_dir)
                                .join("resources")
                                .join("plugins")
                                .join("desktop");
                            tracing::info!(
                                "Plugin resolved path not found, falling back to source dir: {:?}",
                                fallback
                            );
                            fallback
                        }
                    }
                }
            };

            // 用户插件目录（默认 app_data_dir/plugins）：zip 安装的插件所在地（可卸载），
            // 与只读的内置目录（resource_dir/resources/plugins/desktop）分离。
            // 应用整包同样要从这里经 asset 协议装载 / 读图标，故与内置目录一起放行。
            //
            // `WASMNEST_USER_PLUGINS_DIR` 可把它指向独立目录：dev 与安装版共用同一
            // `identifier`，默认路径下两者的用户安装面是同一个——dev 分支版本号停在
            // 上一发布值，安装版副本恒满足内核「同更新源且版本更新」的覆盖例外，
            // 于是 dev 运行的是旧代码（见常量注释）。隔离后两条路径互不干扰。
            let user_plugins_dir = resolve_user_plugins_dir(
                app_handle
                    .path()
                    .app_data_dir()
                    .expect("Failed to get app data dir"),
            );

            // ==================== 应用整包目录进 asset protocol 作用域 ====================
            //
            // 壳前端装载应用前端经 asset 协议取件，两处同源：
            //   - 挂载包：动态 `import(convertFileSrc(<plugins_dir>/<appId>/index.js))`
            //   - 应用图标：`<img src=convertFileSrc(<plugins_dir>/<appId>/icon.svg)>`
            // 路径不在 asset 协议的允许作用域内 → 一律 403，且两种表现都很隐蔽：
            //   动态 import 失败 → 挂载槽转错误面（「应用界面加载失败，可重试」）；
            //   图片加载失败   → 图标回退成壳内通用 glyph（BedCode 落到 transfer 图形）。
            //
            // `tauri.conf.json` 的静态作用域只有 `$RESOURCE` / `$APPCONFIG` / `$APPDATA`
            // 三族，覆盖的是「插件目录在 resource 基目录之下」那一种形态（平台仓 dev 的
            // `target/debug/resources/plugins/desktop`、打包安装后的 `resources/plugins`）。
            // 而 `WASMNEST_PLUGINS_DIR` 允许把插件目录指到**任意**路径（应用仓
            // `apps/<slug>/desktop/.dev-host/plugins` 就是这种），那类路径落在静态作用域
            // 之外 → 403（2026-10-21 实测：dev:host 起宿主后点 app 即报
            // 「Importing a module script failed.」+ 图标回退）。
            //
            // 故这里按解析出的**真源目录**动态放行：scope 的 pattern 集合是 Arc 共享，
            // 运行时追加对已创建的 webview 同样生效（asset 处理器持的是同一份 Scope 的
            // 克隆）。放行范围 = 插件目录子树 = 应用整包（index.js / icon.svg / 随包资源），
            // 不扩大到宿主其它资源面。
            //
            // 目录先 canonicalize：作用域匹配时请求路径也会被 canonicalize（解符号链接），
            // 模式串必须用同一形态才匹配得上（路径含符号链接时不 canonicalize 会 403）。
            // 两个根都要放行：内置（随包）与用户 zip 安装目录。漏掉后者时，
            // 「安装成功、后端运行、界面加载失败」会再次出现（整包 index.js 403）。
            for (label, dir) in [("builtin", &plugins_dir), ("user", &user_plugins_dir)] {
                let asset_scope_dir = dir.canonicalize().unwrap_or_else(|_| dir.clone());
                match app
                    .asset_protocol_scope()
                    .allow_directory(&asset_scope_dir, true)
                {
                    // fail-visible：放行失败 = 应用前端与图标必然 403，必须喊出来
                    Err(e) => tracing::error!(
                        "asset protocol scope: failed to allow {label} plugins dir {:?}: {e}",
                        asset_scope_dir
                    ),
                    Ok(()) => tracing::info!(
                        "asset protocol scope: {label} plugins dir allowed {:?}",
                        asset_scope_dir
                    ),
                }
            }

            // HTTP 面与 WS 面各自一个端口，两个都要检查可用性
            let http_port = app_config.network.port;
            let ws_port = app_config.network.ws_port;

            let http_port = match server::host_port::check_and_resolve_port(
                &app_handle,
                http_port,
                server::host_port::PortSlot::Http,
            ) {
                Ok(port) => port,
                Err(e) => {
                    tracing::error!("HTTP port check failed: {}", e);
                    http_port // 使用原端口，服务器启动会失败并记录日志
                }
            };
            let ws_port = match server::host_port::check_and_resolve_port(
                &app_handle,
                ws_port,
                server::host_port::PortSlot::WebSocket,
            ) {
                Ok(port) => port,
                Err(e) => {
                    tracing::error!("WS port check failed: {}", e);
                    ws_port // 使用原端口，服务器启动会失败并记录日志
                }
            };
            if http_port == ws_port {
                // 两个端口都被退到同一个值：不能再启动（同一进程两个 HttpServer
                // 不可能绑同一 ip:port），显式留痕而不是让第二个 bind 失败
                tracing::error!(http_port, "http and websocket ports collide after resolution");
            }

            let db_path = app_handle
                .path()
                .app_data_dir()
                .expect("Failed to get app data dir")
                .join("wasmnest.db");

            if let Some(parent) = db_path.parent() {
                std::fs::create_dir_all(parent)?;
            }

            // 对等网络节点身份：目录与 DB 同源解析自 app_data_dir（宿主只
            // 注入目录），node_identity.json 与 wasmnest.db 并列存放；错误经 ? 上抛
            // 走既有启动失败路径——静默换身份会让对端可信列表全部失效
            let peer_net_data_dir = app_handle.path().app_data_dir().expect("Failed to get app data dir");
            wasmnest_server_peer_net::init_node_identity(&peer_net_data_dir)?;

            // 对等网络节点状态容器：节点生命周期由应用作用域服务租约
            // 驱动——插件经 host-peer.start-node / stop-node 按插件 id 记账，首个
            // 引用拉起、最后一个引用关停（见 `net.peer-node` 服务）；宿主不再按
            // 产品 id 驱动，也没有无属主的启动命令面。
            // 状态以 Arc 托管：peer-net 引擎派生任务需要
            // 克隆句柄跨 await 存活（drive_gate / session_watch / 入站桥 /
            // 发现刷新订阅）；命令壳与 host_api 经 peer_ctx 一次装配
            app.manage(Arc::new(wasmnest_server_peer_net::PeerNetState::default()));
            // peer-engine 状态仅保存当前引擎会话控制句柄与事件快照，不是业务持久化真源；
            // 任务、历史、设置均由 file-transfer 插件私有库持有。
            app.manage(Arc::new(wasmnest_server_peer_net::peer_engine_transfer::PeerTransferState::default()));
            app.manage(Arc::new(wasmnest_server_peer_net::peer_engine_receive::PeerReceiveState::default()));
            app.manage(Arc::new(wasmnest_server_peer_net::peer_engine_remote::PeerRemoteState::default()));

            let db = Database::new(&db_path)?;
            db.init_schema()?;

            let db = Arc::new(std::sync::Mutex::new(db));

            // 宿主**不再持有**入场签发密钥（签发/验签均在认证
            // 中心），故此处无密钥预生成。旧的 `plugin_secrets` 属主 `host` 行
            // （`('host','jwt.key')`）由 `db::run_migrations` 幂等清理（见
            // migrations 的 v33 条目）——那是不可达的旧密钥材料，留着只是白给的面。

            // ==================== 创建所有全局单实例 ====================

            // 采集系统基本信息（OS / 设备名称 / IP），挂载到 AppContext 供全局引用
            let system_info = Arc::new(system::info::SystemInfo::collect());

            let resource_dir_arc = Arc::new(resource_dir);
            // 内核会话管理器 / 配置管理器不再装配——会话真源在
            // `com.wasmnest.bedcode` 登记域，宿主只保留 `session_gateway`
            // 窄转发层（互调 api + `host-pty` 引擎）。
            // app_handle_arc 需在 plugin_host 之前创建，因为 PluginHost::new() 需要它构建 HostContextFns
            let app_handle_arc = Arc::new(app_handle.clone());
    // T10：宿主句柄登记（核心零 Tauri；宿主 adapter 经 CtxAppHandle 取用）
    crate::plugin::host::host_app::install(app_handle_arc.clone());

            // mDNS 广播句柄：**必须早于 `PluginHost::new` 创建并托管**——传输面
            // 服务可能在基础服务 / 内部业务组件激活期（new 内部）被 acquire，supervisor
            // start 的广播登记经 Tauri managed state 解析它（早于 AppContext 注册）。
            let mdns_advertiser = Arc::new(tokio::sync::RwLock::new(
                wasmnest_discovery_engine::advertiser::MdnsAdvertiser::new(),
            ));
            // 提前托管：链路加密启动装配与 server 端口面在 `PluginHost::new` 之前
            // 就需要 DB / 广播句柄（激活期 acquire 会真正拉起服务）
            app.manage(db.clone());
            app.manage(mdns_advertiser.clone());

            // 链路加密先于任何服务启动装配：第一条流量就要按应用策略裁决；
            // 身份损坏时加密不可用（策略由核心逐条 error 留痕），不阻断启动。
            tauri::async_runtime::block_on(server::composition::init_link_crypto_at_startup(&app_handle));

            // 装配服务器端口（宿主壳实现注入；supervisor /
            // ws / http / peer-net 的「无 AppContext」保守分支依赖本注册表）。
            // **必须早于 `PluginHost::new`**：基础服务 / 内部业务组件在 new 内激活；激活期
            // 的 peer 节点请求（file-transfer）会 acquire 服务，且界面租约随后
            // 启动传输面——两者都需要本注册表 + 托管状态。
            // 句柄直传：本注册表早于 AppContext 注册，路径面靠它解析（2026-10-07 修）。
            crate::server::composition::install_server_ports_with(Some(app_handle_arc.clone()));

            // 服务器端口只记录配置，不启动（启停由 net.transport 服务租约决定）
            let supervisor = crate::server::supervisor::ServerSupervisor::global();
            tauri::async_runtime::block_on(supervisor.init_config(http_port, ws_port));

            // 应用作用域服务注册表：传输面 + 对等网络节点。必须在 `PluginHost::new`
            // 之前完成注册与注入——角色驱动组件 / 应用 activate 可能请求 peer 节点
            // 服务（acquire），内核生命周期回收也需要同一份注册表。
            // 传输面 boot 不无条件启动：端点注册只预登记；界面租约（普通应用）在
            // 挂载时才 acquire，服务端型应用（manifest `backgroundTransport`）由内核
            // 在各自启动成功后 acquire（含 `PluginHost::new` 内角色激活的基础服务 / 内部业务）。
            let service_registry = Arc::new(wasmnest_base::service::ServiceRegistry::new());
            crate::server::transport_service::TransportService::register(&service_registry)
                .expect("register net.transport service (duplicate key = assembly bug)");
            wasmnest_server_peer_net::service::PeerNodeService::register(
                &service_registry,
                crate::server::peer_net_cmds::peer_ctx(&app_handle),
            )
            .expect("register net.peer-node service (duplicate key = assembly bug)");

            // 内网穿透：隧道管理器（单一引用计数）+ `net.tunnel` 服务租约。
            // 管理器必须在 `PluginHost::new` 之前装好：WIT 绑定层在插件激活期就会
            // 取端口与管理器，取不到是 fail-visible 错误（不静默 lan-only）。
            let tunnel_manager = std::sync::Arc::new(
                wasmnest_server_peer_net::tunnel::TunnelManager::new(
                    std::sync::Arc::new(wasmnest_server_peer_net::tunnel::PeerCtxEngine::new(
                        crate::server::peer_net_cmds::peer_ctx(&app_handle),
                    )),
                    std::sync::Arc::new(crate::plugin::domains::tunnel::DesktopPeerFaceStarter::new(
                        wasmnest_base::config::NetworkConfig::default(),
                        crate::server::composition::transport_faces(),
                    )),
                    wasmnest_server_peer_net::DEFAULT_PEER_PORT,
                    wasmnest_server_peer_net::tunnel::DEFAULT_RELAY_CONTROL_PORT,
                )
                .expect("assemble tunnel manager (management ports must be real)"),
            );
            crate::plugin::domains::tunnel::install_manager(std::sync::Arc::clone(&tunnel_manager));
            wasmnest_server_peer_net::tunnel::TunnelService::register(&service_registry, tunnel_manager)
                .expect("register net.tunnel service (duplicate key = assembly bug)");


            // 对等网络上下文装配端口：核心不再持 provider 槽 / `PeerCtx` 类型，本宿主在
            // 装配期登记（peer_net_cmds::peer_ctx 读 tauri managed state + server 端口
            // 装配）。未登记（无头 / 单测）→ 能力域报 HEADLESS_UNAVAILABLE。
            let peer_ctx_provider: Arc<crate::plugin::host::peer_ctx::PeerCtxProvider> = {
                let handle = app_handle_arc.clone();
                Arc::new(move || crate::server::peer_net_cmds::peer_ctx(&handle))
            };
            crate::plugin::host::peer_ctx::install(peer_ctx_provider);
            // 第一方免弹窗归属清单（产品数据）由 lib 装配时注入——
            // 判定逻辑在 wasm-core（机制），清单真源在本文件即可（first_party_dirs.rs）
            let first_party_dirs = crate::first_party_dirs::first_party_dirs();
            // 应用整包目录（= 插件目录）：路径真源与 PluginHost 装配无关，提前托管——
            // 图标 / 整包路径命令在后台装配期间即可用。
            app.manage(plugin::app::assets::AppAssetsDir::new(
                plugins_dir.clone(),
                user_plugins_dir.clone(),
            ));

            // ==================== 宿主装配后台化 ====================
            //
            // PluginHost 装配 = 扫描 + 角色驱动层（L1/L2）编译激活；业务应用（L3）
            // 首次打开时按需编译，不再进启动链路。扫描只读 manifest，服务层 debug
            // 实测取决于 wasmtime 编译缓存是否命中。放在 `setup` 里同步跑
            // 会占住主线程：webview 的页面加载事件要等 `setup` 返回才送达（2026-12-04
            // 实测：进程启动 14:28:52 → 页面 Started 14:29:01.613，宿主自报后端初始化
            // 8839ms），开屏动画因此被整体推迟到装配结束之后。挪到后台线程后 `setup`
            // 立即返回，页面先加载、开屏先出现，装配耗时与「开屏何时出现」解耦。
            //
            // 前端经 `host_ready` 命令等装配结束再渲染壳子树 / 拉清单（见
            // `bootstrap/host_ready.rs`）；装配失败也发信号，由后续命令把真实错误报出来。
            let host_ready = Arc::new(super::host_ready::HostReady::new());
            app.manage(host_ready.clone());
            let assembly = HostAssembly {
                app_handle: app_handle.clone(),
                db: db.clone(),
                plugins_dir: plugins_dir.clone(),
                user_plugins_dir,

                first_party_dirs,
                service_registry: service_registry.clone(),
                mdns_advertiser: mdns_advertiser.clone(),
                resource_dir: resource_dir_arc.clone(),
                system_info: system_info.clone(),
                host_ready: host_ready.clone(),
            };
            std::thread::Builder::new()
                .name("wasmnest-host-assembly".to_string())
                .spawn(move || assemble_plugin_host(assembly))
                .expect("spawn host assembly thread");

            // ==================== 传输面按需启动 ====================
            //
            // 不再在此永久启动 server：应用调 `host-http-endpoint.register-endpoint` /
            // `host-websocket-server.register-endpoint` 时经服务租约 acquire
            // `net.transport`，首个引用拉起（Actix + mDNS 广播 + 防休眠 + 指标采样），
            // 最后一个引用释放关停。零应用 = 零监听 / 零广播。
            //
            // 链路加密装配、WS 管理器 init、端口注册表、服务注册表均已在上方
            // `PluginHost::new` 之前完成（激活期 acquire 需要）。

            // 写入端口文件（HTTP 面端口；与拆分前语义一致——这个文件历来是
            // 「对外服务器端口」，WS 面端口另有 `network.ws-port` 契约）
            let app_handle_clone = app_handle.clone();
            let port_file_port = http_port;
            tauri::async_runtime::spawn(async move {
                let port_file = app_handle_clone
                    .path()
                    .app_data_dir()
                    .ok()
                    .map(|p| p.join("wasmnest-port.txt"));

                if let Some(port_file) = port_file {
                    if let Some(parent) = port_file.parent() {
                        let _ = tokio::fs::create_dir_all(parent).await;
                    }
                    if let Err(e) = tokio::fs::write(&port_file, port_file_port.to_string()).await {
                        tracing::warn!("Failed to write port file: {}", e);
                    } else {
                        tracing::info!("Wrote port file: {}", port_file.display());
                    }
                }
            });

            // 原先在这里启动的「SessionManager 状态事件 → 前端
            // `session-status-changed`」转发器已退役（订阅源对插件会话无流量、
            // 前端零消费方），见 `events.rs` 模块头。

            setup_tray(app_handle)?;

            let init_elapsed = start.elapsed();
            tracing::info!(
                "WasmNest Desktop setup done - HTTP face on {http_port} / WS face on {ws_port} (setup 耗时: {}ms；PluginHost 装配在后台线程继续)",
                init_elapsed.as_millis()
            );

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // Session / PTY Input：**会话命令面已整体注销**——
            // 列表 / 单查 / 尺寸 / 写入 / 特殊键五条连壳删除，消费方改指插件
            // 命令面（`session.list` / `session.get` / `session.action.resize` /
            // `session.input`），见 commands.rs 会话命令节头部注释
            // 终端输出面（已摘除）：旧 Channel 传输命令
            // （subscribe_terminal_channel / unsubscribe_terminal_channel /
            // terminal_channel_ack，commands/terminal_stream.rs）已随宿主前端
            // 消费方摘除——插件输出改经 host-session.output-ring-fetch 原语
            // （插件命令面 session.output.pull）拉取，宿主不留降级输出传输
            // 配对 / QR / 连接历史命令面已注销：产品面归 com.wasmnest.bedcode 插件的
            // session.pairing.* / session.qr.* / session.devices.* / session.history.*
            // （凭据签发与 `pairings` 表仍在内核 auth 模块，宿主只留原语与记录面）
            commands::set_log_level,
            commands::save_log_settings,
            commands::open_log_dir,
            commands::open_external_url,
            // Updater（外壳命令：updater:default 权限已撤除，发起权收归 Rust）
            commands::check_for_update,
            commands::install_update,
            // Settings
            commands::get_app_settings,
            commands::save_app_settings,
            commands::set_terminal_bg_image,
            commands::clear_terminal_bg_image,
            // 壳自定义壁纸：Rust 侧取图 + 复制到 app_data（前端无 fs 权限）
            commands::pick_custom_wallpaper,
            commands::clear_custom_wallpaper,
            // Utility
            commands::ping,
            commands::get_app_version,
            // 宿主后台装配就绪门（PluginHost 在后台线程装配；前端首屏等它）
            super::host_ready::host_ready,
            commands::confirm_window_close,
            // Dev Console Relay（仅 dev：前端 console 日志转发，写 runtime.*.log + frontend.*.log 单独文件，见 commands.rs Dev Console Log Relay 节）
            #[cfg(debug_assertions)]
            commands::report_frontend_log,
            // 桥接基准 · Channel 传输面（仅 debug：debug-only 测试面，
            // 零业务语义、不碰既有能力）
            #[cfg(debug_assertions)]
            bench_channel::bench_channel_stream_bytes,
            #[cfg(debug_assertions)]
            bench_channel::bench_channel_stream_text,
            #[cfg(debug_assertions)]
            bench_channel::bench_channel_stream_raw,
            // Plugin（命令定义在 plugin/commands/；注册面直接写真实归属，
            // 不经 commands 再导出——避免「注册在 commands、定义在 api_bridge」的
            // 归属误导，也避免 glob 再导出的静默遮蔽）
            plugin::commands::registry::plugin_list_loaded,
            plugin::commands::registry::plugin_get_info,
            // 应用整包目录（壳装载独立构建的 app 前端，路径真源在宿主）
            plugin::app::assets::plugin_get_asset_dir,
            // 应用包内文本资源（SVG 图标内联，绕过 WebKitGTK 自定义协议不渲染 SVG 图片）
            plugin::app::assets::plugin_get_asset_text,
            // 外部应用包选取与识别（安装前半程：原生对话框 + peek plugin.json id；
            // 安装本体 = plugin_install_from_file，宿主面凭证门在 plugin::commands::install）
            plugin::commands::install_picker::plugin_pick_app_package,
            // app 前端 env.invoke 白名单查询（真源 = commands.rs
            // APP_FRONTEND_INVOKE_WHITELIST，前端白名单代理启动时取用）
            commands::plugin_frontend_invoke_whitelist,
            plugin::commands::activation::plugin_preauthorize,
            plugin::commands::activation::plugin_activate,
            plugin::commands::activation::plugin_deactivate,
            plugin::commands::activation::plugin_approve,
            plugin::commands::activation::plugin_get_activated_state,
            plugin::commands::identity::plugin_frontend_loader_session,
            plugin::commands::identity::plugin_channel_token,
            plugin::commands::install::plugin_install_from_file,
            // 卸载覆盖 api_bridge 裸臂：带 keepData 数据保留策略
            plugin::app::lifecycle::plugin_uninstall,
            // 应用更新链路（plugin_updates.rs：GitHub Release 检查 + 校验下载；
            // 安装复用 plugin_install_from_file 升级模式，兼容判断在壳前端）
            plugin_updates::plugin_check_app_update,
            plugin_updates::plugin_download_update,
            // `plugin_pick_app_zip` 已注销（2026-11-03 审核）：SysAppsView 的
            // 「安装应用（本地 zip）」重复卡片删除后，本命令在前端再无消费者。
            // 按仓规「退役面收口 / 不留无消费者的 invoke 面」，命令实现与注册一并移除；
            // 选包能力仍由 `state.installApp()` 那条主链路提供（走原生对话框 + 安装命令）。
            // 插件自报面（#48）：身份门在命令体内（插件令牌只能标自己），
            // 不用 api_bridge 的无凭证版本
            plugin::app::lifecycle::plugin_mark_error,
            plugin::commands::diagnostics::plugin_frontend_load_report,
            // 生命周期偏好/状态（桌面补移动端同款缺失臂，语义逐字一致；编排层在
            // plugin/app/lifecycle.rs，与 api_bridge 的清单/启停/审批/卸载臂并存）
            // 壳主屏清单（注册表投影 + enabled/autostart 同位，一次 IPC 取齐）；
            // 应用前端消费的 plugin_list_loaded 形状不变
            plugin::app::lifecycle::plugin_list_with_prefs,
            plugin::app::lifecycle::plugin_is_enabled,
            plugin::app::lifecycle::plugin_set_enabled,
            plugin::app::lifecycle::plugin_is_autostart,
            plugin::app::lifecycle::plugin_set_autostart,
            plugin::app::lifecycle::plugin_is_running,
            plugin::app::lifecycle::plugin_is_activated,
            plugin::commands::storage::plugin_storage_get,
            plugin::commands::storage::plugin_storage_set,
            plugin::commands::storage::plugin_storage_delete,
            // `plugin_terminal_send_input` 已注销：终端输入改走插件
            // 命令通道 `session.input`（宿主不再替插件导流输入）
            plugin::commands::invoke::plugin_invoke,
            plugin::commands::auth::plugin_fs_auth_respond,
            plugin::commands::auth::plugin_network_auth_respond,
            plugin::commands::auth::plugin_network_auth_batch_respond,
            plugin::commands::auth::plugin_auth_overview,
            plugin::commands::auth::plugin_auth_set_strategy,
            plugin::commands::auth::plugin_auth_revoke,
            plugin::commands::auth::plugin_auth_remove_record,
            // Server（启停 / 重启 / 自启动命令已退役：服务由应用引用记账驱动，
            // 命令面不得创建无属主服务；保留只读与纯配置）
            commands::get_server_status,
            commands::get_server_metrics,
            commands::get_server_network_config,
            commands::update_server_port,
            commands::update_server_network_config,
            commands::get_link_crypto_capabilities,
            commands::get_link_crypto_app_policies,
            commands::get_app_link_crypto_policy,
            commands::set_app_link_crypto_policy,
            commands::get_link_crypto_fingerprint,
            commands::reset_server_network_config,
            // 应用界面租约：外壳挂载 / 卸载应用整包时驱动
            // net.transport 的 acquire / release
            commands::plugin_surface_open,
            commands::plugin_surface_close,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    // 使用 .build() + .run() 替代 .run()，以接入 Tauri RunEvent 循环。
    //
    // 退出分两段（2026-11-05 用户裁决）：
    // 1. 优雅关闭：shutdown 协调器在 async runtime 跑 hooks（不阻塞主线程），
    //    期间 `api.prevent_exit()` 拦住默认退出；
    // 2. 强制关闭：hooks 超时 / 主线程卡死时，协调器 watchdog 直接结束进程。
    app.run(move |app_handle, event| match event {
        tauri::RunEvent::ExitRequested { api, .. } => {
            if system::shutdown::should_allow_exit() {
                tracing::info!("WasmNest Desktop exit allowed (graceful shutdown completed)");
            } else {
                // 主线程不跑 block_on：hooks 在 async runtime 上执行，避免 Tokio
                // 繁忙时 main-thread block_on 死锁；完成后再请求一次退出。
                api.prevent_exit();
                tracing::info!("WasmNest Desktop exit requested; waiting for graceful shutdown");
                system::shutdown::begin_graceful_shutdown(app_handle, system::shutdown::ShutdownFeedback::HideWindow);
            }
        }
        tauri::RunEvent::Exit { .. } => {
            tracing::info!("WasmNest Desktop exited");
        }
        _ => {}
    });
}

/// 后台宿主装配的输入（`setup` 里已就位、且必须早于 `PluginHost::new` 的全部依赖）
struct HostAssembly {
    app_handle: tauri::AppHandle,
    db: Arc<std::sync::Mutex<Database>>,
    plugins_dir: std::path::PathBuf,
    user_plugins_dir: std::path::PathBuf,

    first_party_dirs: Vec<(&'static str, Vec<wasm_core::security::fs_auth::TrustedDir>)>,
    service_registry: Arc<wasmnest_base::service::ServiceRegistry>,
    mdns_advertiser: Arc<tokio::sync::RwLock<wasmnest_discovery_engine::advertiser::MdnsAdvertiser>>,
    resource_dir: Arc<std::path::PathBuf>,
    system_info: Arc<system::info::SystemInfo>,
    host_ready: Arc<super::host_ready::HostReady>,
}

/// 装配 PluginHost 并托管全部依赖它的状态（后台线程；不阻塞 webview 首屏）
///
/// 两段式：`PluginHost::scan` 只读清单（不编译 wasm）→ 托管状态 → 角色驱动层
/// （L1/L2）按需编译并激活 → `host_ready` 放行。业务应用（L3）不在启动期编译，
/// 首次打开时由 `activate_plugin` 内的按需加载补齐。
///
/// 命令面签名不变（`State<'_, Arc<PluginHost>>` 等），装配完成前的前端调用由
/// `host_ready` 门挡住。
///
/// 无论成败都 `mark_settled`：失败时前端继续走后续命令，由命令本身把真实错误报出来。
fn assemble_plugin_host(assembly: HostAssembly) {
    let HostAssembly {
        app_handle,
        db,
        plugins_dir,
        user_plugins_dir,

        first_party_dirs,
        service_registry,
        mdns_advertiser,
        resource_dir,
        system_info,
        host_ready,
    } = assembly;

    let started = std::time::Instant::now();
    let app_handle_arc = Arc::new(app_handle.clone());

    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        tauri::async_runtime::block_on(async {
            // **必须在 PluginHost::new 之前**：wasm-core 会按系统分区 `activation_state`
            // 跑 `auto_activate_from_persisted_state`，把上次运行过的业务应用复活。
            // 桌面「打开」是会话级动作（persist=false），boot 启动唯一来源是
            // `plugin.autostart.{id}`（见 plugin/app/lifecycle.rs 模块头契约）；清掉历史
            // 快照后，升级前留下的「没打开却运行中」状态也不会再出现。
            let plugin_storage = std::sync::Arc::new(wasm_core::storage::PluginStorage::from_ports(
                std::sync::Arc::new(wasmnest_host_sqlite::SqliteKvRepository::new(db.clone())),
                std::sync::Arc::new(wasmnest_host_sqlite::SqliteAuthLedger::new(db.clone())),
            ));
            plugin::app::lifecycle::clear_persisted_activation_snapshot(&plugin_storage).await?;

            // 宿主持久化装配面（T09）：核心不再持主库连接；KV / 账本 / 设置项 /
            // 密钥 / 私有库工厂都绑定同一份主库与同一把锁。
            let storage_parts = wasm_core::host_api::context::HostStorageParts {
                storage: plugin_storage,
                settings: std::sync::Arc::new(wasmnest_host_sqlite::SqliteSettingsStore::new(db.clone())),
                secrets: std::sync::Arc::new(wasmnest_host_sqlite::SqliteSecretsStore::new(db.clone())),
                plugin_db_factory: std::sync::Arc::new(wasmnest_host_sqlite::SqlitePluginDbFactory::new()),
                plugin_db_root: Some(user_plugins_dir.clone()),
                events: Some(std::sync::Arc::new(
                    crate::plugin::host::host_adapters::AppEventSink::new(app_handle_arc.clone()),
                )),
                prompts: Some(std::sync::Arc::new(
                    crate::plugin::host::host_adapters::AppPromptSink::new(app_handle_arc.clone()),
                )),
                paths: std::sync::Arc::new(crate::plugin::host::host_adapters::AppHostPaths::new(
                    app_handle_arc.clone(),
                )),
            };

            // PluginHost::scan 只扫描清单（两段式启动第一段）：不编译任何 wasm，
            // 清单因此能立刻交给壳；服务层在下方 `warm_up_role_driven` 拉起，
            // 业务应用首次打开时才按需编译（避免把用户不打开的应用全部现编）。
            // 返回 Arc<Self>（属主失败回报端口需要宿主弱引用）
            let plugin_host = wasm_core::PluginHost::scan(
                storage_parts,
                &plugins_dir,
                &user_plugins_dir,
                wasm_core::HostAssemblyParts {
                    first_party_dirs,
                    // 桌面 ABI 规格（端事实由宿主注入：wasm-core 零端 ABI 知识，
                    // 版本上限 + abi-form 要求来自桌面 SDK 组装后的契约）
                    abi: wasm_core::runtime::AbiPolicy {
                        form: Some(wasm_core::runtime::FORM_COMPONENT),
                    },
                    // 桌面端事实（平台标识 / 入站服务器端口；单形态收口后从 wasm-core
                    // 迁出的端差异实现——file-transfer 在激活期经 platform() 探测端值）
                    host_facts: std::sync::Arc::new(crate::plugin::host::host_facts::DesktopHostFacts),
                    // 桌面平台选择器（host-platform.pick-* 的桌面对话框实现；同样从
                    // 内核迁出的端差异——移动侧是 SAF 端口，经 EnginePortsPlatformPicker
                    // 在 `new_with_ports` 装配）
                    platform_picker: Some(std::sync::Arc::new(
                        crate::plugin::host::platform_picker::DesktopPlatformPicker::new((*app_handle_arc).clone()),
                    )),
                    // 应用作用域服务注册表：new 内基础服务 / 内部业务激活期即可 acquire
                    service_registry: Some(service_registry.clone()),
                },
            )
            .await;

            // 插件安装包读取/展开端口：zip 格式安全（路径穿越 / 符号链接 / 条目与
            // 体积上限 / 损坏包）由能力仓共享适配 crate 承担，核心只消费窄结果；
            // 未注入时安装 / 预读入口按缺省 fail-visible 报错。
            plugin_host.set_archive_reader(std::sync::Arc::new(wasmnest_plugin_archive::ZipPluginArchive::new()));

            // 注入消息总线 dispatcher（两阶段初始化）
            plugin_host.init_message_bus().await;

            // 终端同步事件通道已随 websocket 业务下沉删除（插件事件改 bus+emit，
            // 宿主不再持有 HostSyncEvent / broadcast-sync 广播面）

            // ==================== guest 事件派发器注入 ====================
            // `events` 导出的调用契约是端专属事实（桌面 on-message / on-process-done），
            // 机制留 wasm-core、契约面由本宿主用自有绑定实现——与 peer_ctx_provider /
            // domain_ports 同范式（`&self` + RwLock，宿主只拿到不可变 Arc）。
            // 装配期注入即可（晚绑定共享槽）：`PluginHost::new` 扫描期已实例化的插件
            // 在派发时实时读取本槽位，注入对它同样生效；漏注入则事件派发
            // fail-visible 报错（不是静默丢消息）。
            plugin_host
                .wasm_runtime()
                .set_guest_events(std::sync::Arc::new(crate::plugin::guest_events::DesktopGuestEvents));

            // ==================== 宿主进程 / WebView 指标段（`process`） ====================
            //
            // 与 `plugins` 段**分开**：`plugins` 是 wasm 线性内存（且只在 limiter 批准增长
            // 时记账），而「整个 wasmnest（宿主 + WebKitGTK 子进程）占多少」是 OS 账。
            // 归属只按**本进程的后代**算——同机上另一个 Tauri 应用有它自己的进程树，
            // 永远进不了本树（判据与单测见 system/process_metrics.rs）。
            // 注册在这里（装配期）而非内核：进程事实属宿主机，内核不认识「宿主进程」。
            plugin_host.wasm_runtime().monitor().register_source(
                "process",
                Box::new(crate::system::process_metrics::ProcessMetricsSource::new()),
            );

            // ==================== 注册到 AppContext 全局容器 ====================

            let _ctx = system::app_context::AppContextBuilder::new()
                .db(db.clone())
                .plugin_host(plugin_host.clone())
                .mdns_advertiser(mdns_advertiser.clone())
                .app_handle(Some(app_handle_arc.clone()))
                .resource_dir(resource_dir.clone())
                .system_info(system_info.clone())
                .build_and_init();

            // 注册到 Tauri State（前端 invoke 可用）；db / mdns_advertiser 已在
            // `PluginHost::scan` 之前托管（激活期服务启动需要）
            app_handle.manage(plugin_host.clone());
            // 宿主侧插件生命周期编排层（2026-10-17 lifecycle-sync）：壳动作经它驱动
            // 真实启停/审批/卸载 + enabled/autostart 偏好持久化；boot 装配在其后跑
            // `apply_autostart`（业务应用按 `plugin.autostart.{id}` 补激活；系统服务
            // 被用户显式关闭自启时停用本会话实例）。历史「上次运行快照」已在上方创建
            // `PluginHost` 之前清空，故这里是业务应用唯一的 boot 启动源（用户
            // 2026-10-20 裁决）。
            let lifecycle = Arc::new(plugin::app::lifecycle::PluginLifecycleManager::new(plugin_host.clone()));
            app_handle.manage(lifecycle.clone());
            // 两段式启动第二段：先编译并激活角色驱动层（L1 基础服务 → L2 内部业务），
            // 认证 / 网关面必须先于业务应用就绪；业务应用（L3）清单已可见，首次打开时
            // 由 `activate_plugin` 内的按需加载补齐，不再阻塞首屏。
            plugin_host.warm_up_role_driven().await;
            // 卸载是**完全卸载**（删安装目录 + 按 keepData 处理数据），没有持久
            // 「已卸载」状态需要重放：目录不存在的应用 boot 扫描自然装不进列表；
            // 随包内置应用资源目录只读时卸载会失败（fail-visible，不静默复活）。
            lifecycle.apply_autostart().await;
            app_handle.manage(plugin_host.wasm_runtime().fs_auth().clone());
            // 网络出站授权应答通道：与 fs 应答同一形态——前端弹窗经
            // 宿主面凭证代答，故应答器必须是进程级单例（与事件广播的询问一一对应）
            app_handle.manage(plugin_host.wasm_host_ctx().net_auth().clone());
            // peer-net 节点的启动不再需要 boot 对账：节点由插件在自己的 activate 里
            // 调 `host-peer.start-node` 经服务租约请求，宿主只按插件 id 记账；那条
            // 按硬编码产品 id 的 boot 对账连同它的产品耦合一起退役
            // ==================== 开发模式：启动插件文件监听 ====================
            // 仅 debug 构建启用，监听插件产物变化触发热重载
            // notify 回调在非 Tokio 线程中运行，必须通过 Handle::spawn 而非 tokio::spawn
            #[cfg(debug_assertions)]
            {
                let runtime_handle = tokio::runtime::Handle::current();
                let _dev_watcher = crate::plugin::app::dev_watcher::PluginDevWatcher::start(
                    plugins_dir.to_path_buf(),
                    runtime_handle,
                    // 监听实现住宿主：bootstrap 注入 PluginHost 弱引用（plugin_host
                    // 在此处已创建，见上），宿主释放后事件自动跳过
                    Arc::downgrade(&plugin_host),
                );
                // dev_watcher 需要 hold 住生命周期，存入 AppContext 或 leak
                // 使用 Box::leak 使 watcher 生命周期与进程一致（开发模式可接受）
                Box::leak(Box::new(_dev_watcher));
                tracing::info!("Plugin dev watcher enabled (debug build)");
            }

            // 注册核心模块的生命周期钩子（Shutdown/WindowClose）——必须晚于 AppContext
            // 初始化：钩子体直接取 `AppContext::global()`，装配前注册会在装配期退出时 panic。
            system::lifecycle::register_core_lifecycle_hooks();
            system::lifecycle::register_window_close_hooks();
            // 浏览器 sidecar 回收钩子由插件域自注册（system 不反向依赖 plugin）
            plugin::domains::browser::register_shutdown_hook();
            register_main_window_close_guard(&app_handle);

            // 触发 Startup 钩子
            system::lifecycle::lifecycle_registry().run_startup_hooks().await;

            Ok::<(), crate::AppError>(())
        })
    }));

    match outcome {
        Ok(Ok(())) => tracing::info!(
            "WasmNest Desktop host assembly completed (宿主装配耗时: {}ms)",
            started.elapsed().as_millis()
        ),
        Ok(Err(error)) => tracing::error!(error = %error, "WasmNest Desktop host assembly failed"),
        // panic 也必须发信号：否则前端永久停在开屏（改造前 panic 直接崩在 setup，改造后
        // 是「静默卡死」——比崩掉更难排查）
        Err(_) => tracing::error!("WasmNest Desktop host assembly panicked"),
    }
    host_ready.mark_settled();

    // 装配结束广播（成功 / 失败都发）：`host_ready` 门是**一次性**等待点，门放行后
    // 前端拉清单若仍失败（超时放行 / 旧宿主 / 装配失败后恢复），没有本条事件就只能
    // 靠用户动作（安装 / 停用某个应用）触发壳刷新——2026-12-07 Windows 实测症状即
    //「安装后主屏一个应用都不显示，再装一个应用后随包应用全部冒出来」。壳收到本事件
    // 且清单为空时补一次拉取，最长装配路径也能自愈。
    if let Err(error) = app_handle.emit(super::host_ready::HOST_ASSEMBLY_SETTLED_EVENT, ()) {
        tracing::warn!(
            error = %error,
            event = super::host_ready::HOST_ASSEMBLY_SETTLED_EVENT,
            "装配结束事件广播失败：前端将退回「门超时 + 重试」路径"
        );
    }
}

/// 主窗口关闭守卫（装配完成后注册；装配期关窗不需要守卫——此时还没有运行中会话）
fn register_main_window_close_guard(app_handle: &tauri::AppHandle) {
    let Some(window) = app_handle.get_webview_window("main") else {
        tracing::warn!("main window not found; close guard not registered");
        return;
    };
    let close_app_handle = app_handle.clone();
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            // 始终先阻止默认关闭，避免 block_on 死锁
            // 在同步回调中使用 block_on 会在 Tokio 运行时繁忙时死锁，
            // 因此改为先阻止关闭，再 spawn 异步任务检查钩子
            api.prevent_close();

            let ah = close_app_handle.clone();
            tauri::async_runtime::spawn(async move {
                let should_close = system::lifecycle::lifecycle_registry().run_window_close_hooks().await;

                if should_close {
                    // 主窗口关闭 = 退出整个应用。先走有界优雅关闭：
                    // hooks 完成后再 app.exit(0)，超时由 shutdown 协调器 watchdog
                    // 强制结束进程（2026-11-05 用户裁决：先优雅，实在不行再强制）。
                    // 隐式关窗没有前端进度面，先隐藏窗口给出即时反馈。
                    system::shutdown::begin_graceful_shutdown(&ah, system::shutdown::ShutdownFeedback::HideWindow);
                } else {
                    // 有运行中会话，通知前端弹窗确认。payload = 插件登记域视图
                    // 数组原样透传（`session-list {filter:"running"}`）——「哪些状态
                    // 算运行中需要确认」的判据在插件会话域（`ops::needs_close_confirmation`，
                    // 2026-09-25 下沉），宿主零字段读取只取 `sessions` 数组做 emit；
                    // **失败回退空列表**——关闭路径不能被插件异步调用阻塞
                    // （2026-09-23 用户定案）
                    let ctx = system::app_context::AppContext::global();
                    let host_ctx = ctx.plugin_host().wasm_host_ctx();
                    let running = match crate::utils::session_gateway::running_views(host_ctx).await {
                        Ok(reply) => reply.get("sessions").and_then(|s| s.as_array()).cloned().unwrap_or_else(|| {
                            tracing::warn!(error = %reply, "window close payload: reply missing sessions array, fallback to empty list");
                            Vec::new()
                        }),
                        Err(e) => {
                            tracing::warn!(
                                error = %e,
                                "window close payload: plugin running list unavailable, fallback to empty list"
                            );
                            Vec::new()
                        }
                    };

                    tracing::info!(
                        count = running.len(),
                        "Window close requested with {} running session(s), emitting to frontend",
                        running.len()
                    );

                    if let Err(e) = ah.emit(system::constants::WINDOW_CLOSE_REQUESTED, &running) {
                        tracing::error!(error = %e, "Failed to emit window-close-requested");
                    }
                }
            });
        }
    });
}
