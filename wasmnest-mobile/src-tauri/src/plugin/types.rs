//! 宿主侧插件类型（manifest 词汇真源 = `wasmnest_wasm_core::manifest`）
//!
//! 移动 SDK 的 `wasmnest-plugin-api-mobile::types` 是 guest 面 wire 镜像，
//! 编到 wasm32 时不能依赖 wasm-core；宿主侧不再消费它。

pub use wasmnest_wasm_core::manifest::{
    CommandContribution, ConfigProperty, LifecycleContribution, NavTabContribution, PluginConfiguration,
    PluginContributes, PluginKind, PluginManifest, PluginPlatform, PluginState, PluginType, SettingsContribution,
    TerminalContribution, ViewContribution,
};

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// 插件来源
#[derive(Debug, Clone, PartialEq)]
pub enum PluginSource {
    /// APK assets 内置插件
    ApkAsset,
    /// 远程下载插件
    RemoteDownload,
    /// 本地文件安装插件
    FileInstall,
    /// 仅前端注册（无 WASM 模块）
    FrontendOnly,
}

/// 已加载插件的内部表示
pub struct LoadedPlugin {
    pub manifest: PluginManifest,
    pub state: PluginState,
    /// 插件来源
    pub source: PluginSource,
    /// 插件目录路径（包含 plugin.json 的目录）
    pub extension_path: String,
}

/// 插件生命周期事件（真源 = fork crate `manager::types`；
/// 此处 re-export 保 `crate::plugin::types::PluginLifecycleEvent` 路径——
/// handler/auth.rs 与 connection/manager.rs 的分发面零改动）
pub use wasmnest_wasm_core::manager::types::PluginLifecycleEvent;

/// 返回给前端的插件信息
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobilePluginInfo {
    pub id: String,
    pub name: String,
    /// 本地化展示名（manifest `nameI18n` 原样透传；缺省不写入前端投影）
    ///
    /// 移动壳按当前语言选择展示名；本字段不参与任何寻址 / 匹配。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub name_i18n: BTreeMap<String, String>,
    pub version: String,
    pub description: String,
    pub author: String,
    pub main: String,
    pub plugin_type: PluginType,
    /// 装配角色（基础服务 / 内部业务 / 业务应用）；缺省 = 业务应用。
    /// 与桌面 `HostPluginInfo.kind` 同形，系统服务区 / 服务监控的唯一判据。
    pub kind: PluginKind,
    pub permissions: Vec<String>,
    pub state: PluginState,
    pub contributes: PluginContributes,
    /// 插件来源
    pub source: String,
    /// manifest `update` 段（缺省 = 不参与更新检查）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update: Option<wasmnest_wasm_core::app_update::PluginUpdateDecl>,
    /// 插件目录路径（含 plugin.json 的目录），前端经 asset protocol 加载前端模块
    pub extension_path: String,
    /// 插件图标：emoji 或相对插件目录的图片路径，缺省时前端生成字母头像回退
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// 插件目录总大小（字节），目录不存在时为 0
    pub size_bytes: u64,
    /// 安装时间（unix 毫秒），取 plugin.json 的 mtime；无法获取时为 null
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installed_at: Option<i64>,
}

/// 递归统计目录总大小（字节），路径不存在或不可读时返回已累计部分
fn dir_size(path: &std::path::Path) -> u64 {
    let mut total = 0u64;
    let entries = match std::fs::read_dir(path) {
        Ok(entries) => entries,
        Err(_) => return 0,
    };
    for entry in entries.flatten() {
        let file_type = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };
        if file_type.is_file() {
            total += entry.metadata().map(|m| m.len()).unwrap_or(0);
        } else if file_type.is_dir() {
            total += dir_size(&entry.path());
        }
    }
    total
}

/// 返回给前端**宿主壳**的插件清单条目：清单字段平铺 + 偏好同位
///
/// 为什么单开一层而不给 [`MobilePluginInfo`] 加字段：同一结构体也被 `get_info` /
/// 更新链路复用，那些调用点没有「本次装配的偏好」可填——加可选字段等于把
/// 「这条清单到底查没查偏好」变成调用方可遗忘的约定。壳清单单独成型，
/// `list_loaded`（含 `get_info` 等）形状与语义零变化。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileShellPluginInfo {
    #[serde(flatten)]
    pub plugin: MobilePluginInfo,
    /// 启动时自动激活偏好（缺省按装配角色：基础服务 / 内部业务开；与
    /// `PluginManager::is_autostart` 逐字一致）
    pub autostart: bool,
}

/// 以 plugin.json 的 mtime 近似安装时间（unix 毫秒）
fn manifest_installed_at(extension_path: &str) -> Option<i64> {
    let manifest = std::path::Path::new(extension_path).join("plugin.json");
    let mtime = std::fs::metadata(&manifest).ok()?.modified().ok()?;
    let since_epoch = mtime.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(since_epoch.as_millis() as i64)
}

impl From<&LoadedPlugin> for MobilePluginInfo {
    fn from(p: &LoadedPlugin) -> Self {
        let source_str = match &p.source {
            PluginSource::ApkAsset => "apk-asset",
            PluginSource::RemoteDownload => "remote-download",
            PluginSource::FileInstall => "file-install",
            PluginSource::FrontendOnly => "frontend-only",
        };
        MobilePluginInfo {
            id: p.manifest.id.clone(),
            name: p.manifest.name.clone(),
            name_i18n: p.manifest.name_i18n.clone(),
            version: p.manifest.version.clone(),
            description: p.manifest.description.clone(),
            author: p.manifest.author.clone(),
            main: p.manifest.main.clone(),
            plugin_type: p.manifest.plugin_type.clone(),
            kind: p.manifest.kind,
            permissions: p.manifest.permissions.clone(),
            state: p.state.clone(),
            contributes: p.manifest.contributes.clone(),
            source: source_str.to_string(),
            update: p.manifest.update.clone(),
            extension_path: p.extension_path.clone(),
            icon: p.manifest.icon.clone(),
            size_bytes: dir_size(std::path::Path::new(&p.extension_path)),
            installed_at: manifest_installed_at(&p.extension_path),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mobile_plugin_info_serializes_localized_name_only_when_declared() {
        let mut info = MobilePluginInfo {
            id: "com.wasmnest.file-transfer".to_string(),
            name: "File Transfer".to_string(),
            name_i18n: BTreeMap::new(),
            version: "0.0.2".to_string(),
            description: String::new(),
            author: String::new(),
            main: "index.js".to_string(),
            plugin_type: PluginType::Full,
            kind: PluginKind::BusinessApp,
            permissions: Vec::new(),
            state: PluginState::Activated,
            contributes: PluginContributes::default(),
            source: "apk-asset".to_string(),
            update: None,
            extension_path: "/tmp/file-transfer".to_string(),
            icon: None,
            size_bytes: 0,
            installed_at: None,
        };

        let bare = serde_json::to_value(&info).unwrap();
        assert!(bare.get("nameI18n").is_none());

        info.name_i18n.insert("zh-CN".to_string(), "文件传输".to_string());
        info.name_i18n.insert("en".to_string(), "File Transfer".to_string());
        let localized = serde_json::to_value(&info).unwrap();
        assert_eq!(localized["nameI18n"]["zh-CN"], "文件传输");
        assert_eq!(localized["nameI18n"]["en"], "File Transfer");
    }
}
