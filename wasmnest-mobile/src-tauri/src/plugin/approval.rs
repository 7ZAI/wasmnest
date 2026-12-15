//! 移动审批机制薄壳：唯一实现在能力仓，本模块只留一次性迁移
//!
//! 审批记录存储（[`PluginApprovalStore`]）、目录哈希（[`compute_dir_hash`]）、
//! 生效权限计算（[`effective_permissions`]）、审批校验（[`verify_approval`]）的
//! 唯一实现住 `wasmnest_wasm_core::security::approval`；移动宿主经本模块
//! re-export 消费，不再自持第二份实现（原移动副本的 `rel + NUL + content + NUL`
//! 帧、根级 `plugin.db` 参与哈希、`storage` 恒授予等分叉已随收口删除）。
//!
//! 本模块保留的移动历史：
//! - 存量一次性自动批准标记（`plugin_approval_migration`）；标记置位后，
//!   即使审批因哈希不匹配被撤销也禁止再次自动批准；
//! - 旧算法哈希 [`compute_dir_hash_legacy`]：只读、只供一次性迁移识别旧记录，
//!   **不得用于新审批**。旧算法不排除根级 `plugin.db`、字段间用 NUL 分隔；
//!   新记录一律用能力仓的「文件计数 + u64 长度前缀」算法。
//!
//! 信任边界：内置插件（APK assets，PluginSource::ApkAsset）属于应用构建
//! 信任域，视为已批准（`trusted=true` 直接放行）；用户安装的插件（文件安装 /
//! 远程下载）必须经过审批后才能激活。

pub use wasmnest_wasm_core::security::approval::{
    compute_dir_hash, effective_permissions, known_permissions, verify_approval, ApprovalStatus, PluginApproval,
    PluginApprovalStore, APPROVAL_STORAGE_KEY,
};

use crate::plugin::storage::PluginStorage;
use crate::AppError;
use sha2::{Digest, Sha256};
use std::path::Path;

/// 存量自动批准一次性标记 key（`__system__` 空间）
const MIGRATION_DONE_KEY: &str = "plugin_approval_migration";

/// 旧审批哈希 → 新算法的一次性迁移标记
///
/// 与 [`MIGRATION_DONE_KEY`] **刻意分离**：旧标记在历史版本里已经置位，
/// 复用它会让升级设备跳过哈希迁移，随后新算法校验把全部旧审批判成
/// HashMismatch。哈希迁移只改摘要、不重新自动批准，因此必须是独立步骤。
const HASH_MIGRATION_DONE_KEY: &str = "plugin_approval_hash_v2";

/// 系统级 plugin_id（与能力仓审批存储同一空间）
const SYSTEM_PLUGIN_ID: &str = "__system__";

/// 存量自动批准是否已完成（首次启动置位后恒 true）
pub async fn migration_done(storage: &PluginStorage) -> crate::Result<bool> {
    read_system_flag(storage, MIGRATION_DONE_KEY, "approval migration flag").await
}

/// 置位存量自动批准完成标记
pub async fn set_migration_done(storage: &PluginStorage) -> crate::Result<()> {
    write_system_flag(storage, MIGRATION_DONE_KEY).await
}

/// 旧审批哈希迁移是否已完成
pub async fn hash_migration_done(storage: &PluginStorage) -> crate::Result<bool> {
    read_system_flag(storage, HASH_MIGRATION_DONE_KEY, "approval hash migration flag").await
}

/// 置位旧审批哈希迁移完成标记
pub async fn set_hash_migration_done(storage: &PluginStorage) -> crate::Result<()> {
    write_system_flag(storage, HASH_MIGRATION_DONE_KEY).await
}

async fn read_system_flag(storage: &PluginStorage, key: &str, what: &str) -> crate::Result<bool> {
    match storage.get(SYSTEM_PLUGIN_ID, key).await? {
        Some(value) => serde_json::from_value(value).map_err(|e| {
            tracing::warn!("Failed to parse {what}: {}", e);
            AppError::Plugin(format!("Invalid {what}: {}", e))
        }),
        None => Ok(false),
    }
}

async fn write_system_flag(storage: &PluginStorage, key: &str) -> crate::Result<()> {
    storage.set(SYSTEM_PLUGIN_ID, key, serde_json::json!(true)).await
}

/// 旧算法目录哈希（只读、只供一次性迁移识别）
///
/// 与旧版移动审批记录的形状逐字节一致：相对路径排序，每文件
/// `rel bytes + NUL + content + NUL`，**不排除**根级 `plugin.db`。
/// 新审批必须使用能力仓 [`compute_dir_hash`]，不得调用本函数。
pub fn compute_dir_hash_legacy(dir: &Path) -> crate::Result<String> {
    use std::io::Read;

    let mut files: Vec<String> = Vec::new();

    fn collect(dir: &Path, base: &Path, files: &mut Vec<String>) -> crate::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let rel = path
                .strip_prefix(base)
                .map_err(|e| AppError::Plugin(format!("Hash path strip failed: {}", e)))?
                .to_string_lossy()
                .to_string();
            let file_type = entry.file_type()?;
            if file_type.is_symlink() {
                return Err(AppError::Plugin(format!(
                    "refusing to hash symlink in plugin dir: {}",
                    rel
                )));
            }
            if file_type.is_dir() {
                collect(&path, base, files)?;
            } else if file_type.is_file() {
                files.push(rel);
            }
        }
        Ok(())
    }
    collect(dir, dir, &mut files)?;

    files.sort();

    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    for rel in &files {
        hasher.update(rel.as_bytes());
        hasher.update([0u8]);
        let file = std::fs::File::open(dir.join(rel))
            .map_err(|e| AppError::Plugin(format!("Failed to open '{}' for hashing: {}", rel, e)))?;
        let mut reader = std::io::BufReader::new(file);
        loop {
            let n = reader
                .read(&mut buf)
                .map_err(|e| AppError::Plugin(format!("Failed to read '{}' for hashing: {}", rel, e)))?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        hasher.update([0u8]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_plugin_dir(dir: &Path, files: &[(&str, &str)]) {
        std::fs::create_dir_all(dir).unwrap();
        for (name, content) in files {
            let p = dir.join(name);
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(p, content).unwrap();
        }
    }

    #[tokio::test]
    async fn test_migration_done_roundtrip() {
        let storage = PluginStorage::test_storage();
        assert!(!migration_done(&storage).await.unwrap(), "初始未完成");
        set_migration_done(&storage).await.unwrap();
        assert!(migration_done(&storage).await.unwrap(), "置位后完成");
    }

    #[tokio::test]
    async fn test_approve_roundtrip_and_revoke() {
        let store = PluginApprovalStore::new(PluginStorage::test_storage());
        assert!(store.get("com.test.p").await.unwrap().is_none());

        store
            .approve("com.test.p", &["fs:read".to_string()], "abc123", "1.0.0")
            .await
            .unwrap();
        let approval = store.get("com.test.p").await.unwrap().expect("approved");
        assert_eq!(approval.approved_permissions, vec!["fs:read"]);
        assert_eq!(approval.content_hash, "abc123");
        assert_eq!(approval.version, "1.0.0");

        store.revoke("com.test.p").await.unwrap();
        assert!(store.get("com.test.p").await.unwrap().is_none());
    }

    /// 旧算法与能力仓新算法对同一目录必须给出不同摘要（帧格式不同）；
    /// 根级 `plugin.db` 只影响旧算法——新算法排除它，因此审批后写私有库
    /// 不会让审批失效（行为修复，由能力仓测试钉住核心语义）。
    #[test]
    fn test_legacy_hash_is_distinct_and_includes_plugin_db() {
        let tmp = tempfile::TempDir::new().unwrap();
        let dir = tmp.path().join("p");
        write_plugin_dir(
            &dir,
            &[
                ("plugin.json", r#"{"id":"com.test.p"}"#),
                ("dist/main.js", "console.log(1)"),
                ("plugin.db", "sqlite-bytes"),
            ],
        );

        let legacy_before = compute_dir_hash_legacy(&dir).unwrap();
        assert_ne!(
            legacy_before,
            compute_dir_hash(&dir).unwrap(),
            "新旧算法帧格式不同，同目录摘要不应相同"
        );

        // 旧算法把 plugin.db 计入：写库后摘要变化；新算法不变化。
        std::fs::write(dir.join("plugin.db"), "sqlite-bytes-v2").unwrap();
        assert_ne!(
            compute_dir_hash_legacy(&dir).unwrap(),
            legacy_before,
            "旧算法必须识别 plugin.db 变化（迁移识别依赖这一点）"
        );
        let approved = PluginApproval {
            approved_permissions: vec!["fs:read".to_string()],
            content_hash: compute_dir_hash(&dir).unwrap(),
            version: "1.0.0".to_string(),
            approved_at: "now".to_string(),
        };
        let (status, _) = verify_approval(Some(&approved), &dir).unwrap();
        assert_eq!(status, ApprovalStatus::Approved, "私有库写入不得让新审批失效");
    }

    #[test]
    fn test_effective_permissions_has_no_default_grant() {
        // 能力仓口径：未批准 / 未声明时无任何默认位（storage 也需显式声明）
        let requested = vec!["storage".to_string(), "fs:read".to_string()];
        let eff = effective_permissions(&requested, None, false);
        assert!(eff.is_empty(), "无审批记录时生效权限必须为空");
        let eff = effective_permissions(&requested, None, true);
        assert!(eff.contains("storage"), "受信来源按 manifest 全量");
    }
}
