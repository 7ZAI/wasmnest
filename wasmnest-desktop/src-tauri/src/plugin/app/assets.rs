//! 应用前端挂载包目录（壳按路由装载独立构建的 app 整包）
//!
//! **为什么目录口径由宿主给出、前端不自己拼**：
//! 应用整包可能落在**两个**根目录之一——随包内置（resource 下的
//! `resources/plugins/desktop`，只读）或用户 zip 安装（`app_data_dir/plugins`，
//! 可卸载）。前端若自己拼 `resourceDir()/plugins/desktop/...`，不仅会少一层
//! `resources`（dev 下 resource_dir 是 `src-tauri/target/debug`），还会**完全够不到
//! 用户安装的整包**：后者不在 resource 基目录下 → asset URL 404 → 动态 import 失败
//! → 所有用户安装应用报「应用界面加载失败」（2026-12-06 实机问题）。
//!
//! 路径已由启动装配（lib.rs 的 `plugins_dir` / `user_plugins_dir`，含 dev 回退到
//! 源码目录）解析成唯一事实，前端只消费结果；命令按 **appId** 返回该应用的实际
//! 整包目录（内核加载来源优先：`HostPluginInfo.extension_path`），没有同一份路径
//! 约定在 Rust / TS 各写一遍。
//!
//! 落点是否在 asset protocol 允许范围内由**启动装配**保证（`lib.rs` 解析出两个
//! 目录后按它们动态放行作用域）：`tauri.conf.json` 的
//! `security.assetProtocol.scope`（`$RESOURCE/**/*` 等）只覆盖「插件目录在 resource
//! 基目录之下」那一种形态（平台仓 dev / 打包安装）；用户安装目录与
//! `WASMNEST_PLUGINS_DIR` 指向的任意路径都落在静态作用域之外，必须动态放行；
//! 否则 asset 协议 403 —— 表现为挂载包动态 import 失败 + 应用图标回退成壳内
//! 通用 glyph（2026-10-21 / 2026-12-06 实测）。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tauri::{AppHandle, Manager};
use wasmnest_wasm_core::manager::host::PluginHost;

/// 启动装配解析出的应用整包根目录（内置 + 用户安装）
///
/// 由 `lib.rs` 在插件装配处 `app.manage` 注册；只在宿主内部使用，无业务语义。
pub struct AppAssetsDir {
    /// 随包内置应用根目录（`resources/plugins/desktop`，只读）
    pub builtin: PathBuf,
    /// 用户 zip 安装应用根目录（`app_data_dir/plugins`，可卸载）
    pub user: PathBuf,
}

impl AppAssetsDir {
    pub fn new(builtin: impl Into<PathBuf>, user: impl Into<PathBuf>) -> Self {
        Self {
            builtin: builtin.into(),
            user: user.into(),
        }
    }
}

/// 应用整包根目录
///
/// - `appId` 为空：返回内置根目录（兼容旧调用；新调用一律传 appId）。
/// - `appId` 给出：返回该应用的**实际**整包目录——内核已加载的插件以
///   `extension_path` 为真源（用户更新副本 / zip 安装 / 随包内置都覆盖），
///   内核清单里没有时回退文件系统：内置优先，其次用户安装目录。
///
/// 目录缺失时**显性报错**（fail-visible）：此时任何挂载都必然 404，
/// 静默返回一个不存在的路径只会把「没构建产物 / 没装好」伪装成「应用本身坏了」。
#[tauri::command]
pub async fn plugin_get_asset_dir(app: AppHandle, app_id: Option<String>) -> crate::Result<String> {
    let dir = resolve_app_dir(&app, app_id.as_deref()).await?;
    Ok(dir.to_string_lossy().into_owned())
}

/// 单个文本资源的大小上限（图标为 KB 量级；防止把整包大文件读进 WebView）。
const MAX_TEXT_ASSET_BYTES: usize = 256 * 1024;

/// 读取应用整包内的文本资源（当前用途：SVG 图标 / `plugin.json` facet）
///
/// 壳前端按 capabilities 没有 fs 权限；且 WebKitGTK 不把自定义 `asset://` 协议下的
/// SVG 交给 `<img>` 渲染（2026-11-14 实机：URL 解析成功但图标静默回退通用 glyph）。
/// 由宿主读出文本，前端转成 `data:image/svg+xml` URL 再交给 `<img>`。
///
/// # Errors
/// 路径片段不合法、应用整包目录解析失败、文件读不到、超过
/// [`MAX_TEXT_ASSET_BYTES`]、内容非 UTF-8 时报错。
#[tauri::command]
pub async fn plugin_get_asset_text(app: AppHandle, app_id: String, file: String) -> crate::Result<String> {
    if !is_safe_segment(&app_id) || !is_safe_segment(&file) {
        return Err(crate::AppError::Plugin(format!(
            "invalid app asset path: {app_id}/{file}"
        )));
    }
    let dir = resolve_app_dir(&app, Some(&app_id)).await?;
    let path = dir.join(&file);
    // 同步读盘搬 `spawn_blocking`：该命令在主屏图标 / facet 扫描时会被并发调用
    // （随包应用 × icon + plugin.json），直接 `std::fs::read` 会占住 async worker，
    // 让后续 IPC 排队（首屏 / 清单刷新可见的卡顿来源）。
    let read_path = path.clone();
    let bytes = tokio::task::spawn_blocking(move || std::fs::read(&read_path))
        .await
        .map_err(|e| crate::AppError::Plugin(format!("app asset read task failed: {file} ({e})")))?
        .map_err(|e| crate::AppError::Plugin(format!("app asset unreadable: {} ({e})", path.display())))?;
    if bytes.len() > MAX_TEXT_ASSET_BYTES {
        return Err(crate::AppError::Plugin(format!(
            "app asset too large: {} ({} bytes)",
            path.display(),
            bytes.len()
        )));
    }
    String::from_utf8(bytes)
        .map_err(|e| crate::AppError::Plugin(format!("app asset is not utf-8: {} ({e})", path.display())))
}

/// 解析应用整包目录（命令层唯一解析点）
///
/// 先问内核：`HostPluginInfo.extension_path` 是**实际加载**的插件目录（用户更新
/// 副本与内置副本同 id 时，内核按版本裁决胜出者，文件系统探测无法复现该裁决）。
/// 宿主装配尚未完成 / 插件不在清单（如安装过程中的短暂窗口）时回退文件系统。
async fn resolve_app_dir(app: &AppHandle, app_id: Option<&str>) -> crate::Result<PathBuf> {
    let (builtin, user) = {
        let assets = app.state::<AppAssetsDir>();
        (assets.builtin.clone(), assets.user.clone())
    };
    let Some(app_id) = app_id else {
        if !builtin.is_dir() {
            return Err(crate::AppError::Plugin(format!(
                "app bundle dir not found: {} (run `pnpm run plugins:build` first)",
                builtin.display()
            )));
        }
        return Ok(builtin);
    };
    if !is_safe_segment(app_id) {
        return Err(crate::AppError::Plugin(format!("invalid app id: {app_id}")));
    }
    // 内核真源：插件加载目录（含用户安装 / 更新副本）
    if let Some(host) = app.try_state::<Arc<PluginHost>>() {
        if let Some(info) = host.get_plugin(app_id).await {
            if !info.extension_path.is_empty() {
                let dir = PathBuf::from(&info.extension_path);
                if dir.is_dir() {
                    return Ok(dir);
                }
            }
        }
    }
    resolve_app_dir_under(&builtin, &user, app_id)
}

/// 文件系统回退：内置优先 → 用户安装目录 → fail-visible
fn resolve_app_dir_under(builtin: &Path, user: &Path, app_id: &str) -> crate::Result<PathBuf> {
    let builtin_dir = builtin.join(app_id);
    if builtin_dir.is_dir() {
        return Ok(builtin_dir);
    }
    let user_dir = user.join(app_id);
    if user_dir.is_dir() {
        return Ok(user_dir);
    }
    Err(crate::AppError::Plugin(format!(
        "app bundle dir not found for '{app_id}': 内置 {} 与用户安装 {} 均不存在（内置产物缺失先跑 `pnpm run plugins:build`；zip 安装应用请先在应用管理页完成安装）",
        builtin_dir.display(),
        user_dir.display()
    )))
}

/// 路径片段是否安全（不含分隔符与 `..`，只允许文件名字符集）。
fn is_safe_segment(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && !value.contains("..")
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

#[cfg(test)]
mod tests {
    use super::{is_safe_segment, resolve_app_dir_under};
    use std::fs;
    use std::path::Path;

    #[test]
    fn asset_segments_reject_traversal_and_separators() {
        for bad in ["", "..", "../icon.svg", "a/b", r"a\b", "icon..svg"] {
            assert!(!is_safe_segment(bad), "should reject {bad:?}");
        }
        assert!(!is_safe_segment(&"x".repeat(129)), "should reject overlong segment");
    }

    #[test]
    fn asset_segments_accept_plugin_ids_and_icon_files() {
        for good in ["com.wasmnest.bedcode", "icon.svg", "my_icon-1.png", ".hidden"] {
            assert!(is_safe_segment(good), "should accept {good:?}");
        }
    }

    #[test]
    fn app_dir_resolution_prefers_builtin_then_user() {
        let root = std::env::temp_dir().join(format!(
            "wasmnest-assets-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let builtin = root.join("builtin");
        let user = root.join("user");
        fs::create_dir_all(builtin.join("com.both")).unwrap();
        fs::create_dir_all(user.join("com.both")).unwrap();
        fs::create_dir_all(user.join("com.user-only")).unwrap();

        assert_eq!(
            resolve_app_dir_under(&builtin, &user, "com.both").unwrap(),
            builtin.join("com.both"),
            "both dirs exist: builtin must win (kernel builtin-first default)"
        );
        assert_eq!(
            resolve_app_dir_under(&builtin, &user, "com.user-only").unwrap(),
            user.join("com.user-only"),
            "user-installed app must resolve to user dir"
        );
        let err = resolve_app_dir_under(&builtin, &user, "com.missing").unwrap_err();
        assert!(
            format!("{err}").contains("com.missing"),
            "missing app must fail visibly: {err}"
        );
        fs::remove_dir_all(&root).ok();
        assert!(!Path::new(&builtin).exists());
    }
}
