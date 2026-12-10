//! Egress 持久层：宿主主库授权账本
//!
//! 策略（`plugin_auth_policies`）与授权记录（`plugin_auth_records`）落宿主主库，
//! 与桌面宿主同一账本形状；SQL、连接加固与锁由 `wasmnest-host-sqlite` 唯一实现，
//! 本模块只做 egress 语义到账本行的适配。
//!
//! ## 旧 JSON 一次性迁移
//!
//! 旧版把授权记忆与三档策略分别存 `egress_grants.json` / `egress_policy.json`。
//! 首次启动（`settings` 表标记未置位）把两份文件导入主库、置位标记并删除文件；
//! 导入逐条走「同目标同效果已存在即跳过」的幂等写，迁移中断后重试不会重复落账。
//! 标记写入与文件删除都在导入成功之后——失败时保留旧文件，下次启动重试。

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use wasmnest_host_api_core::auth::{AuthLedger, EditOutcome, LedgerRow};
use wasmnest_host_sqlite::{Database, SqliteAuthLedger};

use super::policy::{AuthRecordSource, AuthStrategy};
use super::{AUTH_EFFECT_ALLOW, AUTH_EFFECT_DENY, GRANTS_FILE, STRATEGY_FILE};

/// 授权记录的资源分区（与桌面同值）
pub(super) const NETWORK_RESOURCE: &str = "network";

/// 记录容量上限（与桌面 `AUTH_RECORDS_CAP` 同值；只拦新增行，不拦既有行合并）
const AUTH_RECORDS_CAP: usize = 500;

/// 旧 JSON 迁移完成标记（`settings` 表键）
const LEGACY_MIGRATION_MARKER: &str = "egress.legacy_json_migration";

/// Egress 持久层（主库授权账本）
pub(super) struct EgressStore {
    db: Arc<Mutex<Database>>,
    ledger: SqliteAuthLedger,
}

impl EgressStore {
    /// 绑定宿主主库连接（与其它域共用同一个 `Arc`，锁即同一把）
    pub(super) fn new(db: Arc<Mutex<Database>>) -> Self {
        Self {
            ledger: SqliteAuthLedger::new(Arc::clone(&db)),
            db,
        }
    }

    fn lock_db(&self) -> std::sync::MutexGuard<'_, Database> {
        self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    // ==================== 策略档位 ====================

    /// 读策略档位；库读失败按默认档（fail-safe：不猜成更宽松档位）
    pub(super) fn strategy(&self, plugin_id: &str) -> AuthStrategy {
        match self.ledger.read_strategy(plugin_id, NETWORK_RESOURCE) {
            Ok(Some(raw)) => AuthStrategy::parse(&raw),
            Ok(None) => AuthStrategy::Default,
            Err(e) => {
                tracing::error!(
                    plugin_id = %plugin_id,
                    error = %e,
                    "egress: read strategy from ledger failed; falling back to default"
                );
                AuthStrategy::Default
            }
        }
    }

    /// 写策略档位（upsert）；写失败显性记录，调用方不做内存回填
    pub(super) fn set_strategy(&self, plugin_id: &str, strategy: AuthStrategy) -> Result<(), String> {
        self.ledger
            .write_strategy(plugin_id, NETWORK_RESOURCE, strategy.as_str())
            .map_err(|e| e.to_string())
    }

    // ==================== 授权记录 ====================

    /// 某插件在 network 资源上的全部记录（判定 / 读模型共用）
    pub(super) fn records(&self, plugin_id: &str) -> Result<Vec<LedgerRow>, String> {
        self.ledger
            .records_for_match(plugin_id, NETWORK_RESOURCE)
            .map_err(|e| e.to_string())
    }

    /// 全部 network 记录（跨插件；读模型 / 撤销展示用）
    pub(super) fn all_records(&self) -> Result<Vec<(String, LedgerRow)>, String> {
        let db = self.lock_db();
        let mut stmt = db
            .conn()
            .prepare(
                "SELECT plugin_id, id, target, effect, ops, prefix_match, source, created_at \
                 FROM plugin_auth_records WHERE resource = ?1 ORDER BY plugin_id, created_at, id",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(rusqlite::params![NETWORK_RESOURCE], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, i64>(7)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        let mut records = Vec::new();
        for row in rows {
            let (plugin_id, id, target, effect, ops, prefix_match, source, created_at) =
                row.map_err(|e| e.to_string())?;
            let ops: Vec<String> = serde_json::from_str(&ops)
                .map_err(|e| format!("egress: authorization record ops is not a JSON array: {e}"))?;
            records.push((
                plugin_id,
                LedgerRow {
                    id,
                    target,
                    effect,
                    ops,
                    prefix_match: prefix_match != 0,
                    source,
                    created_at,
                },
            ));
        }
        Ok(records)
    }

    /// 落一条记录（allow / deny）；返回是否实际落账
    ///
    /// 同一 target + effect 已有行时只刷新来源与时间，不堆重复行；`user` 来源保留
    /// （用户确认比免询问自动放行更强）。新增 **allow** 行受 [`AUTH_RECORDS_CAP`]
    /// 约束；deny 行不受限——显式拒绝必须落地，容量丢弃只允许发生在 allow 方向
    /// （与桌面 `deny` 不接受容量上限的口径一致）。
    pub(super) fn record(
        &self,
        plugin_id: &str,
        target: &str,
        effect: &str,
        source: &str,
        prefix_match: bool,
    ) -> Result<bool, String> {
        let now = chrono::Utc::now().timestamp_millis();
        let deny = effect == AUTH_EFFECT_DENY;
        let outcome = self
            .ledger
            .edit_records(plugin_id, NETWORK_RESOURCE, target, &mut |session| {
                if let Some(row) = session.read(effect)? {
                    let next_source = if row.source == AuthRecordSource::User.as_str() {
                        row.source.clone()
                    } else {
                        source.to_string()
                    };
                    session.update(&LedgerRow {
                        source: next_source,
                        created_at: now,
                        ..row
                    })?;
                    return Ok(EditOutcome::Stored);
                }
                if !deny && session.count_all()? >= AUTH_RECORDS_CAP {
                    return Ok(EditOutcome::DroppedByCap);
                }
                session.insert(effect, &[], prefix_match, source, now)?;
                Ok(EditOutcome::Stored)
            })
            .map_err(|e| e.to_string())?;
        match outcome {
            EditOutcome::Stored => Ok(true),
            EditOutcome::DroppedByCap => {
                tracing::warn!(
                    plugin_id = %plugin_id,
                    target = %target,
                    cap = AUTH_RECORDS_CAP,
                    "egress: 授权记录已达容量上限，本次落账丢弃"
                );
                Ok(false)
            }
            EditOutcome::Removed(_) => Err("egress ledger: record 编辑会话返回 Removed".to_string()),
        }
    }

    /// 删除某目标的 allow + deny 记录；返回是否有行被删除
    pub(super) fn delete(&self, plugin_id: &str, target: &str) -> bool {
        let outcome = self
            .ledger
            .edit_records(plugin_id, NETWORK_RESOURCE, target, &mut |session| {
                let allow = session.delete(AUTH_EFFECT_ALLOW)?;
                let deny = session.delete(AUTH_EFFECT_DENY)?;
                Ok(EditOutcome::Removed(allow + deny))
            });
        match outcome {
            Ok(EditOutcome::Removed(removed)) => removed > 0,
            Ok(other) => {
                tracing::error!(?other, plugin_id = %plugin_id, "egress: unexpected ledger delete outcome");
                false
            }
            Err(e) => {
                tracing::error!(plugin_id = %plugin_id, error = %e, "egress: delete grant failed");
                false
            }
        }
    }

    /// 清空全部 network 授权记录（设置页「撤销全部」；策略保留）
    pub(super) fn revoke_all(&self) -> Result<(), String> {
        let db = self.lock_db();
        db.conn()
            .execute(
                "DELETE FROM plugin_auth_records WHERE resource = ?1",
                rusqlite::params![NETWORK_RESOURCE],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// 卸载清空：删该插件全部记录与策略，返回 `(records, policies)`
    pub(super) fn purge(&self, plugin_id: &str) -> Result<(usize, usize), String> {
        self.ledger.purge(plugin_id).map_err(|e| e.to_string())
    }

    // ==================== 旧 JSON 迁移 ====================

    /// 一次性迁移旧版 JSON：策略仍导入；旧 `egress_grants.json` 的 host 记录
    /// 是旧形状（无 scheme/port，无法安全转成 origin），**直接丢弃**并删除文件；
    /// 账本里既有的 host-only network 记录同时清除。新记录一律 origin 形态。
    ///
    /// 幂等：标记已置位时只清理残留文件。导入失败返回 `Err` 且不置位标记、
    /// 不删文件——下次启动重试（不静默丢策略）。
    pub(super) fn migrate_legacy(&self, app_data_dir: &Path) -> Result<(), String> {
        let done = self
            .lock_db()
            .get_setting(LEGACY_MIGRATION_MARKER)
            .map_err(|e| e.to_string())?;
        if done.as_deref() == Some("1") {
            Self::remove_legacy_files(app_data_dir);
            return Ok(());
        }

        let strategies = Self::read_legacy_strategies(app_data_dir);
        for (plugin_id, raw) in &strategies {
            self.set_strategy(plugin_id, AuthStrategy::parse(raw))?;
        }
        // 旧 host 记录（JSON 与可能已落库的行）整体作废：新账本只认 origin。
        let dropped = self.drop_legacy_host_records()?;

        self.lock_db()
            .set_setting(LEGACY_MIGRATION_MARKER, "1")
            .map_err(|e| e.to_string())?;
        Self::remove_legacy_files(app_data_dir);
        tracing::info!(
            strategies = strategies.len(),
            dropped_legacy_host_records = dropped,
            "egress: legacy json migrated (old host grants dropped; ledger is origin-only)"
        );
        Ok(())
    }

    /// 删除账本里旧版 host-only network 记录（target 不含 `://`）
    fn drop_legacy_host_records(&self) -> Result<usize, String> {
        let db = self.lock_db();
        db.conn()
            .execute(
                "DELETE FROM plugin_auth_records WHERE resource = ?1 AND instr(target, '://') = 0",
                rusqlite::params![NETWORK_RESOURCE],
            )
            .map_err(|e| e.to_string())
    }

    fn read_legacy_strategies(app_data_dir: &Path) -> HashMap<String, String> {
        let path = app_data_dir.join(STRATEGY_FILE);
        match std::fs::read_to_string(&path) {
            Ok(content) => match serde_json::from_str::<HashMap<String, String>>(&content) {
                Ok(map) => map,
                Err(e) => {
                    tracing::warn!(error = %e, path = %path.display(), "egress: strategy file malformed, nothing imported");
                    HashMap::new()
                }
            },
            Err(_) => HashMap::new(),
        }
    }

    fn remove_legacy_files(app_data_dir: &Path) {
        for name in [GRANTS_FILE, STRATEGY_FILE] {
            let path = app_data_dir.join(name);
            match std::fs::remove_file(&path) {
                Ok(()) => tracing::info!(path = %path.display(), "egress: legacy json file removed"),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => tracing::warn!(error = %e, path = %path.display(), "egress: remove legacy json failed"),
            }
        }
    }
}
