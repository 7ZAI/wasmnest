//! 插件加载器：APK assets 解压 + app_data 扫描 + WASM 组件实例化
//!
//! 先解压内置插件、再扫 `app_data_dir` 的用户插件，解析 `plugin.json` 后按
//! Component Model 编译并实例化；加载期不激活（激活归 `manager`）。

use crate::plugin::types::*;
use crate::plugin::validation::{validate_dir_binding, validate_plugin_id};
use crate::plugin::wasm_runtime::{LoadedWasmPlugin, WasmHostContext, WasmRuntime};
use crate::system::constants::plugin::*;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::Arc;

/// 插件加载器
pub struct PluginLoader;

impl PluginLoader {
    /// 解压内置插件到 app_data_dir/plugins
    ///
    /// Android：经 Kotlin PluginAssetExtractor 从 APK assets 解压（按来源标记跳过已解压）。
    /// 非 Android（桌面 dev 窗口）：从源码 resources/plugins/mobile 复制（仅 debug 构建）。
    pub async fn extract_apk_plugins(app_data_dir: &Path, app_version: &str) -> crate::Result<()> {
        let plugins_data_dir = app_data_dir.join(PLUGIN_DATA_DIR);
        fs::create_dir_all(&plugins_data_dir)?;

        #[cfg(target_os = "android")]
        {
            crate::plugin::android_plugins::extract_bundled_plugins(app_version).await?;
        }

        #[cfg(not(target_os = "android"))]
        {
            Self::dev_copy_plugins(&plugins_data_dir, app_version)?;
        }

        Ok(())
    }

    /// 桌面 dev 模式：从源码资源目录复制内置插件（仅 debug 构建）
    ///
    /// 移动端应用以桌面窗口开发时没有 APK assets，
    /// 从 CARGO_MANIFEST_DIR/resources/plugins/mobile 复制，标记逻辑与 Android 一致。
    #[cfg(not(target_os = "android"))]
    fn dev_copy_plugins(plugins_data_dir: &Path, app_version: &str) -> crate::Result<()> {
        if !cfg!(debug_assertions) {
            return Ok(());
        }
        let manifest_dir = std::env::var("CARGO_MANIFEST_DIR")
            .map_err(|_| crate::AppError::Plugin("CARGO_MANIFEST_DIR not set".to_string()))?;
        let src_root = Path::new(&manifest_dir)
            .join("resources")
            .join("plugins")
            .join("mobile");
        if !src_root.exists() {
            return Ok(());
        }

        let expected = format!("{}:{}", SOURCE_APK_ASSET, app_version);
        let mut copied = 0;
        for entry in fs::read_dir(&src_root)? {
            let entry = entry?;
            let id = entry.file_name().to_string_lossy().to_string();
            if id.starts_with('.') || !entry.path().is_dir() {
                continue;
            }
            // 已卸载标记只对 release 生效：debug（本函数仅在 debug 构建运行）以构建
            // 产物为准——resources/plugins/mobile 里有完整产物就重新复制并加载，
            // 否则卸载一次后 dev 重启永远看不到该应用。残留标记顺手清掉。
            let uninstalled_marker = plugins_data_dir.join(PLUGIN_UNINSTALLED_DIR).join(&id);
            if uninstalled_marker.exists() {
                match fs::remove_file(&uninstalled_marker) {
                    Ok(()) => tracing::info!("[PluginLoader] Ignored stale uninstall marker in dev: {}", id),
                    Err(e) => tracing::warn!(
                        "[PluginLoader] Failed to clear stale uninstall marker for {}: {}",
                        id,
                        e
                    ),
                }
            }
            let dest = plugins_data_dir.join(&id);
            let marker = dest.join(PLUGIN_SOURCE_MARKER);
            if marker.exists() {
                let source = fs::read_to_string(&marker).unwrap_or_default();
                let source = source.trim();
                // 用户经应用更新安装的副本优先于内置产物：dev 重启也不覆盖；
                // 卸载后目录移除，下次启动才重新复制内置版本。
                if !source.is_empty() && !source.starts_with(SOURCE_APK_ASSET) {
                    tracing::info!("[PluginLoader] Keeping user-updated plugin: {}", id);
                    continue;
                }
                if source == expected {
                    continue;
                }
            }
            if dest.exists() {
                fs::remove_dir_all(&dest)?;
            }
            copy_dir_all(&entry.path(), &dest)?;
            fs::write(&marker, &expected)?;
            copied += 1;
            tracing::info!("[PluginLoader] Dev-copied builtin plugin: {}", id);
        }
        tracing::info!(copied, "[PluginLoader] Dev plugin copy complete");
        Ok(())
    }

    /// 扫描插件目录并加载所有 plugin.json
    ///
    /// 对携带 wasm 后端的形态（pluginType: "backend" / "full"）的插件，编译 +
    /// 实例化 WASM 组件（Component Model，
    /// 一次性切割无共存：产物必须为组件，core module 加载报错即检查员）
    /// 对纯前端（pluginType: "frontend"）插件，仅注册 manifest
    pub(crate) fn load_all(
        plugins_dir: &Path,
        wasm_runtime: &WasmRuntime,
        wasm_host_ctx: &Arc<WasmHostContext>,
    ) -> (HashMap<String, LoadedPlugin>, HashMap<String, LoadedWasmPlugin>) {
        tracing::info!("[PluginLoader] Scanning plugin directory: {:?}", plugins_dir);

        if !plugins_dir.exists() {
            tracing::warn!("[PluginLoader] Plugin directory does not exist: {:?}", plugins_dir);
            return (HashMap::new(), HashMap::new());
        }

        let mut plugins = HashMap::new();
        let mut wasm_plugins = HashMap::new();
        // 已加载 id 集合：重复 id 先到先得，后出现的目录拒绝加载，
        // 防止冒名插件顶替已加载插件（HashMap insert 覆盖语义是漏洞本体）
        let mut seen_ids: HashSet<String> = HashSet::new();

        let entries = match fs::read_dir(plugins_dir) {
            Ok(entries) => entries,
            Err(e) => {
                tracing::error!("[PluginLoader] Failed to read plugin directory: {}", e);
                return (HashMap::new(), HashMap::new());
            }
        };

        let mut dir_count = 0;
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            // 跳过临时目录和缓存目录
            let dir_name = path.file_name().unwrap_or_default().to_string_lossy();
            if dir_name.starts_with('_') || dir_name.starts_with('.') {
                continue;
            }
            dir_count += 1;

            let manifest_path = path.join(PLUGIN_MANIFEST_FILE);
            if !manifest_path.exists() {
                tracing::debug!("[PluginLoader] Skipping {:?}: no plugin.json", path);
                continue;
            }

            match Self::load_manifest(&manifest_path) {
                Ok(manifest) => {
                    let plugin_id = manifest.id.clone();
                    let extension_path = path.to_string_lossy().to_string();

                    // ==================== 身份校验（防冒名顶替） ====================
                    // 1. id 必须为反向域名格式（拒绝大写/下划线/单段等非约定格式）
                    if !validate_plugin_id(&plugin_id) {
                        tracing::error!(
                            "[PluginLoader] Rejecting plugin from {:?}: invalid id format {:?}",
                            dir_name,
                            plugin_id
                        );
                        continue;
                    }
                    // 2. 目录名必须与 manifest id 一致（卸载/文件服务路径依赖此约定）
                    if !validate_dir_binding(&dir_name, &plugin_id) {
                        tracing::error!(
                            "[PluginLoader] Rejecting plugin {:?} from {:?}: dir name does not match manifest id (possible impersonation)",
                            plugin_id, dir_name
                        );
                        continue;
                    }
                    // 3. 重复 id：先到先得，后到目录拒绝（防静默覆盖已加载插件）
                    if !seen_ids.insert(plugin_id.clone()) {
                        tracing::error!(
                            "[PluginLoader] Rejecting duplicate plugin id {:?} from {:?}: already loaded from another directory",
                            plugin_id, dir_name
                        );
                        continue;
                    }

                    // ==================== 退役权限位闸门 ====================
                    // 宿主壳改纯 surface 形态后，`ui:toolbox` /
                    // `ui:navtab` / `ui:input` 三个权限位随对应扩展点整面退役。
                    // 这里**显式拒绝装载**而不是让它落进 grant 的静默丢弃分支——
                    // 否则旧插件会「加载成功但功能凭空消失」，排查方向被带偏
                    // （fail-visible 形态）。
                    if let Err(e) =
                        wasmnest_wasm_core::permission::check_retired_permissions(&plugin_id, &manifest.permissions)
                    {
                        tracing::error!("[PluginLoader] Rejecting plugin {:?}: {}", plugin_id, e);
                        seen_ids.remove(&plugin_id);
                        continue;
                    }

                    // ==================== 全局入口权限一致性（票 04 / spec §4.3） ====================
                    // contributes.globalEntries 是 ui:globalEntry 门控的纯 manifest 贡献面；
                    // 声明入口却未持权 = 清单配置缺口。warn 不阻断：壳前端按权限过滤渲染，
                    // 这里让缺口在日志里点名（fail-visible，不静默返回空）。
                    if !manifest.contributes.global_entries.is_empty()
                        && !manifest.permissions.iter().any(|p| p == "ui:globalEntry")
                    {
                        tracing::warn!(
                            "[PluginLoader] plugin {:?} 声明了 contributes.globalEntries 但未声明 ui:globalEntry 权限（壳不会渲染入口）",
                            plugin_id
                        );
                    }

                    let source = Self::detect_source(&path);

                    // WASM 插件：编译 + 实例化（组件路径；core module 在此编译失败，
                    // 报错信息明确——旧 ABI 产物残留在切换期即暴露）
                    if manifest.plugin_type.has_backend() && !manifest.rust_library.is_empty() {
                        let wasm_file = path.join(format!("{}{}", manifest.rust_library, WASM_FILE_EXT));
                        if wasm_file.exists() && !wasm_file_inside_plugin_dir(&path, &wasm_file) {
                            // 双保险（第一道 = manifest 校验）：符号链接可把目录内路径
                            // 指到目录外，canonicalize 后必须仍在插件目录下。
                            tracing::error!(
                                "[PluginLoader] Rejecting plugin {:?}: wasm file escapes plugin dir: {:?}",
                                plugin_id,
                                wasm_file
                            );
                            seen_ids.remove(&plugin_id);
                            continue;
                        }
                        if wasm_file.exists() {
                            match wasm_runtime.compile_component_from_file(&wasm_file) {
                                Ok(component) => {
                                    // 统一 instantiate（单形态）：宿主上下文按插件共享同一份（权限真源 =
                                    // 内核 `PermissionManager`，激活时授予/停用时撤销）；
                                    // preopen 声明与资源覆盖移动无桌面 worker 通道 / manifest 覆盖面 ⇒ 传空与 None
                                    let plugin_ctx = wasm_host_ctx.clone();
                                    match wasm_runtime.instantiate_component(
                                        &component,
                                        &plugin_id,
                                        plugin_ctx,
                                        &[],
                                        None,
                                    ) {
                                        Ok(loaded_wasm) => {
                                            tracing::info!(
                                                "[PluginLoader] WASM plugin loaded: {} v{}",
                                                manifest.id,
                                                manifest.version
                                            );
                                            wasm_plugins.insert(plugin_id.clone(), loaded_wasm);
                                        }
                                        Err(e) => {
                                            tracing::error!(
                                                "[PluginLoader] WASM instantiation failed for '{}': {}",
                                                manifest.id,
                                                e
                                            );
                                        }
                                    }
                                }
                                Err(e) => {
                                    tracing::error!(
                                        "[PluginLoader] WASM compilation failed for '{}': {}",
                                        manifest.id,
                                        e
                                    );
                                }
                            }
                        } else {
                            tracing::warn!(
                                "[PluginLoader] WASM file not found for '{}': {:?}",
                                manifest.id,
                                wasm_file
                            );
                        }
                    }

                    let loaded = LoadedPlugin {
                        manifest,
                        state: PluginState::Loaded,
                        source,
                        extension_path,
                    };

                    plugins.insert(plugin_id, loaded);
                }
                Err(e) => {
                    let dir_name = path.file_name().unwrap_or_default().to_string_lossy();
                    tracing::error!("[PluginLoader] Failed to load plugin from {:?}: {}", dir_name, e);
                }
            }
        }

        tracing::info!(
            "[PluginLoader] Scanned {} dir(s), loaded {} plugin(s), {} WASM instance(s)",
            dir_count,
            plugins.len(),
            wasm_plugins.len()
        );

        (plugins, wasm_plugins)
    }

    /// 根据 .wasmnest-source 标记判断插件来源
    fn detect_source(plugin_dir: &Path) -> PluginSource {
        let marker = plugin_dir.join(PLUGIN_SOURCE_MARKER);
        if let Ok(content) = fs::read_to_string(&marker) {
            let content = content.trim();
            if content.starts_with(SOURCE_APK_ASSET) {
                return PluginSource::ApkAsset;
            }
            if content == SOURCE_FILE_INSTALL {
                return PluginSource::FileInstall;
            }
            if content == SOURCE_REMOTE_DOWNLOAD {
                return PluginSource::RemoteDownload;
            }
        }
        // 无标记（历史产物）按内置处理
        PluginSource::ApkAsset
    }

    /// 解析单个 plugin.json
    fn load_manifest(path: &std::path::PathBuf) -> crate::Result<PluginManifest> {
        let content = fs::read_to_string(path)
            .map_err(|e| crate::AppError::Plugin(format!("Failed to read plugin.json: {}", e)))?;

        let manifest: PluginManifest = serde_json::from_str(&content)
            .map_err(|e| crate::AppError::Plugin(format!("Failed to parse plugin.json: {}", e)))?;

        if manifest.id.is_empty() {
            return Err(crate::AppError::Plugin("plugin.json missing id field".to_string()));
        }
        if manifest.name.is_empty() {
            return Err(crate::AppError::Plugin("plugin.json missing name field".to_string()));
        }
        if manifest.version.is_empty() {
            return Err(crate::AppError::Plugin("plugin.json missing version field".to_string()));
        }

        // 平台适配门禁（platform 必填）：移动端只放行 mobile / both——桌面专属
        // 插件被复制进本端插件目录时显性拒绝，避免「加载成功却整页不出现」的
        // 静默乱象（与桌面端 manager/validation.rs::validate_platform 对等）
        if !manifest.platform.supports(PluginPlatform::Mobile) {
            return Err(crate::AppError::Plugin(format!(
                "plugin.json platform=\"{}\" 与移动端不匹配：该插件声明仅适配另一端\
                 （platform 需为 \"mobile\"；双端适配写 \"both\"），移动端拒绝装载",
                manifest.platform.as_str()
            )));
        }

        // 纯前端插件必须有 main 字段（前端入口）
        if manifest.plugin_type == PluginType::Frontend && manifest.main.is_empty() {
            return Err(crate::AppError::Plugin(
                "frontend plugin.json missing main field".to_string(),
            ));
        }

        // 携带 wasm 后端的形态必须有 rustLibrary 字段（wasm 模块名）
        if manifest.plugin_type.has_backend() && manifest.rust_library.is_empty() {
            return Err(crate::AppError::Plugin(
                "backend/full plugin.json missing rustLibrary field".to_string(),
            ));
        }
        // rustLibrary 是拼插件目录内 wasm 路径的唯一输入：拒绝路径成分
        // （绝对路径 / `..` 会让加载落到审批哈希覆盖不到的目录外）
        if !manifest.rust_library.is_empty() {
            wasmnest_wasm_core::manager::validation::validate_rust_library_name(&manifest.rust_library)?;
        }

        Ok(manifest)
    }
}

/// 最终 wasm 路径 canonicalize 后是否仍在插件目录内（防符号链接逃逸）
///
/// manifest 校验已拒绝路径分隔符 / `..`；本检查是装载期双保险：插件目录里的
/// 符号链接仍可把 `{rustLibrary}.wasm` 指到目录外。canonicalize 失败（路径
/// 不存在 / 环）按不安全处理。
fn wasm_file_inside_plugin_dir(plugin_dir: &Path, wasm_file: &Path) -> bool {
    let Ok(root) = plugin_dir.canonicalize() else {
        return false;
    };
    let Ok(file) = wasm_file.canonicalize() else {
        return false;
    };
    file.starts_with(&root)
}

/// 递归复制目录（dev 插件复制用）
///
/// 唯一消费方 [`dev_copy_plugins`] 是桌面窗口 dev 专属（Android 走 APK assets，
/// 无复制步骤）——cfg 与其逐字一致，否则 Android 构建报 dead_code。
#[cfg(not(target_os = "android"))]
fn copy_dir_all(src: &Path, dest: &Path) -> crate::Result<()> {
    fs::create_dir_all(dest)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let from = entry.path();
        let to = dest.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_all(&from, &to)?;
        } else {
            fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 生产加载路径（PluginLoader::load_all）直接吃组件产物
    ///
    /// 覆盖 manifest 解析 → 组件编译（AOT 缓存）→ instantiate_component → 实例落表；
    /// 再经实例调用 activate 导出（SDK wasm_entry! 宏产物）。
    /// 与 component.rs 的 instantiate 直测互补：此处验证 loader/manager 接线本身。
    #[test]
    fn test_load_all_loads_component_plugin() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async move {
            let tmp = tempfile::tempdir().expect("tempdir");

            // 插件目录布局：{plugins_dir}/{plugin_id}/plugin.json + {rustLibrary}.wasm
            // （与 APK assets / dev 资源目录解压后的布局一致）
            let plugin_dir = tmp.path().join("com.wasmnest.bedcode");
            std::fs::create_dir_all(&plugin_dir).expect("create plugin dir");
            std::fs::write(
                plugin_dir.join(PLUGIN_MANIFEST_FILE),
                r#"{
                    "id": "com.wasmnest.bedcode",
                    "name": "BedCode",
                    "version": "1.0.0-beta",
                    "platform": "mobile",
                    "pluginType": "full",
                    "rustLibrary": "bedcode_plugin_terminal_session",
                    "permissions": ["auth", "bus", "network:http", "session:read", "storage", "terminal:output", "ui:route", "ws:client"]
                }"#,
            )
            .expect("write plugin.json");
            // 真实 SDK 宏产物（wasm_entry! 8 组导出），组件形态字节已在 build 助手断言
            std::fs::write(
                plugin_dir.join("bedcode_plugin_terminal_session.wasm"),
                &crate::test_fixtures::build_terminal_session_component(),
            )
            .expect("write component wasm");

            // 统一运行时壳（单形态 2026-10-13）：无头测试无 storage/app_handle——
            // 用 test_support 的无头装配（含 ABI 规格 UNCONSTRAINED：夹具是桌面 SDK
            // 产物，版本/形态检查对无头装配不设上限）
            let runtime = wasmnest_wasm_core::test_support::setup_headless_runtime(Some(tmp.path().join("aot")))
                .expect("wasm runtime");
            let host_ctx = wasmnest_wasm_core::test_support::build_host_ctx();

            let (plugins, wasm_plugins) = PluginLoader::load_all(tmp.path(), &runtime, &host_ctx);

            // manifest 注册 + 组件实例落表
            assert!(plugins.contains_key("com.wasmnest.bedcode"));
            let mut loaded = wasm_plugins
                .into_iter()
                .find(|(id, _)| id == "com.wasmnest.bedcode")
                .expect("bedcode 组件必须被 loader 实例化")
                .1;

            // 实例可用：activate 导出调用（宏内 HostLog 接线走真实 host 日志）
            assert_eq!(loaded.activate().expect("activate"), 0);

            // AOT 缓存产物落在宿主 cache 目录（组件缓存 `c` 前缀）
            let cache_files: Vec<_> = std::fs::read_dir(tmp.path().join("aot"))
                .expect("aot dir")
                .filter_map(|e| e.ok())
                .filter(|e| e.path().extension().map(|x| x == "cwasm").unwrap_or(false))
                .collect();
            assert!(
                cache_files
                    .iter()
                    .any(|e| e.file_name().to_string_lossy().starts_with('c')),
                "组件 AOT 缓存应以 c 前缀命名"
            );
        });
    }

    /// 平台适配门禁（移动端）：desktop 专属清单必须 fail-visible 拒装载
    ///
    /// 行为契约（与桌面端 manager/validation.rs::validate_platform 对等）：
    /// - `platform="desktop"` → 拒绝，错误点名字段、声明值与 `"both"` 出路；
    /// - `platform` 缺失 / 未知取值 → 反序列化即拒（wire 无缺省，fail-visible）；
    /// - `platform="mobile"` / `"both"` → 放行且取值原样保留。
    #[test]
    fn test_load_manifest_rejects_non_mobile_platform() {
        let tmp = tempfile::tempdir().expect("tempdir");

        // 每次覆写同一份最小清单（frontend 形态免 wasm 产物即可过必填校验）
        let write_manifest = |platform_line: &str| -> std::path::PathBuf {
            let path = tmp.path().join("plugin.json");
            std::fs::write(
                &path,
                format!(
                    r#"{{
                        "id": "com.example.platform-probe",
                        "name": "Platform Probe",
                        "version": "1.0.0",
                        {platform_line}
                        "pluginType": "frontend",
                        "main": "index.js",
                        "permissions": [],
                        "contributes": {{}}
                    }}"#
                ),
            )
            .expect("write plugin.json");
            path
        };

        // desktop 专属：拒绝，且错误信息点名 platform / desktop / both
        let err = PluginLoader::load_manifest(&write_manifest(r#""platform": "desktop","#))
            .expect_err("desktop 专属清单在移动端必须被拒");
        let msg = err.to_string();
        assert!(msg.contains("platform"), "错误须点名字段: {msg}");
        assert!(msg.contains("desktop"), "错误须点名声明值: {msg}");
        assert!(msg.contains("both"), "错误须给出双端出路: {msg}");

        // platform 缺失：无 serde 缺省，解析即拒
        let err = PluginLoader::load_manifest(&write_manifest("")).expect_err("缺失 platform 必须解析失败");
        assert!(err.to_string().contains("platform"), "错误须点名缺失字段: {err}");

        // 未知取值：解析即拒（rename_all = "lowercase" 只认三个 wire 值）
        let err = PluginLoader::load_manifest(&write_manifest(r#""platform": "linux","#))
            .expect_err("未知 platform 取值必须解析失败");
        assert!(err.to_string().contains("linux"), "serde 错误须点名未知取值: {err}");

        // mobile / both：放行（门禁不得误伤本端与双端插件）
        for platform in ["mobile", "both"] {
            let manifest = PluginLoader::load_manifest(&write_manifest(&format!(r#""platform": "{platform}","#)))
                .unwrap_or_else(|e| panic!("platform={platform} 应放行: {e}"));
            assert_eq!(manifest.platform.as_str(), platform);
        }
    }
}
