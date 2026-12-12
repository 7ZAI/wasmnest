//! 桌面宿主 Tauri 命令层：系统 / 设置 / 终端背景 / 窗口 / 插件 / 服务租约等域
//!
//! 2026-09-22 由 `commands/` 目录多文件合并为单一文件（session / pty_input /
//! system / opener / settings / devices / dev_logs / plugin / server 九域）。
//! 域之间用 `// ====================` 分隔注释分组，与 lib.rs `generate_handler!`
//! 的注册顺序解耦——按域就近维护即可。

use crate::db::Database;
use crate::server::supervisor::ServerSupervisor;
use crate::system::config::{AppConfig, NetworkConfig};
use crate::system::constants::{TERMINAL_BG_EXTENSIONS, TERMINAL_BG_FILE_PREFIX, TERMINAL_BG_MAX_BYTES};
use crate::Result;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tauri::{Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tracing_subscriber::filter::EnvFilter;
use wasmnest_base::metrics::ServerMetrics;
use wasmnest_base::status::ServerStatusInfo;
// 链路加密宿主域（T06 自 server-core 迁出）：本文件按 `link_crypto::<类型>` 取用，
// 故在此给 crate 起别名——迁移前是 `use wasmnest_server_core::link_crypto;` 的模块路径。
use wasmnest_server_link_crypto as link_crypto;
use wasmnest_wasm_core::manager::host::PluginHost;

use crate::plugin::require_host_frontend;

// ==================== 会话命令面（已整体注销） ====================

// 宿主**不再有「会话」命令面**。注销的五个命令：`list_sessions` /
// `get_session` / `resize_session` / `write_to_session` / `send_special_key`
// （连同插件前端的终端输入通道 `plugin_terminal_send_input`）。
//
// 为什么能整族删：会话真源在 `com.wasmnest.bedcode` 插件，
// 这五条当时就已经只是「宿主命令名 → 窄转发层 → 插件互调 api」的薄壳；插件前端
// 改走自家命令通道后壳里再无消费者（原壳前端会话 store 与命令封装已删除）。
//
// 宿主侧后续仅剩的两处会话入口也已收口：事件面的宿主回查兜底已删除（载荷必须
// 自携带），内核 `src/session/` 实现目录已整体移除——宿主不再持有任何会话实现。
//
// 消费方改指（迁移不放宽门禁）：
// - 列表 / 单查：插件命令 `session.list` / `session.get`（登记域视图）
// - 尺寸裁决：插件命令 `session.action.resize`
// - 键盘输入 / 特殊键：插件命令 `session.input`（`specialKey` 直写）
// 上述四条命令与插件互调 api 共享同一实现，身份令牌 + 激活门由 `plugin_invoke`
// 通道保证。
//
// 关窗守卫的 `RunningSessionInfo`（弹窗 payload）2026-09-25 迁至 `lib.rs` 守卫域
// （它不是命令，命令面不再持有任何会话类型）。

// ==================== 共享系统命令 ====================

// ==================== 设置命令 ====================

/// 获取应用设置
#[tauri::command]
pub async fn get_app_settings(app_handle: tauri::AppHandle) -> crate::Result<crate::system::config::AppConfig> {
    let config_path = app_handle
        .path()
        .app_data_dir()
        .map(|p| p.join("config.properties"))
        .map_err(|e: tauri::Error| crate::AppError::Config(e.to_string()))?;

    crate::system::config::AppConfig::load(&config_path).map_err(|e| crate::AppError::Config(e.to_string()))
}

/// 保存应用设置
#[tauri::command]
pub async fn save_app_settings(
    webview: tauri::Webview,
    app_handle: tauri::AppHandle,
    settings: crate::system::config::AppConfig,
    credential: String,
    plugin_host: State<'_, Arc<PluginHost>>,
) -> crate::Result<()> {
    require_host_frontend(
        plugin_host.inner().as_ref(),
        webview.label(),
        &credential,
        "save_app_settings",
    )?;
    let config_path = app_handle
        .path()
        .app_data_dir()
        .map(|p| p.join("config.properties"))
        .map_err(|e: tauri::Error| crate::AppError::Config(e.to_string()))?;

    // 同步 PowerManager 开关状态
    crate::system::power::power_manager().set_enabled(settings.network.prevent_sleep);

    settings.save(&config_path)?;

    // 深浅色改完立刻生效：窗口主题既驱动开屏首帧的 prefers-color-scheme，也决定
    // 下次启动的第一帧。切回 system 时必须在这一步把窗口主题复位（None），否则
    // matchMedia 仍报被强制的主题，前端 isSystemDark 会跟着错——见 system::appearance 头注。
    if let Some(window) = app_handle.get_webview_window("main") {
        crate::system::appearance::apply_window_appearance(&window, &settings.ui.theme);
    }

    tracing::info!("App settings saved to {:?}", config_path);
    Ok(())
}

/// 保存日志配置（设置页「日志设置」区）
///
/// 只替换现有配置的 log 段并持久化（避免前端整表保存时丢 log 字段）；
/// 除 file_level 热调外的项（format/rotation/max_files/capacity_bytes）重启后生效。
#[tauri::command]
pub async fn save_log_settings(
    webview: tauri::Webview,
    app_handle: tauri::AppHandle,
    log: crate::system::config::LogConfig,
    credential: String,
    plugin_host: State<'_, Arc<PluginHost>>,
) -> Result<()> {
    require_host_frontend(
        plugin_host.inner().as_ref(),
        webview.label(),
        &credential,
        "save_log_settings",
    )?;
    let config_path = app_handle
        .path()
        .app_data_dir()
        .map(|p| p.join("config.properties"))
        .map_err(|e: tauri::Error| crate::AppError::Config(e.to_string()))?;
    let mut config =
        crate::system::config::AppConfig::load(&config_path).map_err(|e| crate::AppError::Config(e.to_string()))?;
    config.log = log;
    config.save(&config_path)?;
    tracing::info!("Log settings saved to {:?}", config_path);
    Ok(())
}

/// 运行时热调日志文件级别（不落盘；重启后回落到持久化 `log.file_level`）
///
/// 仅允许标准五级之一；非法值返回配置错误。
#[tauri::command]
pub fn set_log_level(
    webview: tauri::Webview,
    level: String,
    credential: String,
    plugin_host: State<'_, Arc<PluginHost>>,
) -> Result<()> {
    require_host_frontend(
        plugin_host.inner().as_ref(),
        webview.label(),
        &credential,
        "set_log_level",
    )?;
    match level.as_str() {
        "trace" | "debug" | "info" | "warn" | "error" => {}
        other => {
            return Err(crate::AppError::Config(format!(
                "invalid log level '{other}' (expected trace/debug/info/warn/error)"
            )));
        }
    }
    let setup = crate::system::logging::global_setup()
        .ok_or_else(|| crate::AppError::Config("logging not initialized yet".to_string()))?;
    setup
        .file_level_reload
        .reload(EnvFilter::new(&level))
        .map_err(|e| crate::AppError::Config(format!("log level reload failed: {e}")))?;
    tracing::info!("Log file level hot-reloaded to {level} (restart falls back to config)");
    Ok(())
}

// ==================== 终端背景图 ====================

/// 设置终端背景图片（原生对话框取图；前端不传路径）
///
/// issue #44（2026-11-19）：本命令原先接受前端传入的任意绝对路径，只校验扩展名
/// 与大小就 `std::fs::copy` 进 `app_data_dir` —— 任一应用前端可在不声明 `fs:read`、
/// 不触发 fs 授权弹窗的前提下搬运本机图片（asset 协议放行后即可渲染）。
/// 现改为与 `pick_custom_wallpaper` 同款：源路径由**宿主侧原生对话框**产生，
/// IPC 面上不存在「任意路径」参数。
///
/// 语义：选中 → 复制为 `terminal_bg.<ext>` 并返回文件名；取消 → `Ok(None)`
/// （保留现有背景）。移除背景走 [`clear_terminal_bg_image`]。
#[tauri::command]
pub async fn set_terminal_bg_image(app_handle: tauri::AppHandle) -> Result<Option<String>> {
    let Some(source) = pick_terminal_bg_file(&app_handle).await? else {
        return Ok(None);
    };
    let data_dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e: tauri::Error| crate::AppError::Config(e.to_string()))?;

    let source_str = source
        .to_str()
        .ok_or_else(|| crate::AppError::InvalidInput("背景图片路径不是有效 UTF-8".to_string()))?;
    // 校验对话框结果（扩展名 / 存在性 / 大小）；路径来源已可信，校验保留作防御
    let (src, ext) = validate_terminal_bg_source(source_str)?;

    // 清理已有背景图片（每次选择扩展名可能不同，避免残留旧文件）
    remove_terminal_bg_files(&data_dir)?;

    let file_name = format!("{TERMINAL_BG_FILE_PREFIX}.{ext}");
    let dest = data_dir.join(&file_name);
    std::fs::copy(src, &dest)
        .map_err(|e| crate::AppError::Config(format!("复制背景图片 {source_str} 到 {} 失败: {e}", dest.display())))?;

    tracing::info!("终端背景图片已更新: {}", dest.display());
    Ok(Some(file_name))
}

/// 移除终端背景图片（前端只能清自己的背景槽位，不传路径）
#[tauri::command]
pub fn clear_terminal_bg_image(app_handle: tauri::AppHandle) -> Result<()> {
    let data_dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e: tauri::Error| crate::AppError::Config(e.to_string()))?;
    remove_terminal_bg_files(&data_dir)?;
    tracing::info!("终端背景图片已清理");
    Ok(())
}

/// 原生取图对话框（Rust 侧发起：前端不持有 fs 权限，也不传任意路径给命令）
async fn pick_terminal_bg_file(app_handle: &tauri::AppHandle) -> Result<Option<PathBuf>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app_handle
        .dialog()
        .file()
        .add_filter("Images", TERMINAL_BG_EXTENSIONS)
        .pick_file(move |selection| {
            if tx.send(selection).is_err() {
                tracing::debug!("set_terminal_bg_image: receiver dropped before dialog completed");
            }
        });
    match rx.await {
        Ok(Some(file_path)) => file_path
            .into_path()
            .map(Some)
            .map_err(|e| crate::AppError::InvalidInput(format!("背景图片路径转换失败: {e}"))),
        // 用户取消（与失败可区分：None，不回错误）
        Ok(None) => Ok(None),
        Err(e) => Err(crate::AppError::Internal(format!(
            "set_terminal_bg_image: dialog channel closed: {e}"
        ))),
    }
}

/// 删除 `app_data_dir` 下所有 `terminal_bg.<白名单扩展名>` 文件。
///
/// 只认自己的文件名前缀 + 白名单扩展名，目录里其他内容不动；目录不存在视为已清理。
fn remove_terminal_bg_files(data_dir: &Path) -> Result<()> {
    if !data_dir.exists() {
        return Ok(());
    }
    let entries = std::fs::read_dir(data_dir)
        .map_err(|e| crate::AppError::Config(format!("读取应用数据目录失败 {}: {e}", data_dir.display())))?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if let Some(ext) = name.strip_prefix(&format!("{TERMINAL_BG_FILE_PREFIX}.")) {
            if TERMINAL_BG_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()) {
                if let Err(e) = std::fs::remove_file(entry.path()) {
                    tracing::warn!("删除旧终端背景图片失败 {}: {e}", entry.path().display());
                }
            }
        }
    }
    Ok(())
}

/// 校验终端背景图片来源路径（纯函数，可单测）
///
/// 约束：绝对路径（相对路径可越界复制到应用数据目录）、扩展名在白名单内、
/// 文件存在且大小不超过上限。返回 `(源路径, 小写扩展名)`。
fn validate_terminal_bg_source(source: &str) -> Result<(std::path::PathBuf, String)> {
    // 绝对路径校验，防止相对路径穿越
    let src = std::path::Path::new(source);
    if !src.is_absolute() {
        return Err(crate::AppError::InvalidInput(format!(
            "背景图片必须是绝对路径: {source}"
        )));
    }

    // 校验扩展名，防止复制任意文件
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .ok_or_else(|| crate::AppError::InvalidInput(format!("文件缺少扩展名，无法识别图片格式: {source}")))?;
    if !TERMINAL_BG_EXTENSIONS.contains(&ext.as_str()) {
        return Err(crate::AppError::InvalidInput(format!("不支持的图片格式: {ext}")));
    }

    // 限制文件大小，避免超大图片占用过多存储
    let metadata =
        std::fs::metadata(src).map_err(|e| crate::AppError::Config(format!("读取图片文件信息失败 {source}: {e}")))?;
    if metadata.len() > TERMINAL_BG_MAX_BYTES {
        return Err(crate::AppError::InvalidInput(format!(
            "图片文件过大（{} 字节），上限 {} 字节",
            metadata.len(),
            TERMINAL_BG_MAX_BYTES
        )));
    }

    Ok((src.to_path_buf(), ext))
}

// ==================== 壳壁纸（自定义图片） ====================

/// 自定义壁纸在应用数据目录下的子目录（asset 协议 scope 已含 `$APPDATA/**/*`）
const WALLPAPER_DIR: &str = "wallpapers";
/// 自定义壁纸文件名前缀：清理只认自己写下的文件，不碰目录里的其他内容
const WALLPAPER_FILE_PREFIX: &str = "custom-";
/// 允许的图片格式（不含 svg：背景图不需要可外链资源的矢量格式）
const WALLPAPER_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp"];
/// 单文件上限：20 MB 足够 4K JPEG/PNG，再大只会拖慢 WebView 解码
const WALLPAPER_MAX_BYTES: u64 = 20 * 1024 * 1024;

/// 选择一张本地图片作为壳壁纸。
///
/// 用户取消 → `Ok(None)`；成功 → 复制到
/// `app_data/wallpapers/custom-<nanos>.<ext>` 并返回**文件名**（前端只存文件名，
/// 渲染时经 asset 协议拼 appDataDir；绝对路径不落偏好，避免迁移后失效）。
///
/// 复制而非引用源路径：源图被移动 / 删除后壁纸不应失效（与终端背景图同一判据）。
/// 选新图时清理旧的 custom-* 文件；清理失败只记日志，不回滚本次成功。
#[tauri::command]
pub async fn pick_custom_wallpaper(app_handle: tauri::AppHandle) -> Result<Option<String>> {
    let Some(source) = pick_wallpaper_file(&app_handle).await? else {
        return Ok(None);
    };
    let data_dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e: tauri::Error| crate::AppError::Config(e.to_string()))?;
    store_custom_wallpaper(&data_dir, &source).map(Some)
}

/// 清理自定义壁纸文件（「移除图片」与「恢复初始设置」共用）。
///
/// 只删 `custom-<数字>.<白名单扩展名>`，目录里其他文件不动；目录不存在视为已清理。
#[tauri::command]
pub fn clear_custom_wallpaper(app_handle: tauri::AppHandle) -> Result<()> {
    let data_dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e: tauri::Error| crate::AppError::Config(e.to_string()))?;
    let dir = data_dir.join(WALLPAPER_DIR);
    let removed = remove_custom_wallpapers(&dir, None)?;
    // 目录空了再回收（失败只可能是非空 / 已被删，均无需报错）
    if let Err(e) = std::fs::remove_dir(&dir) {
        if e.kind() != std::io::ErrorKind::NotFound {
            tracing::debug!("自定义壁纸目录未回收 {}: {e}", dir.display());
        }
    }
    tracing::info!("自定义壁纸文件已清理: {removed} 个");
    Ok(())
}

/// 原生取图对话框（Rust 侧发起：前端不持有 fs 权限，也不传任意路径给命令）
async fn pick_wallpaper_file(app_handle: &tauri::AppHandle) -> Result<Option<PathBuf>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app_handle
        .dialog()
        .file()
        .add_filter("Images", WALLPAPER_EXTENSIONS)
        .pick_file(move |selection| {
            if tx.send(selection).is_err() {
                tracing::debug!("pick_custom_wallpaper: receiver dropped before dialog completed");
            }
        });
    match rx.await {
        Ok(Some(file_path)) => file_path
            .into_path()
            .map(Some)
            .map_err(|e| crate::AppError::InvalidInput(format!("自定义壁纸路径转换失败: {e}"))),
        // 用户取消（与失败可区分：None，不回错误）
        Ok(None) => Ok(None),
        Err(e) => Err(crate::AppError::Internal(format!(
            "pick_custom_wallpaper: dialog channel closed: {e}"
        ))),
    }
}

/// 校验源图并复制到壁纸目录；返回新文件名。
fn store_custom_wallpaper(data_dir: &Path, source: &Path) -> Result<String> {
    let (src, ext) = validate_wallpaper_source(source)?;
    let dir = data_dir.join(WALLPAPER_DIR);
    std::fs::create_dir_all(&dir)
        .map_err(|e| crate::AppError::Config(format!("创建壁纸目录 {} 失败: {e}", dir.display())))?;

    // 纳秒时间戳做文件名：每次选择都换 URL，WebView 不会命中旧图缓存
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| crate::AppError::Internal(format!("系统时间异常: {e}")))?
        .as_nanos();
    let file_name = format!("{WALLPAPER_FILE_PREFIX}{stamp}.{ext}");
    let dest = dir.join(&file_name);
    std::fs::copy(&src, &dest)
        .map_err(|e| crate::AppError::Config(format!("复制壁纸 {} 到 {} 失败: {e}", src.display(), dest.display())))?;

    // 新图落盘后再清旧图：复制失败时原壁纸仍可用
    if let Err(e) = remove_custom_wallpapers(&dir, Some(&file_name)) {
        tracing::warn!("清理旧自定义壁纸失败: {e}");
    }
    tracing::info!("自定义壁纸已更新: {}", dest.display());
    Ok(file_name)
}

/// 校验壁纸来源（纯函数，可单测）：绝对路径、白名单扩展名、非空、大小上限。
fn validate_wallpaper_source(source: &Path) -> Result<(PathBuf, String)> {
    if !source.is_absolute() {
        return Err(wallpaper_invalid(format!("壁纸必须是绝对路径: {}", source.display())));
    }
    let ext = source
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .ok_or_else(|| wallpaper_invalid(format!("文件缺少扩展名，无法识别图片格式: {}", source.display())))?;
    if !WALLPAPER_EXTENSIONS.contains(&ext.as_str()) {
        return Err(wallpaper_invalid(format!("不支持的壁纸格式: {ext}")));
    }

    let metadata = std::fs::metadata(source)
        .map_err(|e| wallpaper_invalid(format!("读取壁纸文件信息失败 {}: {e}", source.display())))?;
    if !metadata.is_file() {
        return Err(wallpaper_invalid(format!("壁纸来源不是文件: {}", source.display())));
    }
    if metadata.len() == 0 {
        return Err(wallpaper_invalid(format!("壁纸文件为空: {}", source.display())));
    }
    if metadata.len() > WALLPAPER_MAX_BYTES {
        return Err(wallpaper_invalid(format!(
            "壁纸文件过大（{} 字节），上限 {} 字节",
            metadata.len(),
            WALLPAPER_MAX_BYTES
        )));
    }
    Ok((source.to_path_buf(), ext))
}

/// 统一用户面错误码：文案在 `errors.shell.wallpaper.invalid`，技术详情只进日志。
fn wallpaper_invalid(detail: impl Into<String>) -> crate::AppError {
    crate::AppError::user_facing_simple("shell.wallpaper.invalid", detail)
}

/// 删除壁纸目录下由本模块写下的文件；`keep` 为刚复制的新文件名（保留）。
/// 返回删除数量。读目录失败会向上抛（恢复初始设置必须 fail-visible）。
fn remove_custom_wallpapers(dir: &Path, keep: Option<&str>) -> Result<usize> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => {
            return Err(crate::AppError::Config(format!(
                "读取壁纸目录 {} 失败: {e}",
                dir.display()
            )))
        }
    };

    let mut removed = 0;
    for entry in entries {
        let entry = entry.map_err(|e| crate::AppError::Config(format!("遍历壁纸目录 {} 失败: {e}", dir.display())))?;
        let name = entry.file_name().to_string_lossy().to_string();
        if Some(name.as_str()) == keep || !is_custom_wallpaper_file(&name) {
            continue;
        }
        std::fs::remove_file(entry.path())
            .map_err(|e| crate::AppError::Config(format!("删除旧壁纸 {} 失败: {e}", entry.path().display())))?;
        removed += 1;
    }
    Ok(removed)
}

/// 是否是本模块写下的壁纸文件（`custom-<数字>.<白名单扩展名>`）。
fn is_custom_wallpaper_file(name: &str) -> bool {
    let Some(rest) = name.strip_prefix(WALLPAPER_FILE_PREFIX) else {
        return false;
    };
    let Some((stamp, ext)) = rest.rsplit_once('.') else {
        return false;
    };
    !stamp.is_empty()
        && stamp.bytes().all(|b| b.is_ascii_digit())
        && WALLPAPER_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
}

// ==================== 工具命令 ====================

/// 测试命令
#[tauri::command]
pub fn ping() -> String {
    "pong".to_string()
}

/// 获取应用版本
///
/// 取 Tauri 构建上下文里的应用版本（`tauri.conf.json` 的 `version`；发布构建经
/// `--config` 以 product 覆盖），与 updater 的 `current_version` 同源。不要改回
/// `env!("CARGO_PKG_VERSION")`：Cargo 包版本与发布版本是两条线，漂移时会出现
/// 「设置页显示 0.0.3、更新器却按 0.0.4 比较而误报已是最新」。
#[tauri::command]
pub fn get_app_version(app_handle: tauri::AppHandle) -> String {
    app_handle.package_info().version.to_string()
}

// ==================== 关窗命令 ====================

/// 用户确认退出（前端退出确认弹窗后调用）
///
/// **不能**再走 `window.close()`，也不能只销毁 main 窗口：
/// - 会话守卫在存活 PTY 存在时 `prevent_close()`（见
///   `system::lifecycle::register_window_close_hooks`），前端再次 close 只会重新
///   弹确认面——2026-11-05 用户缺陷「点仍然退出没效果 / 无法关闭应用」的根因；
/// - 只 `destroy()` main 时，独立终端窗口仍存活，进程不会退出。
///
/// 用户已明确确认，先启动**有界优雅关闭**（shutdown hooks）；hooks 完成后再
/// `app.exit(0)`，超时/主线程卡死由 shutdown 协调器 watchdog 强制结束进程
/// （先优雅、实在不行再强制，2026-11-05 用户裁决）。
///
/// 保留主窗口：前端退出确认面会展示「正在优雅关闭」进度，直到窗口随进程退出。
#[tauri::command]
pub fn confirm_window_close(
    webview: tauri::Webview,
    app_handle: tauri::AppHandle,
    credential: String,
    plugin_host: State<'_, Arc<PluginHost>>,
) -> Result<()> {
    require_host_frontend(
        plugin_host.inner().as_ref(),
        webview.label(),
        &credential,
        "confirm_window_close",
    )?;
    tracing::info!("User confirmed exit; starting graceful shutdown");
    crate::system::shutdown::begin_graceful_shutdown(
        &app_handle,
        crate::system::shutdown::ShutdownFeedback::KeepWindow,
    );
    Ok(())
}

// ==================== 打开 / 定位命令 ====================

// 宿主设置页的「打开日志目录」入口（外壳命令，不经插件权限链）。
//
// 平台定位实现本体在宿主系统模块 [`crate::system::opener`]——同一份实现也被
// 插件原语 `host-platform.reveal-in-dir` 使用（ABI v22）。原
// `plugin_reveal_in_dir` 命令 + `system:open` 权限 + 前端 `context.system`
// 插件 API 桥已随该原语化一并退役；宿主只保留这条设置页自用的薄命令。

/// 打开日志目录（设置页「打开日志目录」按钮；独立命令，无需插件权限）
///
/// 复用 `system::opener::reveal_in_dir` 的平台分发（Windows COM / macOS Finder /
/// Linux xdg-open）
#[tauri::command]
pub fn open_log_dir() -> Result<()> {
    let setup = crate::system::logging::global_setup()
        .ok_or_else(|| crate::AppError::Config("logging not initialized yet".to_string()))?;
    let dir = &setup.log_dir;
    if !dir.exists() {
        return Err(crate::AppError::NotFound(format!(
            "log directory not found: {}",
            dir.display()
        )));
    }
    crate::system::opener::reveal_in_dir(dir)
        .map_err(|e| crate::AppError::Internal(format!("open log directory '{}' failed: {e}", dir.display())))
}

/// 在系统默认浏览器中打开外部 URL（设置页「项目主页」入口）
///
/// **为什么需要这条命令**：`shell:allow-open` 权限已随「前端零资源访问」红线从
/// `capabilities/default.json` 撤除（前端不得直接调用 OS 级能力），能力发起权收归
/// Rust；闸门是 [`crate::system::opener::validate_external_url`] 的 http/https
/// scheme 白名单（fail-closed）。
///
/// 不用 `tauri-plugin-shell`（已随本次收口从桌面端移除）：它的 `Shell::open` 已废弃，
/// 且留着这个 crate 就等于给前端留了一条“加条 capability 就能开”的回头路。
/// 改用 `tauri-plugin-opener`——与移动端 `commands/android.rs::open_url_in_browser` 同一口径。
///
/// 不走插件权限链：这是宿主外壳入口，不是产品能力。
#[tauri::command]
pub fn open_external_url(app_handle: tauri::AppHandle, url: String) -> Result<()> {
    crate::system::opener::validate_external_url(&url)?;
    use tauri_plugin_opener::OpenerExt;
    app_handle
        .opener()
        .open_url(&url, None::<&str>)
        .map_err(|e| crate::AppError::Internal(format!("open external url '{url}' failed: {e}")))
}

// ==================== 更新命令（外壳命令，能力发起权收归 Rust） ====================

// 前端零资源访问红线：`updater:default` 权限（check / download / install /
// download-and-install）已从 capabilities 撤除，升级检查与安装的**发起权**收归 Rust。
// 前端只拿已验签的版本元数据与下载进度事件，拿不到 updater 句柄。
//
// 归属判断（宿主薄壳三问）：插件无法自建「替换宿主二进制」的能力（离宿主不能实现）
// → 归宿主；命令只做「检查 / 安装」两件事，不含版本比较策略、提示文案、更新时机等产品语义
// （产品语义零命中），业务呈现全在前端。

use tauri_plugin_updater::{Updater, UpdaterExt};

/// 更新检查单次请求超时：`latest.json` 是小文件，30s 足以覆盖慢代理。
const UPDATE_CHECK_TIMEOUT: Duration = Duration::from_secs(30);
/// 更新包下载超时：按整包耗时计，给慢网络留足余量。
const UPDATE_INSTALL_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// 更新检查尝试次数（1 次常规 + 1 次瞬时错误重试）。
const UPDATE_CHECK_ATTEMPTS: u32 = 2;
/// 瞬时错误重试间隔。
const UPDATE_RETRY_DELAY: Duration = Duration::from_millis(600);

/// 把错误源链拼成一行。
///
/// reqwest 的 `Display` 只有 `error sending request for url (...)`，真正的
/// connect / TLS / reset 原因在 `source()` 里；只记录顶层文案无法定位失败环节。
fn describe_error_chain(error: &dyn std::error::Error) -> String {
    let mut message = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        message.push_str(": ");
        message.push_str(&cause.to_string());
        source = cause.source();
    }
    message
}

/// 校验更新链路代理：只接受 http/https。
///
/// `download_proxy` 还会返回 `socks5://`（ALL_PROXY），但插件依赖的 reqwest 未启用
/// socks feature，显式传给 `Proxy::all` 会直接报 "unknown proxy scheme"；
/// 此时返回 None，保留 reqwest 的系统代理路径，不让更新检查因代理格式而硬失败。
fn update_proxy_url(raw: &str) -> Option<tauri::Url> {
    match tauri::Url::parse(raw) {
        Ok(url) if matches!(url.scheme(), "http" | "https") => Some(url),
        Ok(url) => {
            tracing::warn!(
                scheme = url.scheme(),
                "update proxy ignored: only http/https proxy is supported"
            );
            None
        }
        Err(error) => {
            tracing::warn!(%error, "update proxy ignored: invalid URL");
            None
        }
    }
}

/// 构造 updater：显式接入宿主统一下载代理（环境变量 > GNOME 系统代理）+ 请求超时。
fn build_updater(app_handle: &tauri::AppHandle, timeout: Duration) -> Result<Updater> {
    let mut builder = app_handle.updater_builder().timeout(timeout);
    if let Some(proxy) = crate::download_proxy::resolve().and_then(|raw| update_proxy_url(&raw)) {
        tracing::debug!(
            host = proxy.host_str().unwrap_or("?"),
            port = proxy.port_or_known_default(),
            "update: using resolved proxy"
        );
        builder = builder.proxy(proxy);
    }
    builder
        .build()
        .map_err(|error| crate::AppError::Internal(format!("updater unavailable: {}", describe_error_chain(&error))))
}

/// 是否瞬时传输错误（可安全重试）：连接失败、发送/读取中断、超时、IO。
fn is_transient_update_error(error: &tauri_plugin_updater::Error) -> bool {
    match error {
        tauri_plugin_updater::Error::Reqwest(error) => {
            error.is_timeout() || error.is_connect() || error.is_request() || error.is_body()
        }
        tauri_plugin_updater::Error::Io(_) => true,
        _ => false,
    }
}

/// 带一次瞬时错误重试的更新检查。
async fn check_update(updater: &Updater) -> tauri_plugin_updater::Result<Option<tauri_plugin_updater::Update>> {
    let mut attempt = 1;
    loop {
        match updater.check().await {
            Ok(result) => return Ok(result),
            Err(error) if attempt < UPDATE_CHECK_ATTEMPTS && is_transient_update_error(&error) => {
                tracing::warn!(
                    attempt,
                    error = %error,
                    "update check failed with a transient error; retrying"
                );
                tokio::time::sleep(UPDATE_RETRY_DELAY).await;
                attempt += 1;
            }
            Err(error) => return Err(error),
        }
    }
}

/// 升级检查结果（只含已验签元数据，不回传 updater 句柄）
#[derive(serde::Serialize, Clone)]
pub struct UpdateCheckResult {
    /// 是否存在新版本
    pub available: bool,
    /// 新版本号（`available=false` 时为 None）
    pub version: Option<String>,
    /// 发布日期（签名元数据原样透传）
    pub date: Option<String>,
}

/// 升级检查：Rust 侧发起 HTTPS 请求并用 minisign 公钥验签，只回传元数据
#[tauri::command]
pub async fn check_for_update(app_handle: tauri::AppHandle) -> Result<UpdateCheckResult> {
    let updater = build_updater(&app_handle, UPDATE_CHECK_TIMEOUT)?;
    let update = check_update(&updater)
        .await
        .map_err(|error| crate::AppError::Internal(format!("check_for_update: {}", describe_error_chain(&error))))?;

    Ok(match update {
        Some(update) => UpdateCheckResult {
            available: true,
            version: Some(update.version.clone()),
            date: update.date.map(|d| d.to_string()),
        },
        None => UpdateCheckResult {
            available: false,
            version: None,
            date: None,
        },
    })
}

/// 下载并安装更新；进度经 `app://update-progress` 事件回流前端
///
/// 返回 `true` = 已进入安装流程；`false` = 当前无可用更新（**不是错误**——
/// 前端据此保持既有状态，不弹失败，与迁移前 JS 侧 `if (!update) return` 的语义一致；
/// 不靠错误文案匹配做分支）。
///
/// 事件载荷：`{"downloaded": u64, "content_length": u64, "finished": bool}`
#[tauri::command]
pub async fn install_update(
    webview: tauri::Webview,
    app_handle: tauri::AppHandle,
    credential: String,
    plugin_host: State<'_, Arc<PluginHost>>,
) -> Result<bool> {
    require_host_frontend(
        plugin_host.inner().as_ref(),
        webview.label(),
        &credential,
        "install_update",
    )?;
    let updater = build_updater(&app_handle, UPDATE_INSTALL_TIMEOUT)?;

    let Some(update) = check_update(&updater).await.map_err(|error| {
        crate::AppError::Internal(format!(
            "install_update: check failed: {}",
            describe_error_chain(&error)
        ))
    })?
    else {
        return Ok(false);
    };

    let mut downloaded: u64 = 0;
    let app_handle_for_events = app_handle.clone();
    update
        .download_and_install(
            move |chunk_length, content_length| {
                downloaded += chunk_length as u64;
                let payload = UpdateProgressPayload {
                    downloaded,
                    content_length: content_length.unwrap_or(0),
                    finished: false,
                };
                let _ = app_handle_for_events.emit("app://update-progress", payload);
            },
            || {},
        )
        .await
        .map_err(|error| crate::AppError::Internal(format!("install_update: {}", describe_error_chain(&error))))?;

    // 安装已经完成（Windows 上安装动作已执行），末尾这条进度通知**失败不得终结命令**：
    // 返回 Err 会让前端 catch 置 failed 并跳过 relaunch()，用户卡在“已装未重启”的半更新状态。
    if let Err(e) = app_handle.emit(
        "app://update-progress",
        UpdateProgressPayload {
            downloaded: 0,
            content_length: 0,
            finished: true,
        },
    ) {
        tracing::warn!(error = %e, "update progress finished emit failed（安装已完成，仅进度通知丢失）");
    }
    Ok(true)
}

/// 升级下载进度事件载荷
#[derive(serde::Serialize, Clone)]
pub struct UpdateProgressPayload {
    /// 已下载字节
    pub downloaded: u64,
    /// 总字节（服务端未给 Content-Length 时为 0）
    pub content_length: u64,
    /// 是否下载完成（安装阶段）
    pub finished: bool,
}

// ==================== 开发者控制台日志转发 ====================

// 开发者前端控制台日志转发（仅 `tauri dev` 注册，release 不包含）。
//
// 前端在 dev 构建下将 `console.*` 输出经 IPC 批量转发到此命令，写进
// runtime.*.log（target=`frontend`），与 Rust 日志合并同一份文件——
// AI agent 排查前端问题时直接 grep 日志目录即可，无需独立 CLI。
//
// 前端实现见 `src/utils/frontendLogger.ts`（loglevel methodFactory 接管，dev 下先落
// DevTools 控制台再批量转发；旧 devConsoleRelay 覆盖方案已随 loglevel 迁移移除）。

/// 单条日志的最大字符数，超过部分截断（防止异常超长消息撑爆日志文件）
pub const MAX_MESSAGE_LEN: usize = 16 * 1024;

/// 前端 console 转发的单条日志记录
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrontendLogEntry {
    /// 日志级别：debug / info / warn / error（前端已归一化）
    pub level: String,
    /// 日志内容（前端多参数已拼接为单条字符串）
    pub message: String,
}

/// 将前端日志级别归一化为 tracing 级别；未知级别回退 debug
///
/// 回退 debug 而不是丢弃，保证信息不丢——dev 构建 runtime 日志 file_level
/// 强制 debug，trace 级不会落盘，故 console.log 也下沉到 debug 而非 trace。
pub fn normalized_level(level: &str) -> &'static str {
    match level {
        "info" => "info",
        "warn" => "warn",
        "error" => "error",
        // "log" / "debug" / 未知级别统一走 debug
        _ => "debug",
    }
}

/// 超长消息截断（按字符边界回溯，避免切在多字节 UTF-8 中间 panic）
pub fn truncate_message(message: &str) -> &str {
    if message.len() <= MAX_MESSAGE_LEN {
        return message;
    }
    let mut end = MAX_MESSAGE_LEN;
    while !message.is_char_boundary(end) {
        end -= 1;
    }
    &message[..end]
}

/// 接收前端批量转发的 console 日志并写入 tracing 落盘（runtime.*.log 与 frontend.*.log）
#[cfg(debug_assertions)]
#[tauri::command]
pub fn report_frontend_log(logs: Vec<FrontendLogEntry>) {
    for entry in logs {
        if entry.message.is_empty() {
            continue;
        }
        let message = truncate_message(&entry.message);
        match normalized_level(&entry.level) {
            "info" => tracing::info!(target: "frontend", "{message}"),
            "warn" => tracing::warn!(target: "frontend", "{message}"),
            "error" => tracing::error!(target: "frontend", "{message}"),
            _ => tracing::debug!(target: "frontend", "{message}"),
        }
    }
}

// ==================== 插件命令 ====================

// 插件系统 Tauri 命令 — 重新导出宿主 plugin::api_bridge 中的所有命令

pub use crate::plugin::api_bridge::*;

/// app 前端 env.invoke 白名单（审计/DX 面，非安全边界）
///
/// 真源语义：app 挂载环境的 `env.invoke` 只放行本表命令；安全边界仍在 Rust 命令门禁
/// （管理类命令的宿主面凭证门，见宿主 `plugin/api_bridge`）。来源 = 2026-10-24 全仓盘点
///（2026-10-24 全仓盘点）：auth-center / monitor 调 plugin_list_loaded，bedcode 调设置三命令；
/// 2026-11-03 增链路加密**只读**能力查询；2026-11-04 应用策略写入口改为 app 通道
/// 令牌门（`set_app_link_crypto_policy`），不在本白名单——白名单是无身份代理，
/// 写策略必须经 `AppMountEnv.appLinkCryptoSet` 的 own-token 通道。
pub const APP_FRONTEND_INVOKE_WHITELIST: &[&str] = &[
    "plugin_list_loaded",
    "get_app_settings",
    "update_server_port",
    "get_server_network_config",
    "get_link_crypto_capabilities",
    // 应用内「在系统浏览器中打开原文」的唯一通路：命令体先过 http/https
    // scheme 白名单（fail-closed），应用只传 URL，拿不到任何 opener 句柄。
    "open_external_url",
];

/// app 前端查询 env.invoke 白名单（前端代理启动时取用；公开只读面）
#[tauri::command]
pub fn plugin_frontend_invoke_whitelist() -> Vec<String> {
    APP_FRONTEND_INVOKE_WHITELIST.iter().map(|s| s.to_string()).collect()
}

// ==================== 服务器控制命令 ====================

// ==================== 应用界面服务租约 ====================

// 启停 / 重启 / 自启动命令已退役：它们能在没有任何应用
// 持有服务时把传输面拉起来，绕过引用记账（会让引用计数与监听态脱节）。
//
// 端点注册只写路由表，不启动监听器；传输面由**应用运行期**驱动：
// - 服务端型应用（manifest `backgroundTransport: true`）的内核在启动成功后建
//   运行期租约，停用由 `release_all_for` 回收——**界面挂载 / 卸载不参与**
//   （服务端属性跟应用启动走，不跟界面槽走）；
// - 其余应用仍由**界面打开**驱动：外壳挂载应用整包 → `plugin_surface_open`，
//   卸载 → `plugin_surface_close`。
// 这使 boot 期注册路由的基础设施应用（认证中心等）不会仅因注册就对外广播。

/// 该应用是否声明「运行期持有传输租约」（manifest `backgroundTransport`）
///
/// 未加载 / 已卸载的 id 返回 false（命令走界面租约路径 → 端点不存在时 no-op）。
async fn declares_background_transport(app_id: &str) -> bool {
    crate::system::app_context::AppContext::global()
        .plugin_host()
        .get_plugin(app_id)
        .await
        .map(|info| info.background_transport)
        .unwrap_or(false)
}

/// 应用界面打开：为该应用持有 `net.transport`（无传输端点的应用为 no-op）
///
/// 声明了 `backgroundTransport` 的应用租约跟运行期走，界面打开不再参与。
#[tauri::command]
pub async fn plugin_surface_open(
    webview: tauri::Webview,
    app_id: String,
    credential: String,
    plugin_host: State<'_, Arc<PluginHost>>,
) -> Result<()> {
    require_host_frontend(
        plugin_host.inner().as_ref(),
        webview.label(),
        &credential,
        "plugin_surface_open",
    )?;
    surface_open_lease(&app_id).await
}

/// 界面打开的租约内核（命令门之后的部分）
///
/// 抽出来是为了让「界面不决定传输面生死」这条语义可被集成测试直接验证：
/// `#[tauri::command]` 需要 `Webview` / `State`，进程外构造不出来。
pub async fn surface_open_lease(app_id: &str) -> Result<()> {
    if declares_background_transport(app_id).await {
        return Ok(());
    }
    let ctx = crate::system::app_context::AppContext::global();
    crate::plugin::services::acquire_for_surface(ctx.service_registry(), app_id, "plugin_surface_open")
        .await
        .map_err(crate::AppError::Internal)
}

/// 应用界面关闭：释放该应用的 `net.transport` 引用（未持有 = 幂等成功）
///
/// 声明了 `backgroundTransport` 的应用在界面卸载时仍处于运行期：**不得释放**
/// （否则又回到「挂载决定传输面生死」的旧病）；停用时的回收由 `release_all_for` 兜底。
#[tauri::command]
pub async fn plugin_surface_close(
    webview: tauri::Webview,
    app_id: String,
    credential: String,
    plugin_host: State<'_, Arc<PluginHost>>,
) -> Result<()> {
    require_host_frontend(
        plugin_host.inner().as_ref(),
        webview.label(),
        &credential,
        "plugin_surface_close",
    )?;
    surface_close_lease(&app_id).await
}

/// 界面关闭的租约内核（命令门之后的部分；同 [`surface_open_lease`] 的可测理由）
pub async fn surface_close_lease(app_id: &str) -> Result<()> {
    if declares_background_transport(app_id).await {
        tracing::debug!(
            plugin_id = %app_id,
            "surface close ignored: backgroundTransport lease follows app runtime"
        );
        return Ok(());
    }
    let ctx = crate::system::app_context::AppContext::global();
    crate::plugin::services::release_for_surface(ctx.service_registry(), app_id, "plugin_surface_close")
        .await
        .map_err(crate::AppError::Internal)
}

/// 获取服务器状态信息
#[tauri::command]
pub async fn get_server_status() -> Result<ServerStatusInfo> {
    let supervisor = ServerSupervisor::global();
    Ok(supervisor.get_status_info().await)
}

// ==================== 链路加密（按应用策略；宿主只执行与只读审计） ====================

/// 链路加密能力查询（宿主 → 应用前端，只读）
///
/// 应用在设置 `required` 前必须能确认本端支持按应用策略与对应密钥模型；
/// 旧宿主不返回本命令 / 缺字段 = 无此能力，应用必须显性提示，
/// 不得假定已加密（fail-visible，不静默降级）。
#[tauri::command]
pub fn get_link_crypto_capabilities() -> link_crypto::LinkCryptoCapabilities {
    link_crypto::capabilities()
}

/// 一条应用链路加密审计记录（宿主设置页只读）
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppLinkCryptoAudit {
    /// 属主插件 id
    pub owner: String,
    /// 应用当前策略（未设置 = `off`；有端点的未设置应用同样会出现在审计里）
    pub policy: link_crypto::EncryptionPolicy,
    /// 该应用当前注册中的端点数（HTTP + WS）
    pub endpoint_count: usize,
}

/// 应用链路加密状态（只读审计面：明文暴露面必须可见）
///
/// 策略真源在 `link_crypto::app_policy()`（由应用经 own-token 命令写入）；
/// 清单来自 HTTP / WS 注册表（只列**当前有端点**的应用——没有端点就没有暴露面，
/// 也不产生已卸载应用的幽灵行）。本命令**没有写入口**：宿主不决定应用的
/// 链路加密策略，只展示当前执行事实。
#[tauri::command]
pub fn get_link_crypto_app_policies() -> Vec<AppLinkCryptoAudit> {
    use std::collections::BTreeMap;

    // 端点注册面：**未设置策略但有端点的应用也要出现**（它们不要求加密，
    // 属于必须可见的暴露面）。只列已声明应用会让大多数明文应用从审计里消失。
    let mut owners: BTreeMap<String, usize> = BTreeMap::new();
    for entry in wasmnest_server_http::registry::list_all() {
        *owners.entry(entry.owner).or_default() += 1;
    }
    for entry in wasmnest_server_websocket::endpoint::list_all() {
        *owners.entry(entry.owner).or_default() += 1;
    }

    owners
        .into_iter()
        .map(|(owner, endpoint_count)| AppLinkCryptoAudit {
            policy: link_crypto::app_policy(&owner),
            owner,
            endpoint_count,
        })
        .collect()
}

/// 读取**本应用**的链路加密策略（app 通道令牌门：只能读自己）
///
/// 前端经挂载环境 `appLinkCryptoGet()` 调用（`plugin_channel_token` 铸造的
/// 本 app 令牌），不接受前端自报他人 plugin id。
#[tauri::command]
pub async fn get_app_link_crypto_policy(
    webview: tauri::Webview,
    plugin_id: String,
    credential: String,
    plugin_host: State<'_, Arc<PluginHost>>,
) -> Result<link_crypto::EncryptionPolicy> {
    crate::plugin::api_bridge::authorize_plugin_call(plugin_host.inner(), webview.label(), &plugin_id, &credential)?;
    Ok(link_crypto::app_policy(&plugin_id))
}

/// 写入**本应用**的链路加密策略（app 通道令牌门：只能改自己）
///
/// 归属（2026-11-04 用户裁决）：策略属于应用，应用在自己的设置页决定；宿主不设
/// 整机下限、不提供写入口。宿主只保存该值并交给过滤链执行（后台服务型应用未
/// 打开界面时也要生效），持久化失败则回滚运行态，不制造「界面已改、执行没变」。
///
/// `required` 在链路身份不可用时由核心拒绝（fail-visible，不静默当明文）。
#[tauri::command]
pub async fn set_app_link_crypto_policy(
    webview: tauri::Webview,
    plugin_id: String,
    policy: link_crypto::EncryptionPolicy,
    credential: String,
    plugin_host: State<'_, Arc<PluginHost>>,
    db: State<'_, Arc<std::sync::Mutex<Database>>>,
) -> Result<()> {
    crate::plugin::api_bridge::authorize_plugin_call(plugin_host.inner(), webview.label(), &plugin_id, &credential)?;
    if !plugin_host.is_activated(&plugin_id).await {
        return Err(crate::AppError::Plugin(format!("Plugin {plugin_id} is not activated")));
    }

    let previous = link_crypto::app_policy(&plugin_id);
    link_crypto::set_app_policy(&plugin_id, policy).map_err(crate::AppError::InvalidInput)?;
    let snapshot = link_crypto::app_policy_snapshot();
    // SQLite 同步写入不能跑在 Tokio worker 上（大策略表会拖慢同一运行时的
    // 连接/事件任务）；clone Arc 进 spawn_blocking，锁中毒不 panic（与内核
    // ProcessRegistry 同口径）。
    let db = db.inner().clone();
    let persisted = tokio::task::spawn_blocking(move || {
        let guard = db.lock().unwrap_or_else(|e| {
            tracing::error!("main db lock poisoned; recovering inner guard for link crypto persist");
            e.into_inner()
        });
        link_crypto::persist_app_policies_to_db(guard.conn(), &snapshot)
    })
    .await
    .map_err(|e| crate::AppError::Internal(format!("link crypto persist task failed: {e}")))?;
    if let Err(e) = persisted {
        // 落库失败 → 回滚运行态（界面不能显示「已生效」而重启后又变回去）
        let _ = link_crypto::set_app_policy(&plugin_id, previous);
        return Err(e);
    }
    tracing::info!(plugin_id = %plugin_id, policy = policy.as_str(), "app link encryption policy updated");
    Ok(())
}

/// 本机链路加密身份指纹（SHA-256 前 16 hex；未初始化时懒生成）
#[tauri::command]
pub async fn get_link_crypto_fingerprint(app_handle: tauri::AppHandle) -> Result<String> {
    // core 只接应用数据目录，AppHandle → 目录的解析留在宿主组合根薄壳
    crate::server::composition::link_crypto_identity_fingerprint(&app_handle)
}

/// 获取网络配置
#[tauri::command]
pub async fn get_server_network_config() -> Result<NetworkConfig> {
    let config = AppConfig::global();
    Ok(config.network.clone())
}

/// 获取服务器性能指标
///
/// 采集总开关（network.metrics_enabled）默认关闭，关闭时返回错误；
/// 前端轮询静默忽略（metrics 保持空），页面显示占位符
#[tauri::command]
pub async fn get_server_metrics() -> Result<ServerMetrics> {
    if !AppConfig::global().network.metrics_enabled {
        return Err(crate::AppError::Config(
            "服务器性能监控已关闭（network.metrics_enabled=false）".to_string(),
        ));
    }
    let supervisor = ServerSupervisor::global();
    Ok(supervisor.get_metrics().await)
}

/// 更新服务器端口配置（HTTP 面与 WS 面各自一个端口，必须不同）
#[tauri::command]
pub async fn update_server_port(app_handle: tauri::AppHandle, port: u16, ws_port: Option<u16>) -> Result<()> {
    // 保存到配置文件
    let config_path = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| crate::AppError::Config(format!("Failed to get app data dir: {}", e)))?
        .join("config.properties");

    let mut config = AppConfig::load(&config_path)?;
    // `ws_port` 缺省 = 保留配置文件里的现值（旧命令面只传 HTTP 端口，不得因此
    // 把 WS 端口重置成默认值或与 HTTP 撞车）
    let ws_port = ws_port.unwrap_or(config.network.ws_port);
    if port == 0 || ws_port == 0 || port == ws_port {
        return Err(crate::AppError::Config(format!(
            "无效端口配置：HTTP 面 {port} / WS 面 {ws_port} 必须非零且互不相同"
        )));
    }
    config.network.port = port;
    config.network.ws_port = ws_port;
    config.save(&config_path)?;

    // 更新 supervisor 内存中的端口
    let supervisor = ServerSupervisor::global();
    supervisor.update_ports(port, ws_port).await?;

    tracing::info!(port, ws_port, "Server ports updated");
    Ok(())
}

/// 更新服务器网络配置（Actix Web + WebSocket 参数）
///
/// 仅更新配置文件，需重启服务器生效
#[tauri::command]
pub async fn update_server_network_config(app_handle: tauri::AppHandle, network_config: NetworkConfig) -> Result<()> {
    let config_path = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| crate::AppError::Config(format!("Failed to get app data dir: {}", e)))?
        .join("config.properties");

    let mut config = AppConfig::load(&config_path)?;
    let port = network_config.port;
    let ws_port = network_config.ws_port;
    config.network = network_config;
    config.save(&config_path)?;

    // 只更新端口（启停由服务租约决定；network.auto_start 已退役、不再生效）
    let supervisor = ServerSupervisor::global();
    supervisor.update_ports(port, ws_port).await?;

    tracing::info!("Server network config updated");
    Ok(())
}

/// 重置服务器网络配置为默认值
///
/// 仅更新配置文件，需重启服务器生效
#[tauri::command]
pub async fn reset_server_network_config(app_handle: tauri::AppHandle) -> Result<NetworkConfig> {
    let config_path = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| crate::AppError::Config(format!("Failed to get app data dir: {}", e)))?
        .join("config.properties");

    let mut config = AppConfig::load(&config_path)?;
    let default_config = NetworkConfig::default();
    let port = default_config.port;
    let ws_port = default_config.ws_port;
    config.network = default_config.clone();
    config.save(&config_path)?;

    // 只更新端口（启停由服务租约决定；network.auto_start 已退役、不再生效）
    let supervisor = ServerSupervisor::global();
    supervisor.update_ports(port, ws_port).await?;

    tracing::info!("Server network config reset to defaults");
    Ok(default_config)
}

// ==================== 测试 ====================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_proxy_url_accepts_http_and_rejects_socks_or_garbage() {
        let http = update_proxy_url("http://127.0.0.1:10811").expect("http proxy must be accepted");
        assert_eq!(http.scheme(), "http");
        assert_eq!(http.host_str(), Some("127.0.0.1"));
        assert_eq!(http.port(), Some(10811));

        assert!(update_proxy_url("https://proxy.example:8443").is_some());
        assert!(update_proxy_url("socks5://127.0.0.1:1080").is_none());
        assert!(update_proxy_url("not a url").is_none());
    }

    #[test]
    fn transient_update_error_classification() {
        assert!(is_transient_update_error(&tauri_plugin_updater::Error::Io(
            std::io::Error::other("connection reset")
        )));
        assert!(!is_transient_update_error(&tauri_plugin_updater::Error::EmptyEndpoints));
    }

    #[test]
    fn describe_error_chain_keeps_source_causes() {
        #[derive(Debug)]
        struct Cause;
        impl std::fmt::Display for Cause {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(formatter, "connection reset by peer")
            }
        }
        impl std::error::Error for Cause {}

        #[derive(Debug)]
        struct Outer(Cause);
        impl std::fmt::Display for Outer {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(formatter, "error sending request for url (https://example.com)")
            }
        }
        impl std::error::Error for Outer {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                Some(&self.0)
            }
        }

        assert_eq!(
            describe_error_chain(&Outer(Cause)),
            "error sending request for url (https://example.com): connection reset by peer"
        );
    }

    #[test]
    fn normalized_level_maps_known_and_unknown() {
        assert_eq!(normalized_level("debug"), "debug");
        assert_eq!(normalized_level("info"), "info");
        assert_eq!(normalized_level("warn"), "warn");
        assert_eq!(normalized_level("error"), "error");
        // console.log 与未知级别均下沉 debug，保证 dev 落盘不丢信息
        assert_eq!(normalized_level("log"), "debug");
        assert_eq!(normalized_level("trace"), "debug");
        assert_eq!(normalized_level("whatever"), "debug");
    }

    #[test]
    fn truncate_message_keeps_short_input_unchanged() {
        assert_eq!(truncate_message("short message"), "short message");
        assert_eq!(truncate_message(""), "");
    }

    #[test]
    fn truncate_message_limits_long_input() {
        let long = "x".repeat(MAX_MESSAGE_LEN + 10);
        let truncated = truncate_message(&long);
        assert_eq!(truncated.len(), MAX_MESSAGE_LEN);
    }

    #[test]
    fn truncate_message_does_not_split_multibyte_char() {
        // 构造长度略超上限、且截断点落在多字节字符中间的字符串
        // "a" 占 1 字节；"😀" 占 4 字节；末尾推到 MAX_MESSAGE_LEN+4，使边界切进 emoji
        let s = "a".repeat(MAX_MESSAGE_LEN - 1) + "😀😀";
        let truncated = truncate_message(&s);
        assert!(truncated.len() <= MAX_MESSAGE_LEN);
        assert!(truncated.is_char_boundary(truncated.len()));
        assert!(!truncated.ends_with('\u{FFFD}'));
    }

    #[test]
    fn validate_bg_source_rejects_relative_path() {
        let err = validate_terminal_bg_source("images/bg.png").unwrap_err();
        assert!(err.to_string().contains("绝对路径"), "unexpected: {err}");
    }

    #[test]
    fn validate_bg_source_rejects_bad_extension() {
        let err = validate_terminal_bg_source("/tmp/bg.exe").unwrap_err();
        assert!(err.to_string().contains("不支持的图片格式"), "unexpected: {err}");
    }

    #[test]
    fn validate_bg_source_rejects_missing_file() {
        let err = validate_terminal_bg_source("/tmp/nonexistent-bg-xyz.png").unwrap_err();
        assert!(err.to_string().contains("读取图片文件信息失败"), "unexpected: {err}");
    }

    #[test]
    fn validate_bg_source_accepts_existing_absolute_file() {
        let dir = std::env::temp_dir();
        let path = dir.join(format!("wasmnest-bg-test-{}.png", std::process::id()));
        std::fs::write(&path, b"fake-png-bytes").unwrap();
        let (src, ext) = validate_terminal_bg_source(path.to_str().unwrap()).unwrap();
        assert_eq!(ext, "png");
        assert!(src.is_absolute());
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn validate_wallpaper_source_rejects_relative_path() {
        let err = validate_wallpaper_source(Path::new("images/wall.png")).unwrap_err();
        assert!(err.to_string().contains("绝对路径"), "unexpected: {err}");
    }

    #[test]
    fn validate_wallpaper_source_rejects_unsupported_extension() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wall.svg");
        std::fs::write(&path, b"<svg/>").unwrap();
        let err = validate_wallpaper_source(&path).unwrap_err();
        assert!(err.to_string().contains("不支持的壁纸格式"), "unexpected: {err}");
    }

    #[test]
    fn validate_wallpaper_source_rejects_oversized_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("huge.png");
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(WALLPAPER_MAX_BYTES + 1).unwrap();
        let err = validate_wallpaper_source(&path).unwrap_err();
        assert!(err.to_string().contains("壁纸文件过大"), "unexpected: {err}");
    }

    #[test]
    fn validate_wallpaper_source_accepts_supported_image() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wall.JPEG");
        std::fs::write(&path, b"fake-jpeg-bytes").unwrap();
        let (src, ext) = validate_wallpaper_source(&path).unwrap();
        assert_eq!(ext, "jpeg");
        assert_eq!(src, path);
    }

    #[test]
    fn is_custom_wallpaper_file_only_matches_own_output() {
        assert!(is_custom_wallpaper_file("custom-1700000000000000000.png"));
        assert!(is_custom_wallpaper_file("custom-1.webp"));
        assert!(!is_custom_wallpaper_file("custom-.png"));
        assert!(!is_custom_wallpaper_file("custom-abc.png"));
        assert!(!is_custom_wallpaper_file("custom-1.svg"));
        assert!(!is_custom_wallpaper_file("terminal_bg.png"));
        assert!(!is_custom_wallpaper_file("custom-1.png.bak"));
    }

    #[test]
    fn store_custom_wallpaper_copies_new_file_and_prunes_old() {
        let data = tempfile::tempdir().unwrap();
        let src_dir = tempfile::tempdir().unwrap();
        let src = src_dir.path().join("wall.png");
        std::fs::write(&src, b"wallpaper-bytes").unwrap();

        let first = store_custom_wallpaper(data.path(), &src).unwrap();
        let first_path = data.path().join(WALLPAPER_DIR).join(&first);
        assert!(first_path.exists());

        let second = store_custom_wallpaper(data.path(), &src).unwrap();
        let second_path = data.path().join(WALLPAPER_DIR).join(&second);
        assert!(second_path.exists());
        assert_ne!(first, second, "每次选择必须换文件名（避免 WebView 图片缓存）");
        assert!(!first_path.exists(), "旧壁纸文件必须被清理");
    }

    #[test]
    fn remove_custom_wallpapers_spares_unrelated_files_and_keep_target() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("custom-1.png"), b"a").unwrap();
        std::fs::write(dir.path().join("custom-2.webp"), b"b").unwrap();
        std::fs::write(dir.path().join("notes.txt"), b"c").unwrap();

        let removed = remove_custom_wallpapers(dir.path(), Some("custom-1.png")).unwrap();
        assert_eq!(removed, 1);
        assert!(dir.path().join("custom-1.png").exists());
        assert!(!dir.path().join("custom-2.webp").exists());
        assert!(dir.path().join("notes.txt").exists());
    }

    #[test]
    fn remove_custom_wallpapers_tolerates_missing_directory() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("not-created");
        assert_eq!(remove_custom_wallpapers(&missing, None).unwrap(), 0);
    }
}
