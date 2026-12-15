//! Egress 判定类型、授权策略（三档）、授权记忆与策略引擎（全局单例）
//!
//! 持久授权与策略落宿主主库（`plugin_auth_records` / `plugin_auth_policies`，
//! 与桌面同一账本形状，见 [`super::store`]）；会话级授权只存内存。判定顺序固定：
//! L1 桌面端目标 → L2 声明 → deny 记录 → 策略档 → allow 记录 → 询问用户。

use std::collections::HashSet;
use std::sync::Mutex;

use wasmnest_host_sqlite::Database;

use super::store::EgressStore;
use super::*;

// ==================== 判定结果与错误 ====================

/// 放行来源（日志/审计用）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrantSource {
    /// L1：桌面端目标
    L1Desktop,
    /// L2：宿主内置声明
    L2Builtin,
    /// L2：插件 preauthUrls 声明
    L2Plugin,
    /// L3：授权记忆（会话/持久）命中
    L3Memory,
}

/// 弹窗事务请求（调用方携带 request_id 发起；前端按 request_id 回执）
#[derive(Debug, Clone)]
pub struct ConsentRequest {
    /// 弹窗事务 id（复用调用方 request_id，随事件下发并回执）
    pub id: String,
    pub url: String,
    pub host: String,
    pub path: String,
    /// 调用方来源（宿主 useUpdateChecker / 插件 ai-chatbox 等）
    pub source: String,
}

/// Egress 拒绝错误（fail-closed；code 为错误码常量）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EgressError {
    pub code: &'static str,
    pub url: String,
}

impl EgressError {
    /// 未声明（任何声明/记忆均未命中）
    pub fn not_declared(url: &str) -> Self {
        Self {
            code: ERROR_URL_NOT_DECLARED,
            url: url.to_string(),
        }
    }

    /// 用户拒绝（弹窗 deny / 超时）
    pub fn denied(url: &str) -> Self {
        Self {
            code: ERROR_URL_DENIED,
            url: url.to_string(),
        }
    }
}

/// Egress 判定结果
#[derive(Debug)]
pub enum EgressDecision {
    /// 放行（记录来源）
    Allow(GrantSource),
    /// 需授权弹窗（调用方应发起 consent 流程；超时/拒绝 → Deny）
    NeedConsent(ConsentRequest),
    /// 拒绝（fail-closed；错误码见 EgressError.code）
    Deny(EgressError),
}

// ==================== 授权策略（三档） ====================

/// 授权策略档位（每插件 × network 资源；与桌面 `security::auth_policy::AuthStrategy` 同形）
///
/// 裁决要点：策略只回答一件事——遇到授权记录**未覆盖**的目标时，
/// 要不要问用户。它不是业务默认值（B5 不命中），是安全闸门（薄壳②）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthStrategy {
    /// 总是询问：跳过全部 allow 记录，每次判定都问（deny 记录仍优先）
    AlwaysAsk,
    /// 默认：记录命中即放行，未命中才问
    Default,
    /// 始终允许：不问直接放行，并以 `source='always_allow'` 落账（免询问也留痕）
    AlwaysAllow,
}

impl AuthStrategy {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AlwaysAsk => "always_ask",
            Self::Default => "default",
            Self::AlwaysAllow => "always_allow",
        }
    }

    /// 解析 wire 值；未知值返回 `None`（**写入面**用显性报错，不猜档位）
    ///
    /// 与读面 [`AuthStrategy::parse`] 的兜底方向相反：`always_allow` 手误成
    /// `always_allowed` 若被判成默认档存下去，用户看到的是「设置成功」而实际
    /// 档位没生效——策略界面骗人比报错严重得多。
    pub fn parse_wire(raw: &str) -> Option<Self> {
        match raw {
            "always_ask" => Some(Self::AlwaysAsk),
            "default" => Some(Self::Default),
            "always_allow" => Some(Self::AlwaysAllow),
            _ => None,
        }
    }

    /// 解析库值：**未知值一律回落 [`AuthStrategy::Default`]**
    ///
    /// fail-safe 方向的单点：不认识的档位绝不能等价于「免询问自动放行」，
    /// 也不能等价于「跳过记录」——两者都比默认档更宽松。取值词汇表只有
    /// [`AuthStrategy::parse_wire`] 一处，两处各拼一套必然漂移。
    pub fn parse(raw: &str) -> Self {
        Self::parse_wire(raw).unwrap_or(Self::Default)
    }
}

/// 档位本体（动作语义；副作用标志见 [`StrategyStep`] 字段）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    /// 总是询问：**跳过全部 allow 记录**，每次判定都问
    Ask,
    /// 默认：读 allow 记录，命中即放行，未命中才问
    ConsultRecords,
    /// 始终允许：免询问直接放行，并以 `source='always_allow'` 落账
    AutoAllow,
}

/// 策略层给出的下一步（档位 → 动作映射的**单点**；防回接锁目标）
///
/// struct 而非 unit enum：档位副作用（读不读 allow 记录、是否必须落
/// always_allow 审计）是随档位携带的一等字段，消费方无需在注释里记住义务——
/// `must_land_auto_allow()` 就在结构体上。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StrategyStep {
    tier: Tier,
    /// 判定时是否读 allow 记录（镜像：弹窗给不给「记住」；`Ask` 恒 false）
    reads_allow_records: bool,
    /// 是否必须落 always_allow 审计记录（`AutoAllow` 恒 true；审计是档位义务，
    /// 不是可选项——不留痕的管理界面在最高风险档上出现不可见空洞）
    must_land_auto_allow: bool,
}

impl StrategyStep {
    /// 档位 → 动作（**唯一**映射点）
    pub const fn of(strategy: AuthStrategy) -> Self {
        match strategy {
            AuthStrategy::AlwaysAsk => Self::ask(),
            AuthStrategy::Default => Self::consult_records(),
            AuthStrategy::AlwaysAllow => Self::auto_allow(),
        }
    }

    pub const fn ask() -> Self {
        Self {
            tier: Tier::Ask,
            reads_allow_records: false,
            must_land_auto_allow: false,
        }
    }

    pub const fn consult_records() -> Self {
        Self {
            tier: Tier::ConsultRecords,
            reads_allow_records: true,
            must_land_auto_allow: false,
        }
    }

    pub const fn auto_allow() -> Self {
        Self {
            tier: Tier::AutoAllow,
            reads_allow_records: false,
            must_land_auto_allow: true,
        }
    }

    /// 档位本体（match 分派用）
    pub const fn tier(&self) -> Tier {
        self.tier
    }

    /// 该步是否「读授权记录」——判定时读不读 allow 记录、询问层给不给「记住」
    ///
    /// 两者必须同向："总是询问"档既然跳过记录，就不能再让弹窗落一条以后不会被
    /// 读到的记录。`AutoAllow` 不读记录但**仍写审计**——读/写是两个独立义务。
    pub const fn reads_allow_records(self) -> bool {
        self.reads_allow_records
    }

    /// 是否必须落 always_allow 审计记录（`AutoAllow` 恒 true）
    pub const fn must_land_auto_allow(self) -> bool {
        self.must_land_auto_allow
    }

    /// 日志用的层名（排障要能一眼看出这次判定走的是哪一支）
    pub const fn as_str(self) -> &'static str {
        match self.tier {
            Tier::Ask => "always-ask",
            Tier::ConsultRecords => "default",
            Tier::AutoAllow => "always-allow",
        }
    }
}

/// 授权记录来源（写入口径的单点：来源取值只在这里拼）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthRecordSource {
    /// 用户在弹窗里确认并「记住」
    User,
    /// `always_allow` 档免询问自动放行（界面标「未经确认」）
    AlwaysAllow,
    /// 用户显式拒绝（弹窗「以后都拒绝」或管理界面撤销）
    UserDeny,
}

impl AuthRecordSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::AlwaysAllow => "always_allow",
            Self::UserDeny => "user_deny",
        }
    }
}

/// 记录效果取值（写入口径单点）
///
/// `deny` 记录优先于一切放行路径（含策略档位与 allow 记录）。
pub const AUTH_EFFECT_ALLOW: &str = "allow";
pub const AUTH_EFFECT_DENY: &str = "deny";

/// 一条授权记录（设置页展示 + 判定匹配；与桌面 `security::auth_policy::AuthRecord` 同形）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthRecord {
    /// 所属插件（`plugin:{id}` 归一化；`host` = 宿主调用）
    pub plugin_id: String,
    /// `allow` | `deny`
    pub effect: String,
    /// 归一化授权目标（持久 network 记录 = origin；会话级 = host，精确小写）
    pub target: String,
    /// 可选 path 前缀（None = 全部路径）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_prefix: Option<String>,
    /// `user` | `always_allow` | `user_deny`
    pub source: String,
    /// unix 秒
    pub created_at: u64,
}

// ==================== 授权记忆 ====================

/// 持久授权条目（旧版 `egress_grants.json` 的迁移读模型）
///
/// 字段演进兼容：旧文件只有 host/path_prefix/allowed_at，新字段一律 serde default。
/// 新写入不再生成该结构；迁移完成后会话级授权复用 `host` / `path_prefix` 字段，
/// 主库读模型把 origin（`scheme://host[:port][/path]`）填进 `host`。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PersistentGrant {
    /// 授权目标：会话级 = host（小写）；主库读模型 / 旧迁移 = origin
    pub host: String,
    /// 可选 path 前缀（None = 全部路径）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_prefix: Option<String>,
    /// 授权时间（unix 秒；设置页展示）
    pub allowed_at: u64,
    /// 所属插件（旧文件缺省 → 视为宿主全局授权，[`GRANT_PLUGIN_HOST`]）
    #[serde(default = "default_grant_plugin_host")]
    pub plugin_id: String,
    /// `allow` | `deny`（旧文件缺省 → allow）
    #[serde(default = "default_grant_effect_allow")]
    pub effect: String,
    /// 记录来源（旧文件缺省 → user）
    #[serde(default = "default_grant_source_user")]
    pub source: String,
}

/// 宿主全局调用方（`http_request` kind=external 的 `source="host"`；无策略档位）
pub(super) const GRANT_PLUGIN_HOST: &str = "host";

fn default_grant_plugin_host() -> String {
    GRANT_PLUGIN_HOST.to_string()
}
fn default_grant_effect_allow() -> String {
    AUTH_EFFECT_ALLOW.to_string()
}
fn default_grant_source_user() -> String {
    AuthRecordSource::User.as_str().to_string()
}

/// 前端弹窗回执
#[derive(Debug, Clone, Copy)]
pub struct ConsentVerdict {
    pub allow: bool,
    /// 用户勾选「不再询问」→ 持久记忆
    pub persist: bool,
    /// 用户勾选「以后都拒绝」→ 落 deny 记录（fail-safe：显式拒绝优先于一切）
    pub deny: bool,
}

// ==================== 批量授权 ====================

/// 批量授权弹窗事件名（与桌面 `NETWORK_AUTH_BATCH_REQUEST_EVENT` 逐字一致）
pub const BATCH_CONSENT_EVENT: &str = "plugin:network-auth-batch-request";

/// 批量弹窗的三种裁决（与桌面 `NetworkBatchDecision` 同语义）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchConsentDecision {
    /// 全部允许（逐 origin 落 user allow 记录）
    Allow,
    /// 本次全部拒绝（不落账）
    Deny,
    /// 全部拒绝并落 deny 记录（以后都拒绝）
    DenyAlways,
}

impl BatchConsentDecision {
    /// 解析前端回执的稳定取值；未知值返回 `None`（写入面不猜）
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "allow" => Some(Self::Allow),
            "deny" => Some(Self::Deny),
            "deny_always" => Some(Self::DenyAlways),
            _ => None,
        }
    }
}

/// 批量裁决来源（与能力域 `BatchAuthSource` 词汇逐字一致）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchAuthSource {
    /// 命中既有免询问授权（持久 / 会话 allow 记录 / 桌面目标 / 宿主或插件声明）
    Record,
    /// 策略档位为「始终允许」，免询问放行并留痕
    AlwaysAllow,
    /// 本次用户允许（已按 origin 落账）
    User,
    /// 命中既有 deny 记录，未询问
    DenyRecord,
    /// 用户本次拒绝，不落账
    UserDenied,
    /// 用户选择「以后都拒绝」，已落 deny 记录
    UserDeniedAlways,
}

impl BatchAuthSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Record => "record",
            Self::AlwaysAllow => "always-allow",
            Self::User => "user",
            Self::DenyRecord => "deny-record",
            Self::UserDenied => "user-denied",
            Self::UserDeniedAlways => "user-denied-always",
        }
    }
}

/// 单个 URL 的批量裁决
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BatchOutcomeVerdict {
    /// 放行
    Allowed { origin: String, source: BatchAuthSource },
    /// 拒绝
    Denied { origin: String, source: BatchAuthSource },
}

impl BatchOutcomeVerdict {
    /// 是否放行
    pub fn is_allowed(&self) -> bool {
        matches!(self, Self::Allowed { .. })
    }
}

/// 批量授权结果（入口只询问、不发请求）
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BatchOutcome {
    /// 完成批量裁决（逐项结果与入参等长且同序）
    Verdicts {
        verdicts: Vec<BatchOutcomeVerdict>,
        dropped_records: usize,
    },
    /// 当前策略为「总是询问」，批量提前询问与该档语义冲突
    AlwaysAsk,
    /// 无弹窗通道（无头 / 事件投递失败）
    Unavailable(String),
    /// 授权记录读取失败，无法判定
    StoreFailed(String),
    /// 其他宿主内部错误
    Internal(String),
}

/// 批量询问应答（内部等待值）
#[derive(Debug, Clone, Copy)]
struct BatchReply {
    decision: BatchConsentDecision,
}

/// 某条持久/会话记录的 target 是否覆盖该 URL
///
/// 持久记录 target 是否覆盖该 URL
///
/// 持久记录统一为 origin 形态（`scheme://host[:port][/path]`，与桌面 network
/// 账本同形）：scheme + host + 端口精确匹配，target 自带 path 时按前缀。
/// 旧版 host-only 记录（不含 `://`）一律不匹配——它们已在迁移时清除，不再兼容。
pub(super) fn record_covers(target: &str, url: &LiteUrl) -> bool {
    let Some((scheme, authority)) = target.split_once("://") else {
        return false;
    };
    let (host_port, path_prefix) = match authority.find('/') {
        Some(i) => (&authority[..i], Some(&authority[i..])),
        None => (authority, None),
    };
    let (host, port) = split_host_port(host_port);
    if !scheme.eq_ignore_ascii_case(&url.scheme) || host != url.host || port != url.port {
        return false;
    }
    match path_prefix {
        Some(prefix) => url.path.starts_with(prefix),
        None => true,
    }
}

/// 拆 `host[:port]`（IPv6 带方括号；无端口 = None）
fn split_host_port(authority: &str) -> (String, Option<u16>) {
    if let Some(rest) = authority.strip_prefix('[') {
        if let Some((host, tail)) = rest.split_once(']') {
            let port = tail.strip_prefix(':').and_then(|p| p.parse::<u16>().ok());
            return (host.to_ascii_lowercase(), port);
        }
    }
    match authority.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => {
            (host.to_ascii_lowercase(), port.parse::<u16>().ok())
        }
        _ => (authority.to_ascii_lowercase(), None),
    }
}

/// URL → 归一化 origin（不含 path / query / userinfo；IPv6 带方括号）
pub(super) fn origin_of(url: &LiteUrl) -> String {
    let host = if url.host.contains(':') {
        format!("[{}]", url.host)
    } else {
        url.host.clone()
    };
    match url.port {
        Some(port) => format!("{}://{}:{}", url.scheme, host, port),
        None => format!("{}://{}", url.scheme, host),
    }
}

/// 调用方来源 → 策略/记录归属（`plugin:{id}` 保留前缀；宿主来源归一为 "host"）
fn strategy_owner(source: &str) -> &str {
    if source.starts_with("plugin:") {
        source
    } else {
        GRANT_PLUGIN_HOST
    }
}

// ==================== Egress 策略引擎 ====================

/// Egress 策略引擎（全局单例；Rust 端裁决）
pub struct EgressPolicy {
    /// L1：桌面端目标 host:port 集合（连接模块注入；probe/connect 时 add）
    desktop_targets: StdRwLock<HashSet<(String, u16)>>,
    /// L2：插件 preauthUrls 声明（plugin_id → 模式列表；插件卸载时移除）
    plugin_patterns: StdRwLock<HashMap<String, Vec<UrlPattern>>>,
    /// L3：会话级授权（本次连接有效，连接断开/撤销时清空）
    session_grants: StdRwLock<Vec<PersistentGrant>>,
    /// 主库授权账本（init 时注入；缺席 = 未初始化，判定只认会话记录）
    store: StdRwLock<Option<Arc<EgressStore>>>,
    /// 弹窗桥：request_id → 前端回执通道
    pending_consents: tokio::sync::Mutex<HashMap<String, tokio::sync::oneshot::Sender<ConsentVerdict>>>,
    /// 批量弹窗桥：request_id → 前端批量回执通道
    pending_batch_consents: tokio::sync::Mutex<HashMap<String, tokio::sync::oneshot::Sender<BatchConsentDecision>>>,
}

impl EgressPolicy {
    fn new() -> Self {
        Self {
            desktop_targets: StdRwLock::new(HashSet::new()),
            plugin_patterns: StdRwLock::new(HashMap::new()),
            session_grants: StdRwLock::new(Vec::new()),
            store: StdRwLock::new(None),
            pending_consents: tokio::sync::Mutex::new(HashMap::new()),
            pending_batch_consents: tokio::sync::Mutex::new(HashMap::new()),
        }
    }

    fn store(&self) -> Option<Arc<EgressStore>> {
        self.store.read().unwrap().clone()
    }

    /// 注入主库账本（初始化 / 测试；重复注入以后者为准）
    pub(super) fn set_store(&self, store: Arc<EgressStore>) {
        *self.store.write().unwrap() = Some(store);
    }

    // ---------- L1：桌面端目标注入 ----------

    /// 归一化 host：URL 解析器会把 IPv6 的方括号剥掉（`http://[fe80::1]:port` → host
    /// `fe80::1`），而声明侧拿到的发现地址带方括号。两侧不归一化会导致
    /// 「已声明却仍被拒」（实测 `EXTERNAL_URL_NOT_DECLARED`），故统一去方括号。
    fn normalize_desktop_host(host: &str) -> String {
        let trimmed = host.trim();
        let unbracketed = trimmed
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .unwrap_or(trimmed);
        unbracketed.to_lowercase()
    }

    /// 注入/更新桌面端目标 host:port（setApiBaseUrl / probe / ws_connect 时调用）。
    /// 集合式维护：probe 阶段（ws_connect 前）也可放行，解决 httpProbe 时序。
    pub fn add_desktop_target(&self, host: &str, port: u16) {
        self.desktop_targets
            .write()
            .unwrap()
            .insert((Self::normalize_desktop_host(host), port));
        tracing::debug!(host = %host, port = %port, "egress: desktop target registered");
    }

    /// 清空桌面端目标（断开/重置连接时调用）
    pub fn clear_desktop_targets(&self) {
        self.desktop_targets.write().unwrap().clear();
    }

    /// 是否命中 L1 桌面端目标（http_request kind=desktop 校验用；
    /// port 缺省不命中——桌面端 HTTP 服务必有自定义端口）
    pub fn is_desktop_target(&self, host: &str, port: Option<u16>) -> bool {
        match port {
            Some(p) => self
                .desktop_targets
                .read()
                .unwrap()
                .contains(&(Self::normalize_desktop_host(host), p)),
            None => false,
        }
    }

    // ---------- L2：插件声明注册 ----------

    /// 注册插件 preauthUrls 声明（插件加载时调用；失败模式静默跳过非法项）
    pub fn register_plugin_urls(&self, plugin_id: &str, patterns: &[String]) {
        let parsed: Vec<UrlPattern> = patterns.iter().filter_map(|p| UrlPattern::parse(p)).collect();
        tracing::info!(
            plugin_id = %plugin_id,
            declared = %patterns.len(),
            parsed = %parsed.len(),
            "egress: plugin url declarations registered"
        );
        self.plugin_patterns
            .write()
            .unwrap()
            .insert(plugin_id.to_string(), parsed);
    }

    /// 移除插件声明（插件卸载时调用）
    pub fn unregister_plugin_urls(&self, plugin_id: &str) {
        self.plugin_patterns.write().unwrap().remove(plugin_id);
        tracing::debug!(plugin_id = %plugin_id, "egress: plugin url declarations removed");
    }

    // ---------- 三档策略（每插件 × network） ----------

    /// 读取插件策略档位（缺省 = 默认档；未识别的库值回落默认档，fail-safe）
    pub fn strategy_for(&self, plugin_id: &str) -> AuthStrategy {
        match self.store() {
            Some(store) => store.strategy(plugin_id),
            None => AuthStrategy::Default,
        }
    }

    /// 设置插件策略档位（写入面：未知值显性报错，不猜档位——见 [`AuthStrategy::parse_wire`]）
    pub fn set_plugin_strategy(&self, plugin_id: &str, strategy: AuthStrategy) {
        let Some(store) = self.store() else {
            tracing::error!(plugin_id = %plugin_id, "egress: strategy store not initialized");
            return;
        };
        if let Err(e) = store.set_strategy(plugin_id, strategy) {
            tracing::error!(plugin_id = %plugin_id, error = %e, "egress: save strategy failed");
            return;
        }
        tracing::info!(
            plugin_id = %plugin_id,
            strategy = %strategy.as_str(),
            "egress: plugin strategy updated"
        );
    }

    /// 卸载插件：清策略 + 清记录（重装即全新授权）
    pub fn purge_plugin(&self, plugin_id: &str) {
        if let Some(store) = self.store() {
            match store.purge(plugin_id) {
                Ok((records, policies)) => tracing::info!(
                    plugin_id = %plugin_id,
                    records = records,
                    policies = policies,
                    "egress: plugin strategy and records purged"
                ),
                Err(e) => tracing::error!(plugin_id = %plugin_id, error = %e, "egress: purge plugin failed"),
            }
        }
        self.session_grants
            .write()
            .unwrap()
            .retain(|g| g.plugin_id != plugin_id);
        self.unregister_plugin_urls(plugin_id);
    }

    // ---------- L3：授权记忆（allow / deny 记录） ----------

    /// 会话记录命中判定（host / origin + 可选 path 前缀；只匹配指定 effect）
    ///
    /// 会话记录正常以 host 形态写入；这里同时兼容 origin 形态
    /// （`scheme://host[:port]`），避免调用方把询问目标直接写进会话记录后出现
    /// 「写了但永远匹配不上」的静默失效。
    fn session_record_hit(&self, url: &LiteUrl, plugin_id: &str, effect: &str) -> bool {
        self.session_grants.read().unwrap().iter().any(|g| {
            let path_hit = match &g.path_prefix {
                Some(prefix) => url.path.starts_with(prefix),
                None => true,
            };
            g.effect == effect
                && g.plugin_id == plugin_id
                && path_hit
                && (g.host.eq_ignore_ascii_case(&url.host) || record_covers(&g.host, url))
        })
    }

    /// 持久记录命中判定（主库账本；读失败按未命中——fail-closed，会触发询问）
    fn persistent_record_hit(&self, url: &LiteUrl, plugin_id: &str, effect: &str) -> bool {
        let Some(store) = self.store() else {
            return false;
        };
        match store.records(plugin_id) {
            Ok(rows) => rows
                .iter()
                .any(|row| row.effect == effect && record_covers(&row.target, url)),
            Err(e) => {
                tracing::error!(
                    plugin_id = %plugin_id,
                    error = %e,
                    "egress: read authorization records failed; treating as not granted"
                );
                false
            }
        }
    }

    /// 记录命中判定（会话 + 持久；只匹配指定 effect）
    fn record_hit(&self, url: &LiteUrl, plugin_id: &str, effect: &str) -> bool {
        self.session_record_hit(url, plugin_id, effect) || self.persistent_record_hit(url, plugin_id, effect)
    }

    /// 记忆授权（L3 命中后调用）：persist=true 落主库（「不再询问」），否则会话级。
    ///
    /// `host` 的形态由调用方按 `persist` 选择：持久记录传 origin
    /// （`scheme://host[:port]`，与桌面 network 账本同形；路径前缀由本函数拼接），
    /// 会话记录传 host（URL 解析器已归一的小写 host）。会话匹配同时兼容两种形态。
    /// `source`：`user` | `always_allow` | `user_deny`（写入口径单点）。
    pub(super) fn record_grant(
        &self,
        host: &str,
        path_prefix: Option<String>,
        persist: bool,
        plugin_id: &str,
        effect: &str,
        source: AuthRecordSource,
    ) {
        if persist {
            let Some(store) = self.store() else {
                tracing::error!(
                    host = %host,
                    plugin_id = %plugin_id,
                    "egress: grant store not initialized; persistent grant dropped"
                );
                return;
            };
            let (target, prefix_match) = match &path_prefix {
                Some(prefix) => (format!("{host}{prefix}"), true),
                None => (host.to_string(), false),
            };
            match store.record(plugin_id, &target, effect, source.as_str(), prefix_match) {
                Ok(true) => tracing::info!(
                    host = %host,
                    plugin_id = %plugin_id,
                    effect = %effect,
                    source = %source.as_str(),
                    "egress: persistent grant landed"
                ),
                Ok(false) => tracing::warn!(
                    host = %host,
                    plugin_id = %plugin_id,
                    effect = %effect,
                    source = %source.as_str(),
                    "egress: persistent grant dropped by authorization record cap"
                ),
                Err(e) => {
                    tracing::error!(host = %host, plugin_id = %plugin_id, error = %e, "egress: record grant failed")
                }
            }
            return;
        }

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let grant = PersistentGrant {
            host: host.to_string(),
            path_prefix,
            allowed_at: now,
            plugin_id: plugin_id.to_string(),
            effect: effect.to_string(),
            source: source.as_str().to_string(),
        };
        // 会话记录按完整维度保存：同 host 的不同 path 前缀 / effect / 插件
        // 各自独立，不能以 host 为 key 互相覆盖（deny 与 allow 必须共存才
        // 能维持「拒绝优先」判定）。
        let mut grants = self.session_grants.write().unwrap();
        grants.retain(|g| {
            !(g.host == grant.host
                && g.path_prefix == grant.path_prefix
                && g.plugin_id == grant.plugin_id
                && g.effect == grant.effect)
        });
        grants.push(grant);
    }

    /// 撤销全部授权（设置页「撤销」；清会话 + 清主库 network 记录）
    pub fn revoke_all_grants(&self) {
        self.session_grants.write().unwrap().clear();
        if let Some(store) = self.store() {
            if let Err(e) = store.revoke_all() {
                tracing::error!(error = %e, "egress: revoke all grants failed");
            }
        }
        tracing::info!("egress: all grants revoked");
    }

    /// 撤销单条记录（设置页逐条撤销；deny 与 allow 都可移除）
    pub fn revoke_grant(&self, host: &str, plugin_id: &str) -> bool {
        let removed_persistent = self.store().map(|store| store.delete(plugin_id, host)).unwrap_or(false);
        let mut removed_session = false;
        {
            let mut grants = self.session_grants.write().unwrap();
            if grants.iter().any(|g| g.host == host && g.plugin_id == plugin_id) {
                grants.retain(|g| !(g.host == host && g.plugin_id == plugin_id));
                removed_session = true;
            }
        }
        tracing::info!(host = %host, plugin_id = %plugin_id, "egress: grant revoked");
        removed_persistent || removed_session
    }

    /// 列出全部授权（会话 + 主库持久；设置页展示）
    pub fn list_grants(&self) -> Vec<PersistentGrant> {
        let mut grants: Vec<PersistentGrant> = self.session_grants.read().unwrap().clone();
        if let Some(store) = self.store() {
            match store.all_records() {
                Ok(rows) => grants.extend(rows.into_iter().map(|(plugin_id, row)| PersistentGrant {
                    host: row.target,
                    path_prefix: None,
                    // 账本 created_at 是毫秒；PersistentGrant.allowed_at 是 unix 秒
                    allowed_at: row.created_at.max(0) as u64 / 1000,
                    plugin_id,
                    effect: row.effect,
                    source: row.source,
                })),
                Err(e) => tracing::error!(error = %e, "egress: list grants from ledger failed"),
            }
        }
        grants
    }

    /// 列出全部授权记录（会话 + 持久；设置页展示，含来源/效果/插件维度）
    pub fn list_records(&self) -> Vec<AuthRecord> {
        let mut records: Vec<AuthRecord> = self
            .session_grants
            .read()
            .unwrap()
            .iter()
            .map(|g| AuthRecord {
                plugin_id: g.plugin_id.clone(),
                effect: g.effect.clone(),
                target: g.host.clone(),
                path_prefix: g.path_prefix.clone(),
                source: g.source.clone(),
                created_at: g.allowed_at,
            })
            .collect();
        if let Some(store) = self.store() {
            match store.all_records() {
                Ok(rows) => records.extend(rows.into_iter().map(|(plugin_id, row)| AuthRecord {
                    plugin_id,
                    effect: row.effect,
                    target: row.target,
                    path_prefix: None,
                    source: row.source,
                    // 账本 created_at 是毫秒；AuthRecord.created_at 是 unix 秒
                    created_at: row.created_at.max(0) as u64 / 1000,
                })),
                Err(e) => tracing::error!(error = %e, "egress: list records from ledger failed"),
            }
        }
        // 稳定排序：插件 → 时间（设置页展示顺序稳定，不依赖 HashMap 遍历序）
        records.sort_by(|a, b| a.plugin_id.cmp(&b.plugin_id).then(a.created_at.cmp(&b.created_at)));
        records
    }

    // ---------- 弹窗桥 ----------

    /// 发起授权弹窗并等待前端回执（超时视为拒绝，fail-closed）。
    /// 调用方（http_request / 插件 host_http_fetch）传入自己的 request_id。
    pub async fn request_consent(&self, app: &tauri::AppHandle, request: ConsentRequest) -> Result<bool> {
        use tauri::Emitter;
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.pending_consents.lock().await.insert(request.id.clone(), tx);
        let payload = serde_json::json!({
            "request_id": request.id,
            "url": request.url,
            "host": request.host,
            "path": request.path,
            "source": request.source,
        });
        if let Err(e) = app.emit("egress_consent_request", payload) {
            // 事件没发出去 = 前端永远不会回执：必须立刻摘掉本次 oneshot，
            // 否则 pending_consents 随每次重试累积（长生命周期 map 泄漏）。
            self.pending_consents.lock().await.remove(&request.id);
            return Err(AppError::Egress(format!("egress consent emit failed: {e}")));
        }
        tracing::info!(
            request_id = %request.id,
            host = %request.host,
            source = %request.source,
            "egress: consent requested"
        );
        // 持久记录按 origin 落账（scheme + host + 端口），与桌面 network 记录同形；
        // URL 不可解析时退回 host（本次判定已在上游解析成功，兜底只为形状完整）。
        // 会话记录只认 host（与 `session_record_hit` 同形），因此按回执的
        // `persist` 选择目标形状——不能把 origin 写进会话记录后永远匹配不上。
        let persistent_target = parse_url_lite(&request.url)
            .map(|url| origin_of(&url))
            .unwrap_or_else(|| request.host.clone());
        match tokio::time::timeout(CONSENT_TIMEOUT, rx).await {
            Ok(Ok(verdict)) => {
                if verdict.allow {
                    let target = if verdict.persist {
                        persistent_target
                    } else {
                        request.host.clone()
                    };
                    self.record_grant(
                        &target,
                        None,
                        verdict.persist,
                        &request.source,
                        AUTH_EFFECT_ALLOW,
                        AuthRecordSource::User,
                    );
                    Ok(true)
                } else if verdict.deny {
                    // 用户显式「以后都拒绝」→ 落 deny 记录（fail-safe：deny 优先于一切放行）
                    self.record_grant(
                        &persistent_target,
                        None,
                        true,
                        &request.source,
                        AUTH_EFFECT_DENY,
                        AuthRecordSource::UserDeny,
                    );
                    tracing::warn!(request_id = %request.id, "egress: consent denied by user (persistent deny)");
                    Ok(false)
                } else {
                    tracing::warn!(request_id = %request.id, "egress: consent denied by user");
                    Ok(false)
                }
            }
            Ok(Err(_)) | Err(_) => {
                // 通道断 / 超时 → 拒绝 + 清理，防 map 膨胀
                self.pending_consents.lock().await.remove(&request.id);
                tracing::warn!(request_id = %request.id, "egress: consent timeout or channel closed");
                Ok(false)
            }
        }
    }

    /// 前端回执（egress_consent_resolve 命令调用）；request_id 不存在返回 false
    pub async fn resolve_consent(&self, request_id: &str, allow: bool, persist: bool, deny: bool) -> bool {
        let mut pending = self.pending_consents.lock().await;
        match pending.remove(request_id) {
            Some(tx) => {
                let _ = tx.send(ConsentVerdict { allow, persist, deny });
                true
            }
            None => false,
        }
    }

    // ---------- 核心判定 ----------

    /// 判定管线（同步，固定顺序）：
    ///
    /// ```text
    /// 0. manifest 声明门（权限位）      —— 资源侧（host_impl/http.rs 已先于本函数执行）
    /// 1. L1 桌面端目标                   —— 固定层（优先于策略档位）
    /// 2. L2 声明（宿主内置 + 插件 preauthUrls）—— 固定层
    /// 3. 硬拒绝记录命中                  —— deny 优先于一切放行路径
    /// 4. 策略层（三档；实时读取）        —— 本模块 StrategyStep::of
    /// 5. allow 记录命中（仅默认档读）     —— 总是询问档已跳过
    /// 6. 询问用户                         —— 未命中 → NeedConsent（fail-closed）
    /// ```
    ///
    /// `source`：调用方来源描述（宿主 useUpdateChecker / 插件 `plugin:{id}` 等）。
    /// 插件来源按 `plugin:` 前缀取策略档位；宿主来源恒默认档（L2 固定层已覆盖其主流）。
    pub fn decide(&self, url: &str, source: &str) -> EgressDecision {
        let parsed = match parse_url_lite(url) {
            Some(p) => p,
            None => {
                return EgressDecision::Deny(EgressError::not_declared(url));
            }
        };

        // 第 1 步：L1 桌面端目标（配对/会话内，无需声明）
        {
            let targets = self.desktop_targets.read().unwrap();
            if let Some(port) = parsed.port {
                if targets.contains(&(parsed.host.clone(), port)) {
                    return EgressDecision::Allow(GrantSource::L1Desktop);
                }
            }
        }

        // 第 2 步：L2 宿主内置声明
        let builtin_hit = HOST_BUILTIN_URL_PATTERNS
            .iter()
            .filter_map(|p| UrlPattern::parse(p))
            .any(|p| p.matches(&parsed));
        if builtin_hit {
            return EgressDecision::Allow(GrantSource::L2Builtin);
        }

        // 第 2 步：L2 插件 preauthUrls 声明（**只认调用方自己的声明**）
        //
        // 声明是插件对自己的授权，不是全局白名单：任意插件 A 声明某域名后，
        // 插件 B / 宿主来源同域名请求都命中 L2 就等于让 A 替 B 放行，最小权限
        // 与「授权主体绑定」双失效。宿主来源（host / useUpdateChecker 等）没有
        // 插件 id，不享受任何插件声明。
        let plugin_hit = source
            .strip_prefix("plugin:")
            .and_then(|id| self.plugin_patterns.read().unwrap().get(id).cloned())
            .map(|patterns| patterns.iter().any(|p| p.matches(&parsed)))
            .unwrap_or(false);
        if plugin_hit {
            return EgressDecision::Allow(GrantSource::L2Plugin);
        }

        // 策略归属：`plugin:{id}` 来源保留完整前缀（记录/档位存储口径 = 带 `plugin:` 前缀，
        // 见 record_grant / set_plugin_strategy）；其余（host / useUpdateChecker）归一为
        // GRANT_PLUGIN_HOST（宿主全局记录以 "host" 存储）
        let plugin_id = strategy_owner(source);

        // 第 3 步：硬拒绝记录优先于一切放行路径
        if self.record_hit(&parsed, plugin_id, AUTH_EFFECT_DENY) {
            tracing::info!(
                plugin_id = %plugin_id,
                host = %parsed.host,
                "egress: deny record hit, not prompting"
            );
            return EgressDecision::Deny(EgressError::denied(url));
        }

        // 第 4 步：策略层（三档；实时读取）
        let step = StrategyStep::of(self.strategy_for(plugin_id));
        match step.tier() {
            // 始终允许：免询问放行 + 以 `source='always_allow'` 落账（审计是档位义务）
            Tier::AutoAllow => {
                debug_assert!(step.must_land_auto_allow(), "AutoAllow 档位字段丢失审计义务");
                self.record_grant(
                    &origin_of(&parsed),
                    None,
                    true,
                    plugin_id,
                    AUTH_EFFECT_ALLOW,
                    AuthRecordSource::AlwaysAllow,
                );
                return EgressDecision::Allow(GrantSource::L3Memory);
            }
            // 总是询问：跳过全部 allow 记录直接进询问
            Tier::Ask => {
                tracing::debug!(
                    plugin_id = %plugin_id,
                    host = %parsed.host,
                    "egress: always-ask tier, skipping allow records"
                );
            }
            Tier::ConsultRecords => {}
        }

        // 第 5 步：allow 记录命中（**仅默认档读记录**——总是询问在此之前已跳过）
        if step.reads_allow_records() && self.record_hit(&parsed, plugin_id, AUTH_EFFECT_ALLOW) {
            return EgressDecision::Allow(GrantSource::L3Memory);
        }

        // 第 6 步：未命中 → 需弹窗（fail-closed：调用方不弹则拒绝）
        EgressDecision::NeedConsent(ConsentRequest {
            id: String::new(), // 调用方填充 request_id
            url: url.to_string(),
            host: parsed.host,
            path: parsed.path,
            source: source.to_string(),
        })
    }

    // ---------- 批量授权 ----------

    /// 单 URL 判定链的 L1 / L2 免询问前缀（批量与单 URL 同源）
    ///
    /// 顺序与 [`Self::decide`] 一致：L1 桌面目标 → L2 宿主内置声明 → L2 插件声明。
    /// 这些目标本来就不会进入授权询问；批量入口若漏掉它们，已声明 URL 会被
    /// 无谓地弹窗，用户拒绝后应用会放弃本应自动放行的目标。
    pub(super) fn pre_consent_allow(&self, url: &LiteUrl, source: &str) -> bool {
        // L1：桌面端目标（配对 / 会话内）
        if let Some(port) = url.port {
            if self.desktop_targets.read().unwrap().contains(&(url.host.clone(), port)) {
                return true;
            }
        }
        // L2：宿主内置声明
        if HOST_BUILTIN_URL_PATTERNS
            .iter()
            .filter_map(|p| UrlPattern::parse(p))
            .any(|p| p.matches(url))
        {
            return true;
        }
        // L2：插件 preauthUrls 声明（只认调用方自己的声明）
        source
            .strip_prefix("plugin:")
            .and_then(|id| self.plugin_patterns.read().unwrap().get(id).cloned())
            .map(|patterns| patterns.iter().any(|p| p.matches(url)))
            .unwrap_or(false)
    }

    /// 批量出站授权提前询问（只询问、不发请求）
    ///
    /// 与单 URL 判定同源：L1/L2 放行、deny 记录优先、策略档与 allow 记录；未决
    /// origin 去重后进入**一次**弹窗，应答按 origin 逐条落账。与单 URL 的差异：
    /// 「总是询问」档整体返回 [`BatchOutcome::AlwaysAsk`]（批量与该档「每次都问」
    /// 语义冲突）；无弹窗通道返回 [`BatchOutcome::Unavailable`]（不静默降级）。
    ///
    /// 返回的逐项裁决与 `urls` **等长且同序**；批量入口本身不发放越过 `fetch`
    /// 判定链的通行证，实际出站仍逐次经过完整判定。
    pub async fn authorize_batch(&self, app: &tauri::AppHandle, urls: &[String], source: &str) -> BatchOutcome {
        let mut parsed = Vec::with_capacity(urls.len());
        for url in urls {
            let Some(target) = parse_url_lite(url) else {
                return BatchOutcome::Internal("网络批量授权：URL 不可归一化，已拒绝".to_string());
            };
            parsed.push(target);
        }
        if parsed.is_empty() {
            return BatchOutcome::Verdicts {
                verdicts: Vec::new(),
                dropped_records: 0,
            };
        }

        let plugin_id = strategy_owner(source);
        let rows = match self.store() {
            Some(store) => match store.records(plugin_id) {
                Ok(rows) => rows,
                Err(e) => return BatchOutcome::StoreFailed(e),
            },
            None => return BatchOutcome::StoreFailed("egress: authorization ledger unavailable".to_string()),
        };
        let strategy = self.strategy_for(plugin_id);
        let tier = StrategyStep::of(strategy).tier();
        if matches!(tier, Tier::Ask) {
            tracing::info!(
                plugin_id = %plugin_id,
                count = parsed.len(),
                "egress: always-ask tier does not support batch pre-consent"
            );
            return BatchOutcome::AlwaysAsk;
        }

        let mut verdicts: Vec<Option<BatchOutcomeVerdict>> = vec![None; parsed.len()];
        let mut pending: Vec<String> = Vec::new();
        let mut pending_seen: HashSet<String> = HashSet::new();

        for (index, url) in parsed.iter().enumerate() {
            let origin = origin_of(url);
            // L1/L2 免询问放行（与单 URL 判定同源）：批量只回传「是否已授权」，
            // BatchAuthSource::Record 在批量面覆盖既有记录 / L1 / L2 三种来源，
            // wire 取值不变，应用侧无需改解析。
            if self.pre_consent_allow(url, source) {
                verdicts[index] = Some(BatchOutcomeVerdict::Allowed {
                    origin,
                    source: BatchAuthSource::Record,
                });
                continue;
            }
            // 第 1 步：硬拒绝记录（L1/L2 已在前一步放行，与单 URL 顺序一致）
            if rows
                .iter()
                .any(|row| row.effect == AUTH_EFFECT_DENY && record_covers(&row.target, url))
            {
                verdicts[index] = Some(BatchOutcomeVerdict::Denied {
                    origin,
                    source: BatchAuthSource::DenyRecord,
                });
                continue;
            }

            match tier {
                // 第 2 步：「始终允许」免询问放行 + 留痕（不询问）
                Tier::AutoAllow => {
                    let landed = self
                        .store()
                        .map(|store| store.record(plugin_id, &origin, AUTH_EFFECT_ALLOW, "always_allow", false))
                        .transpose();
                    match landed {
                        Ok(Some(false)) => {
                            // 容量上限丢弃：放行方向不变（与桌面一致）
                        }
                        Ok(_) => {}
                        Err(e) => tracing::warn!(
                            plugin_id = %plugin_id,
                            origin = %origin,
                            error = %e,
                            "egress: always-allow batch landing failed (allow decision unchanged)"
                        ),
                    }
                    verdicts[index] = Some(BatchOutcomeVerdict::Allowed {
                        origin,
                        source: BatchAuthSource::AlwaysAllow,
                    });
                }
                // 第 3 步：默认档读 allow 记录；未命中进入批量询问（同 origin 只占一行）
                Tier::ConsultRecords => {
                    if rows
                        .iter()
                        .any(|row| row.effect == AUTH_EFFECT_ALLOW && record_covers(&row.target, url))
                    {
                        verdicts[index] = Some(BatchOutcomeVerdict::Allowed {
                            origin,
                            source: BatchAuthSource::Record,
                        });
                    } else if pending_seen.insert(origin.clone()) {
                        pending.push(origin);
                    }
                }
                Tier::Ask => unreachable!("总是询问档已在批量询问前返回"),
            }
        }

        let mut dropped_records = 0usize;
        if !pending.is_empty() {
            let reply = match self.batch_prompt(app, plugin_id, &pending).await {
                Ok(reply) => reply,
                Err(reason) => return BatchOutcome::Unavailable(reason),
            };
            match reply.decision {
                BatchConsentDecision::Allow => {
                    for origin in &pending {
                        match self
                            .store()
                            .map(|store| store.record(plugin_id, origin, AUTH_EFFECT_ALLOW, "user", false))
                            .transpose()
                        {
                            Ok(Some(true)) => {}
                            Ok(Some(false)) => dropped_records += 1,
                            Ok(None) => {}
                            Err(e) => tracing::warn!(
                                plugin_id = %plugin_id,
                                origin = %origin,
                                error = %e,
                                "egress: batch user allow landing failed (allow decision unchanged)"
                            ),
                        }
                    }
                }
                BatchConsentDecision::Deny => {}
                BatchConsentDecision::DenyAlways => {
                    for origin in &pending {
                        if let Err(e) = self
                            .store()
                            .map(|store| store.record(plugin_id, origin, AUTH_EFFECT_DENY, "user_deny", false))
                            .transpose()
                        {
                            tracing::warn!(
                                plugin_id = %plugin_id,
                                origin = %origin,
                                error = %e,
                                "egress: batch user deny landing failed (deny decision unchanged)"
                            );
                        }
                    }
                }
            }
            for (index, url) in parsed.iter().enumerate() {
                if verdicts[index].is_some() {
                    continue;
                }
                verdicts[index] = Some(match reply.decision {
                    BatchConsentDecision::Allow => BatchOutcomeVerdict::Allowed {
                        origin: origin_of(url),
                        source: BatchAuthSource::User,
                    },
                    BatchConsentDecision::Deny => BatchOutcomeVerdict::Denied {
                        origin: origin_of(url),
                        source: BatchAuthSource::UserDenied,
                    },
                    BatchConsentDecision::DenyAlways => BatchOutcomeVerdict::Denied {
                        origin: origin_of(url),
                        source: BatchAuthSource::UserDeniedAlways,
                    },
                });
            }
        }

        let verdicts: Vec<BatchOutcomeVerdict> = verdicts
            .into_iter()
            .map(|verdict| verdict.expect("批量目标在询问结束后必须有裁决"))
            .collect();
        let allowed = verdicts.iter().filter(|verdict| verdict.is_allowed()).count();
        let denied = verdicts.len() - allowed;
        tracing::info!(
            plugin_id = %plugin_id,
            requested = verdicts.len(),
            pending = pending.len(),
            allowed,
            denied,
            dropped_records,
            "egress: batch authorization completed"
        );
        BatchOutcome::Verdicts {
            verdicts,
            dropped_records,
        }
    }

    /// 发起一次批量询问并等待应答（超时 / 通道关闭按本次拒绝）
    async fn batch_prompt(
        &self,
        app: &tauri::AppHandle,
        plugin_id: &str,
        origins: &[String],
    ) -> std::result::Result<BatchReply, String> {
        use tauri::Emitter;
        let request_id = uuid::Uuid::new_v4().to_string();
        let batch_id = uuid::Uuid::new_v4().to_string();
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.pending_batch_consents.lock().await.insert(request_id.clone(), tx);
        let payload = serde_json::json!({
            "requestId": request_id,
            "batchId": batch_id,
            "pluginId": plugin_id.strip_prefix("plugin:").unwrap_or(plugin_id),
            "origins": origins,
            "remembers": true,
        });
        if let Err(e) = app.emit(BATCH_CONSENT_EVENT, payload) {
            self.pending_batch_consents.lock().await.remove(&request_id);
            tracing::error!(plugin_id = %plugin_id, error = %e, "egress: batch prompt emit failed");
            return Err(format!("batch prompt event delivery failed: {e}"));
        }
        tracing::info!(
            plugin_id = %plugin_id,
            request_id = %request_id,
            origins = origins.len(),
            "egress: batch consent requested"
        );
        match tokio::time::timeout(CONSENT_TIMEOUT, rx).await {
            Ok(Ok(decision)) => Ok(BatchReply { decision }),
            Ok(Err(_)) | Err(_) => {
                self.pending_batch_consents.lock().await.remove(&request_id);
                tracing::warn!(request_id = %request_id, "egress: batch consent timeout or channel closed");
                Ok(BatchReply {
                    decision: BatchConsentDecision::Deny,
                })
            }
        }
    }

    /// 前端批量回执（egress_consent_resolve_batch 命令调用）；未知 request_id 返回 false
    pub async fn resolve_batch_consent(&self, request_id: &str, decision: BatchConsentDecision) -> bool {
        let mut pending = self.pending_batch_consents.lock().await;
        match pending.remove(request_id) {
            Some(tx) => {
                let _ = tx.send(decision);
                true
            }
            None => false,
        }
    }
}

// ==================== 全局单例 ====================

static EGRESS: OnceLock<Arc<EgressPolicy>> = OnceLock::new();

/// 获取全局 Egress 策略引擎
pub fn policy() -> Arc<EgressPolicy> {
    EGRESS.get_or_init(|| Arc::new(EgressPolicy::new())).clone()
}

/// 初始化（lib.rs setup 调用）：注入主库账本并完成旧 JSON 一次性迁移
pub fn init(db: Arc<Mutex<Database>>, app_data_dir: PathBuf) {
    let store = Arc::new(EgressStore::new(db));
    if let Err(e) = store.migrate_legacy(&app_data_dir) {
        tracing::error!(
            error = %e,
            "egress: legacy json migration failed; legacy files are kept for next start"
        );
    }
    policy().set_store(store);
    tracing::info!("egress: policy initialized (host ledger)");
}
