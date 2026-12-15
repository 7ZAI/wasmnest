//! 应用配置管理
//!
//! 移动宿主只保留平台机制配置（网络 / UI）；
//! 会话、终端、任务等业务配置已由各 wasm 应用自持（如 `com.wasmnest.bedcode`
//! 的 `settingsModel.ts`），宿主不再定义业务字段或默认值。

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// 全局配置单例
static CONFIG_INSTANCE: std::sync::OnceLock<AppConfig> = std::sync::OnceLock::new();

/// 应用配置（仅宿主机制项）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    /// 网络配置
    pub network: NetworkConfig,
    /// UI 界面配置
    pub ui: UiConfig,
}

/// 网络配置
///
/// `#[serde(default)]`：旧版本 config.json 没有心跳字段，缺失时必须回落到
/// [`NetworkConfig::default`]，否则 `get_app_settings` 整体反序列化失败、
/// 前端只能退回默认设置（主题 / 语言等用户偏好全部丢失）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkConfig {
    /// WebSocket 服务器端口
    pub port: u16,
    /// 心跳间隔（秒）- 客户端发送心跳的频率
    pub heartbeat_interval_secs: u64,
    /// 心跳超时（秒）- 超过此时间未收到心跳则断开连接
    pub heartbeat_timeout_secs: u64,
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            port: 8765,
            heartbeat_interval_secs: 30,
            heartbeat_timeout_secs: 90,
        }
    }
}

/// UI 界面配置（宿主 UI 机制；终端字体档位由前端映射为全局字号缩放）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiConfig {
    /// 主题（light/dark/system）
    pub theme: String,
    /// 宿主 UI 字号（前端由应用设置档位映射）
    pub terminal_font_size: u8,
    /// 语言偏好（zh-CN / en）
    #[serde(default = "default_language")]
    pub language: String,
}

fn default_language() -> String {
    "zh-CN".to_string()
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            theme: "system".to_string(),
            terminal_font_size: 12,

            language: default_language(),
        }
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            network: NetworkConfig::default(),
            ui: UiConfig::default(),
        }
    }
}

impl AppConfig {
    /// 从文件加载配置
    ///
    /// 文件不存在时返回默认配置
    pub fn load(path: &PathBuf) -> crate::Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }

        let content = std::fs::read_to_string(path)?;
        let config: Self = serde_json::from_str(&content)?;
        Ok(config)
    }

    /// 保存配置到文件
    pub fn save(&self, path: &PathBuf) -> crate::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let content = serde_json::to_string_pretty(self)?;
        std::fs::write(path, content)?;
        Ok(())
    }

    /// 初始化全局配置单例
    ///
    /// 应在应用启动时调用，传入从文件加载的配置
    pub fn init(config: AppConfig) {
        let _ = CONFIG_INSTANCE.set(config);
    }

    /// 获取全局配置实例
    ///
    /// 如果未初始化，返回默认配置
    pub fn global() -> &'static AppConfig {
        static DEFAULT: std::sync::LazyLock<AppConfig> = std::sync::LazyLock::new(AppConfig::default);
        CONFIG_INSTANCE.get().unwrap_or(&DEFAULT)
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    /// 旧版本 config.json 没有心跳字段：字段缺失必须回落到默认值而不是让
    /// 整个配置反序列化失败（否则启动时用户主题 / 语言等偏好全部丢失）。
    #[test]
    fn network_config_defaults_missing_heartbeat_fields() {
        let raw = r#"{
            "network": { "port": 9000 },
            "ui": {
                "theme": "dark",
                "terminal_font_size": 12
            }
        }"#;

        let config: AppConfig = serde_json::from_str(raw).expect("旧配置必须可反序列化");
        assert_eq!(config.network.port, 9000);
        assert_eq!(config.network.heartbeat_interval_secs, 30);
        assert_eq!(config.network.heartbeat_timeout_secs, 90);
        assert_eq!(config.ui.theme, "dark");
        assert_eq!(config.ui.language, "zh-CN");
    }

    #[test]
    fn config_round_trips_through_json() {
        let config = AppConfig::default();
        let raw = serde_json::to_string(&config).expect("默认配置必须可序列化");
        let parsed: AppConfig = serde_json::from_str(&raw).expect("序列化结果必须可反序列化");
        assert_eq!(parsed.network.heartbeat_interval_secs, 30);
        assert_eq!(parsed.ui.language, "zh-CN");
    }
}
