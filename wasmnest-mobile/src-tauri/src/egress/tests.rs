//! Egress 策略单元测试：三层判定、授权记忆与弹窗回执
//!
// ==================== 单元测试 ====================

use std::sync::{Mutex, OnceLock};

use wasmnest_host_sqlite::Database;

use super::policy::{origin_of, record_covers, GRANT_PLUGIN_HOST};
use super::store::EgressStore;
use super::*;

/// `policy()` 是全局单例（OnceLock）：共享策略/记录/桌面目标状态的测试必须互斥执行。
/// Rust 测试默认并行，无锁会互相踩档位与记录（parallel-session 曾以「在途基线」挂账的 6 例失败）。
static POLICY_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// 注入内存主库账本（全局只建一次；测试内用 revoke_all / purge 自行隔离状态）
fn test_store() -> Arc<EgressStore> {
    static STORE: OnceLock<Arc<EgressStore>> = OnceLock::new();
    STORE
        .get_or_init(|| {
            let db = Arc::new(Mutex::new(
                Database::new(std::path::Path::new(":memory:")).expect("open in-memory db"),
            ));
            db.lock().expect("db lock poisoned").init_schema().expect("init schema");
            let store = Arc::new(EgressStore::new(db));
            policy().set_store(Arc::clone(&store));
            store
        })
        .clone()
}

#[test]
fn parse_url_lite_basic() {
    let u = parse_url_lite("https://api.github.com/repos/x/y/releases/latest?per_page=1").unwrap();
    assert_eq!(u.scheme, "https");
    assert_eq!(u.host, "api.github.com");
    assert_eq!(u.port, None);
    assert_eq!(u.path, "/repos/x/y/releases/latest");

    let u = parse_url_lite("http://192.168.1.5:4455/api/health").unwrap();
    assert_eq!(u.scheme, "http");
    assert_eq!(u.host, "192.168.1.5");
    assert_eq!(u.port, Some(4455));
    assert_eq!(u.path, "/api/health");

    // IPv6：带/不带端口（reqwest 解析出的 host 不含方括号）
    let u = parse_url_lite("http://[::1]/x").unwrap();
    assert_eq!(u.host, "::1");
    assert_eq!(u.port, None);
    assert!(is_loopback_host(&u.host));
    let u = parse_url_lite("http://[::1]:8080/x").unwrap();
    assert_eq!(u.host, "::1");
    assert_eq!(u.port, Some(8080));

    // 无 path → 默认 "/"
    let u = parse_url_lite("https://example.com").unwrap();
    assert_eq!(u.path, "/");
    // 非法 → None
    assert!(parse_url_lite("not-a-url").is_none());
    assert!(parse_url_lite("").is_none());
    // 非数字端口 / userinfo 一律拒绝（后者是策略与 reqwest 解析分叉的入口）
    assert!(parse_url_lite("http://example.com:abc/x").is_none());
    assert!(parse_url_lite("http://user:pass@example.com/x").is_none());
    assert!(parse_url_lite("http://127.0.0.1:80@evil.com/x").is_none());
}

#[test]
fn loopback_host_detection() {
    for host in ["127.0.0.1", "127.0.0.2", "localhost", "LOCALHOST", "[::1]"] {
        assert!(is_loopback_host(host), "{host} 必须判为环回");
    }
    for host in ["192.168.1.5", "10.0.2.2", "example.com", ""] {
        assert!(!is_loopback_host(host), "{host} 不得判为环回");
    }
}

#[test]
fn url_pattern_parse_and_match() {
    // 完整模式
    let p = UrlPattern::parse("https://api.github.com/*").unwrap();
    assert_eq!(p.scheme.as_deref(), Some("https"));
    assert_eq!(p.host, "api.github.com");
    assert_eq!(p.path_prefix.as_deref(), Some("/"));
    assert!(p.matches(&parse_url_lite("https://api.github.com/repos/x").unwrap()));
    assert!(!p.matches(&parse_url_lite("http://api.github.com/repos/x").unwrap()));

    // 子域通配
    let p = UrlPattern::parse("https://*.openai.com/*").unwrap();
    assert!(p.wildcard_subdomain);
    assert!(p.matches(&parse_url_lite("https://api.openai.com/v1/chat").unwrap()));
    assert!(p.matches(&parse_url_lite("https://openai.com/x").unwrap()));
    assert!(!p.matches(&parse_url_lite("https://evilopenai.com/x").unwrap()));

    // 裸 host（scheme/port 任意）+ path 前缀
    let p = UrlPattern::parse("example.com/api").unwrap();
    assert!(p.scheme.is_none());
    assert!(p.matches(&parse_url_lite("https://example.com/api/v1/list").unwrap()));
    assert!(p.matches(&parse_url_lite("http://example.com/api").unwrap()));
    assert!(!p.matches(&parse_url_lite("https://example.com/other").unwrap()));

    // 非法
    assert!(UrlPattern::parse("").is_none());
    assert!(UrlPattern::parse("*.").is_none());
}

/// L2 宿主内置：GitHub API 放行（useUpdateChecker 路径）
#[test]
fn builtin_github_allowed() {
    let p = policy();
    assert!(matches!(
        p.decide(
            "https://api.github.com/repos/wasmnest/releases/latest",
            "useUpdateChecker"
        ),
        EgressDecision::Allow(GrantSource::L2Builtin)
    ));
    // 其它域名未声明 → NeedConsent
    assert!(matches!(
        p.decide("https://unknown.example.com/x", "useUpdateChecker"),
        EgressDecision::NeedConsent(_)
    ));
}

/// L1 桌面端目标：注入后放行；未注入 → NeedConsent
#[test]
fn l1_desktop_target_allowed() {
    let _guard = POLICY_LOCK.lock().unwrap();
    let _store = test_store();
    let p = policy();
    p.clear_desktop_targets();
    assert!(matches!(
        p.decide("http://192.168.1.5:4455/api/health", "host"),
        EgressDecision::NeedConsent(_)
    ));
    p.add_desktop_target("192.168.1.5", 4455);
    assert!(matches!(
        p.decide("http://192.168.1.5:4455/api/health", "host"),
        EgressDecision::Allow(GrantSource::L1Desktop)
    ));
    // 其它端口不算桌面端目标
    assert!(matches!(
        p.decide("http://192.168.1.5:9999/api/health", "host"),
        EgressDecision::NeedConsent(_)
    ));
    p.clear_desktop_targets();
}

/// IPv6 目标：发现地址带方括号，URL 解析后 host 不带；两侧须视为同一目标
#[test]
fn l1_desktop_target_ipv6_brackets_are_normalized() {
    let _guard = POLICY_LOCK.lock().unwrap();
    let _store = test_store();
    let p = policy();
    p.clear_desktop_targets();
    p.add_desktop_target("[fe80::1]", 4455);
    assert!(
        matches!(
            p.decide("http://[fe80::1]:4455/api/health", "host"),
            EgressDecision::Allow(GrantSource::L1Desktop)
        ),
        "带方括号声明须放行解析后不带方括号的 host"
    );
    assert!(
        p.is_desktop_target("fe80::1", Some(4455)),
        "不带方括号查询也须命中带方括号声明"
    );
    p.clear_desktop_targets();
}

// ==================== 跳转重校验 ====================

/// 公网跳转：跟随（首跳已过 L1/L2/L3，公网→公网无新增面）
#[test]
fn redirect_public_followed() {
    assert!(redirect_decision(
        "https://cdn.example.com/file",
        &["https://api.github.com/x"],
    ));
    assert!(redirect_decision("https://a.com", &[]));
}

/// SSRF 阻断：外网 302 → 内网/回环/链路本地（云元数据 169.254.169.254）Stop
#[test]
fn redirect_public_to_private_stopped() {
    assert!(!redirect_decision(
        "http://192.168.1.5:9999/api",
        &["https://api.example.com/x"],
    ));
    assert!(!redirect_decision(
        "http://127.0.0.1:8000/meta",
        &["https://api.example.com/x"],
    ));
    assert!(!redirect_decision(
        "http://169.254.169.254/latest/meta-data",
        &["https://api.example.com/x"],
    ));
    // 非法跳转目标 fail-closed
    assert!(!redirect_decision("not-a-url", &["https://api.example.com/x"]));
}

/// 私网合法跳转放行：已声明桌面端目标 / 同源 / 私网→私网链
#[test]
fn redirect_private_whitelisted() {
    let _guard = POLICY_LOCK.lock().unwrap();
    let _store = test_store();
    // 已声明桌面端目标
    policy().add_desktop_target("192.168.1.5", 4455);
    assert!(redirect_decision(
        "http://192.168.1.5:4455/api/other",
        &["https://api.example.com/x"],
    ));
    // 同源跳转（desktop 目标站内 302 到自身其它路径）
    assert!(redirect_decision(
        "http://192.168.1.5:4455/api/b",
        &["http://192.168.1.5:4455/api/a"],
    ));
    // 私网→私网链（NAS 站内跳转）
    assert!(redirect_decision(
        "http://192.168.1.9/x",
        &["http://192.168.1.5:4455/a"],
    ));
    // 公网链中存在私网前序仍阻断（混合链 fail-closed）
    assert!(!redirect_decision(
        "http://192.168.1.9/x",
        &["http://192.168.1.5:4455/a", "https://api.example.com/y"],
    ));
    policy().clear_desktop_targets();
}

/// L2 插件声明：注册后放行；卸载后拒绝
#[test]
fn plugin_declarations_registered_and_removed() {
    let _guard = POLICY_LOCK.lock().unwrap();
    let _store = test_store();
    let p = policy();
    p.register_plugin_urls(
        "com.wasmnest.ai-chatbox",
        &[
            "https://*.openai.com/*".to_string(),
            "https://api.deepseek.com/*".to_string(),
        ],
    );
    assert!(matches!(
        p.decide(
            "https://api.openai.com/v1/chat/completions",
            "plugin:com.wasmnest.ai-chatbox"
        ),
        EgressDecision::Allow(GrantSource::L2Plugin)
    ));
    assert!(matches!(
        p.decide(
            "https://api.deepseek.com/chat/completions",
            "plugin:com.wasmnest.ai-chatbox"
        ),
        EgressDecision::Allow(GrantSource::L2Plugin)
    ));
    // 未声明的其它域名 → NeedConsent
    assert!(matches!(
        p.decide("https://custom.example.com/v1", "plugin:com.wasmnest.ai-chatbox"),
        EgressDecision::NeedConsent(_)
    ));
    // 声明只属于注册它的插件：另一个插件 / 宿主来源命中同一 URL 不得放行
    assert!(matches!(
        p.decide(
            "https://api.openai.com/v1/chat/completions",
            "plugin:com.wasmnest.bedcode"
        ),
        EgressDecision::NeedConsent(_)
    ));
    assert!(matches!(
        p.decide("https://api.openai.com/v1/chat/completions", "host"),
        EgressDecision::NeedConsent(_)
    ));
    p.unregister_plugin_urls("com.wasmnest.ai-chatbox");
    assert!(matches!(
        p.decide(
            "https://api.openai.com/v1/chat/completions",
            "plugin:com.wasmnest.ai-chatbox"
        ),
        EgressDecision::NeedConsent(_)
    ));
}

/// 会话级授权兼容 origin 形态：询问路径若写入 origin 也必须命中
#[test]
fn session_grant_accepts_origin_form() {
    let _guard = POLICY_LOCK.lock().unwrap();
    let _store = test_store();
    let p = policy();
    p.revoke_all_grants();
    p.record_grant(
        "https://custom.example.com",
        None,
        false,
        GRANT_PLUGIN_HOST,
        AUTH_EFFECT_ALLOW,
        AuthRecordSource::User,
    );
    assert!(matches!(
        p.decide("https://custom.example.com/api", "host"),
        EgressDecision::Allow(GrantSource::L3Memory)
    ));
    // origin 记录按 scheme 精确匹配：http 不得借用 https 的会话授权
    assert!(matches!(
        p.decide("http://custom.example.com/api", "host"),
        EgressDecision::NeedConsent(_)
    ));
    p.revoke_all_grants();
}

/// 批量 L1/L2 免询问前缀与单 URL 判定同源
#[test]
fn batch_pre_consent_covers_l1_and_l2() {
    let _guard = POLICY_LOCK.lock().unwrap();
    let _store = test_store();
    let p = policy();
    p.clear_desktop_targets();
    p.add_desktop_target("192.168.1.5", 4455);
    let l1 = parse_url_lite("http://192.168.1.5:4455/api/health").unwrap();
    assert!(p.pre_consent_allow(&l1, "plugin:com.wasmnest.demo"));
    p.clear_desktop_targets();

    let builtin = parse_url_lite("https://api.github.com/repos/x/y").unwrap();
    assert!(p.pre_consent_allow(&builtin, "host"));

    p.register_plugin_urls(
        "com.wasmnest.batch-probe",
        &["https://declared.example.com/*".to_string()],
    );
    let declared = parse_url_lite("https://declared.example.com/v1/x").unwrap();
    assert!(p.pre_consent_allow(&declared, "plugin:com.wasmnest.batch-probe"));
    assert!(!p.pre_consent_allow(&declared, "plugin:com.wasmnest.other"));
    p.unregister_plugin_urls("com.wasmnest.batch-probe");
}

/// L3 授权记忆：会话级 grant 放行 + 撤销后重新需要弹窗
#[test]
fn session_grant_memory() {
    let _guard = POLICY_LOCK.lock().unwrap();
    let _store = test_store();
    let p = policy();
    // 清空避免与持久文件互相干扰（测试环境无 init，persistent 为空）
    p.revoke_all_grants();
    assert!(matches!(
        p.decide("https://custom.example.com/api", "host"),
        EgressDecision::NeedConsent(_)
    ));
    p.record_grant(
        "custom.example.com",
        None,
        false,
        GRANT_PLUGIN_HOST,
        AUTH_EFFECT_ALLOW,
        AuthRecordSource::User,
    );
    assert!(matches!(
        p.decide("https://custom.example.com/api", "host"),
        EgressDecision::Allow(GrantSource::L3Memory)
    ));
    p.revoke_all_grants();
    assert!(matches!(
        p.decide("https://custom.example.com/api", "host"),
        EgressDecision::NeedConsent(_)
    ));
}

/// 会话级记录按完整维度保存：同 host 的 allow / deny 与不同 path 前缀不得互相覆盖
#[test]
fn session_grants_keep_distinct_dimensions() {
    let _guard = POLICY_LOCK.lock().unwrap();
    let _store = test_store();
    let p = policy();
    p.revoke_all_grants();

    // 同一 host：allow + deny 两条会话记录共存，deny 优先判定
    p.record_grant(
        "custom.example.com",
        None,
        false,
        GRANT_PLUGIN_HOST,
        AUTH_EFFECT_ALLOW,
        AuthRecordSource::User,
    );
    p.record_grant(
        "custom.example.com",
        None,
        false,
        GRANT_PLUGIN_HOST,
        AUTH_EFFECT_DENY,
        AuthRecordSource::UserDeny,
    );
    let grants = p.list_grants();
    assert!(grants
        .iter()
        .any(|g| g.host == "custom.example.com" && g.effect == AUTH_EFFECT_ALLOW));
    assert!(grants
        .iter()
        .any(|g| g.host == "custom.example.com" && g.effect == AUTH_EFFECT_DENY));
    assert!(matches!(
        p.decide("https://custom.example.com/api", "host"),
        EgressDecision::Deny(_)
    ));

    // 不同 path 前缀各自独立：/other 的 deny 不得覆盖 /api 的 allow
    p.revoke_all_grants();
    p.record_grant(
        "custom.example.com",
        Some("/api".to_string()),
        false,
        GRANT_PLUGIN_HOST,
        AUTH_EFFECT_ALLOW,
        AuthRecordSource::User,
    );
    p.record_grant(
        "custom.example.com",
        Some("/other".to_string()),
        false,
        GRANT_PLUGIN_HOST,
        AUTH_EFFECT_DENY,
        AuthRecordSource::UserDeny,
    );
    assert!(matches!(
        p.decide("https://custom.example.com/api/x", "host"),
        EgressDecision::Allow(GrantSource::L3Memory)
    ));
    assert!(matches!(
        p.decide("https://custom.example.com/other/x", "host"),
        EgressDecision::Deny(_)
    ));
    p.revoke_all_grants();
}

/// 非法 URL → fail-closed 拒绝（非弹窗——无法展示的 URL 不应打扰用户）
#[test]
fn malformed_url_denied() {
    let p = policy();
    match p.decide("not-a-url", "host") {
        EgressDecision::Deny(e) => assert_eq!(e.code, ERROR_URL_NOT_DECLARED),
        other => panic!("expected Deny, got {other:?}"),
    }
}

// ==================== 三档策略 ====================

/// 档位 → 动作映射单点：AlwaysAsk 不读记录；Default 读记录；AutoAllow 必须落账
#[test]
fn strategy_step_single_mapping() {
    assert_eq!(StrategyStep::of(AuthStrategy::AlwaysAsk), StrategyStep::ask());
    assert!(!StrategyStep::of(AuthStrategy::AlwaysAsk).reads_allow_records());
    assert!(!StrategyStep::of(AuthStrategy::AlwaysAsk).must_land_auto_allow());

    assert_eq!(StrategyStep::of(AuthStrategy::Default), StrategyStep::consult_records());
    assert!(StrategyStep::of(AuthStrategy::Default).reads_allow_records());
    assert!(!StrategyStep::of(AuthStrategy::Default).must_land_auto_allow());

    assert_eq!(StrategyStep::of(AuthStrategy::AlwaysAllow), StrategyStep::auto_allow());
    assert!(!StrategyStep::of(AuthStrategy::AlwaysAllow).reads_allow_records());
    assert!(StrategyStep::of(AuthStrategy::AlwaysAllow).must_land_auto_allow());
}

/// 未知档位值回落默认档（fail-safe，绝不猜成更宽松档位）
#[test]
fn unknown_strategy_parse_falls_back_to_default() {
    assert_eq!(AuthStrategy::parse("always_allowed"), AuthStrategy::Default);
    assert_eq!(AuthStrategy::parse(""), AuthStrategy::Default);
    // 写入面：未知值显性报错（None）
    assert_eq!(AuthStrategy::parse_wire("always_allowed"), None);
    assert_eq!(AuthStrategy::parse_wire("always_ask"), Some(AuthStrategy::AlwaysAsk));
}

/// 默认档：allow 记录命中 → 放行；未命中 → 弹窗
#[test]
fn default_tier_consults_records() {
    let _guard = POLICY_LOCK.lock().unwrap();
    let _store = test_store();
    let p = policy();
    p.revoke_all_grants();
    p.purge_plugin("plugin:com.wasmnest.demo");
    // 未命中 → NeedConsent
    assert!(matches!(
        p.decide("https://custom.example.com/api", "plugin:com.wasmnest.demo"),
        EgressDecision::NeedConsent(_)
    ));
    // 落 allow 记录 → 放行
    p.record_grant(
        "https://custom.example.com",
        None,
        true,
        "plugin:com.wasmnest.demo",
        AUTH_EFFECT_ALLOW,
        AuthRecordSource::User,
    );
    assert!(matches!(
        p.decide("https://custom.example.com/api", "plugin:com.wasmnest.demo"),
        EgressDecision::Allow(GrantSource::L3Memory)
    ));
    p.revoke_all_grants();
    p.purge_plugin("plugin:com.wasmnest.demo");
}

/// 总是询问档：跳过 allow 记录（有记录也弹窗）
#[test]
fn always_ask_tier_skips_records() {
    let _guard = POLICY_LOCK.lock().unwrap();
    let _store = test_store();
    let p = policy();
    p.revoke_all_grants();
    p.purge_plugin("plugin:com.wasmnest.demo");
    // 先落记录（默认档下会放行）
    p.record_grant(
        "https://custom.example.com",
        None,
        true,
        "plugin:com.wasmnest.demo",
        AUTH_EFFECT_ALLOW,
        AuthRecordSource::User,
    );
    // 切到总是询问 → 记录被跳过，仍弹窗
    p.set_plugin_strategy("plugin:com.wasmnest.demo", AuthStrategy::AlwaysAsk);
    assert!(matches!(
        p.decide("https://custom.example.com/api", "plugin:com.wasmnest.demo"),
        EgressDecision::NeedConsent(_)
    ));
    // 切回默认 → 记录生效
    p.set_plugin_strategy("plugin:com.wasmnest.demo", AuthStrategy::Default);
    assert!(matches!(
        p.decide("https://custom.example.com/api", "plugin:com.wasmnest.demo"),
        EgressDecision::Allow(GrantSource::L3Memory)
    ));
    p.revoke_all_grants();
    p.purge_plugin("plugin:com.wasmnest.demo");
}

/// 始终允许档：免询问放行 + 落 always_allow 审计记录（界面标「未经确认」）
#[test]
fn always_allow_tier_lands_audit_record() {
    let _guard = POLICY_LOCK.lock().unwrap();
    let _store = test_store();
    let p = policy();
    p.revoke_all_grants();
    p.purge_plugin("plugin:com.wasmnest.demo");
    p.set_plugin_strategy("plugin:com.wasmnest.demo", AuthStrategy::AlwaysAllow);
    // 未命中任何记录也直接放行
    assert!(matches!(
        p.decide("https://custom.example.com/api", "plugin:com.wasmnest.demo"),
        EgressDecision::Allow(GrantSource::L3Memory)
    ));
    // 落账：source = always_allow
    let grants = p.list_grants();
    assert!(grants.iter().any(|g| {
        g.host == "https://custom.example.com"
            && g.effect == AUTH_EFFECT_ALLOW
            && g.source == AuthRecordSource::AlwaysAllow.as_str()
    }));
    p.revoke_all_grants();
    p.purge_plugin("plugin:com.wasmnest.demo");
}

/// deny 记录优先于一切放行路径（含 always_allow 档）
#[test]
fn deny_record_beats_always_allow() {
    let _guard = POLICY_LOCK.lock().unwrap();
    let _store = test_store();
    let p = policy();
    p.revoke_all_grants();
    p.purge_plugin("plugin:com.wasmnest.demo");
    p.set_plugin_strategy("plugin:com.wasmnest.demo", AuthStrategy::AlwaysAllow);
    p.record_grant(
        "https://custom.example.com",
        None,
        true,
        "plugin:com.wasmnest.demo",
        AUTH_EFFECT_DENY,
        AuthRecordSource::UserDeny,
    );
    // always_allow 也放行不了 deny 记录
    assert!(matches!(
        p.decide("https://custom.example.com/api", "plugin:com.wasmnest.demo"),
        EgressDecision::Deny(_)
    ));
    // 另一 host 不受影响（仍 always_allow 放行）
    assert!(matches!(
        p.decide("https://other.example.com/api", "plugin:com.wasmnest.demo"),
        EgressDecision::Allow(_)
    ));
    p.revoke_all_grants();
    p.purge_plugin("plugin:com.wasmnest.demo");
}

/// 插件隔离：A 插件的记录/策略不影响 B 插件
#[test]
fn plugin_records_isolated() {
    let _guard = POLICY_LOCK.lock().unwrap();
    let _store = test_store();
    let p = policy();
    p.revoke_all_grants();
    p.purge_plugin("plugin:a");
    p.purge_plugin("plugin:b");
    p.record_grant(
        "https://custom.example.com",
        None,
        true,
        "plugin:a",
        AUTH_EFFECT_ALLOW,
        AuthRecordSource::User,
    );
    assert!(matches!(
        p.decide("https://custom.example.com/api", "plugin:a"),
        EgressDecision::Allow(GrantSource::L3Memory)
    ));
    assert!(matches!(
        p.decide("https://custom.example.com/api", "plugin:b"),
        EgressDecision::NeedConsent(_)
    ));
    p.revoke_all_grants();
    p.purge_plugin("plugin:a");
    p.purge_plugin("plugin:b");
}

/// 生命周期：卸载插件清空策略 + 记录（重装即全新授权）
#[test]
fn purge_plugin_clears_strategy_and_records() {
    let _guard = POLICY_LOCK.lock().unwrap();
    let _store = test_store();
    let p = policy();
    p.revoke_all_grants();
    p.purge_plugin("plugin:com.wasmnest.demo");
    p.set_plugin_strategy("plugin:com.wasmnest.demo", AuthStrategy::AlwaysAllow);
    p.record_grant(
        "https://custom.example.com",
        None,
        true,
        "plugin:com.wasmnest.demo",
        AUTH_EFFECT_ALLOW,
        AuthRecordSource::AlwaysAllow,
    );
    // 卸载前：always_allow 放行
    assert!(matches!(
        p.decide("https://custom.example.com/api", "plugin:com.wasmnest.demo"),
        EgressDecision::Allow(_)
    ));
    // 卸载：策略 + 记录清空
    p.purge_plugin("plugin:com.wasmnest.demo");
    assert_eq!(p.strategy_for("plugin:com.wasmnest.demo"), AuthStrategy::Default);
    assert!(p.list_grants().is_empty());
    assert!(matches!(
        p.decide("https://custom.example.com/api", "plugin:com.wasmnest.demo"),
        EgressDecision::NeedConsent(_)
    ));
    p.revoke_all_grants();
}
/// origin 记录匹配（持久账本只认 origin；旧 host-only 形态不再兼容）
#[test]
fn origin_and_record_matching() {
    assert_eq!(
        origin_of(&parse_url_lite("https://example.com/x").unwrap()),
        "https://example.com"
    );
    assert_eq!(
        origin_of(&parse_url_lite("http://[fe80::1]:4455/x").unwrap()),
        "http://[fe80::1]:4455"
    );

    let url = parse_url_lite("https://api.example.com:8443/v1/x").unwrap();
    // 持久记录：scheme + host + 端口精确匹配
    assert!(record_covers("https://api.example.com:8443", &url));
    assert!(!record_covers("https://api.example.com", &url), "端口不同不得放行");
    assert!(
        !record_covers("http://api.example.com:8443", &url),
        "scheme 不同不得放行"
    );
    assert!(!record_covers("https://other.example.com:8443", &url));
    // path 前缀
    assert!(record_covers("https://api.example.com:8443/v1", &url));
    assert!(!record_covers("https://api.example.com:8443/v2", &url));
    // 旧 host-only 记录（无 scheme/port）不再匹配——迁移时已丢弃
    assert!(!record_covers("api.example.com", &url));
    assert!(!record_covers("api.example.com/v1", &url));
    // host 边界：不得把 example.com 当成 example.com.evil 的前缀
    let evil = parse_url_lite("https://example.com.evil/x").unwrap();
    assert!(!record_covers("example.com", &evil));
    assert!(!record_covers("https://example.com", &evil));
}

/// 旧 JSON 一次性迁移：**旧 host 授权记录直接丢弃**（账本只认 origin）；
/// 策略仍导入；旧文件删除；库内既有 host-only 记录清除；重复迁移幂等。
#[test]
fn legacy_json_migration_drops_old_host_grants_once() {
    let dir = std::env::temp_dir().join(format!("wasmnest-egress-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    std::fs::write(
        dir.join("egress_grants.json"),
        r#"{"grants":[{"host":"legacy.example.com","path_prefix":"/api","allowed_at":100,"plugin_id":"plugin:legacy","effect":"allow","source":"user"}]}"#,
    )
    .expect("write grants");
    std::fs::write(dir.join("egress_policy.json"), r#"{"plugin:legacy":"always_ask"}"#).expect("write policy");

    let db = Arc::new(Mutex::new(
        Database::new(std::path::Path::new(":memory:")).expect("open in-memory db"),
    ));
    db.lock().expect("db lock poisoned").init_schema().expect("init schema");
    // 预置一条旧 host-only 记录（模拟上一版迁移已落库的行）
    db.lock()
        .expect("db lock poisoned")
        .conn()
        .execute(
            "INSERT INTO plugin_auth_records \
             (plugin_id, resource, target, effect, ops, prefix_match, source, created_at) \
             VALUES (?1, ?2, ?3, ?4, '[]', 0, 'user', 1)",
            rusqlite::params!["plugin:legacy", "network", "legacy.example.com", "allow"],
        )
        .expect("seed legacy host record");

    let store = EgressStore::new(db);
    store.migrate_legacy(&dir).expect("migrate legacy json");

    assert!(
        store.records("plugin:legacy").expect("read records").is_empty(),
        "旧 host 记录不迁移，库内既有行也必须清除"
    );
    assert_eq!(store.strategy("plugin:legacy"), AuthStrategy::AlwaysAsk);
    assert!(!dir.join("egress_grants.json").exists(), "迁移成功后删除旧文件");
    assert!(!dir.join("egress_policy.json").exists(), "迁移成功后删除旧文件");

    // 幂等：标记已置位时再次迁移不重复落账
    store.migrate_legacy(&dir).expect("idempotent migrate");
    assert!(store.records("plugin:legacy").expect("read records").is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
/// deny 不受 allow 容量上限约束：显式拒绝必须落地（桌面 deny 同口径）
#[test]
fn deny_record_lands_even_when_allow_cap_is_full() {
    let _guard = POLICY_LOCK.lock().unwrap();
    let _store = test_store();
    let p = policy();
    p.revoke_all_grants();
    p.purge_plugin("plugin:cap-probe");
    for i in 0..500 {
        p.record_grant(
            &format!("https://cap-{i}.example.com"),
            None,
            true,
            "plugin:cap-probe",
            AUTH_EFFECT_ALLOW,
            AuthRecordSource::User,
        );
    }
    p.record_grant(
        "https://deny.example.com",
        None,
        true,
        "plugin:cap-probe",
        AUTH_EFFECT_DENY,
        AuthRecordSource::UserDeny,
    );
    let records = p.list_records();
    assert!(
        records.iter().any(|record| {
            record.plugin_id == "plugin:cap-probe"
                && record.target == "https://deny.example.com"
                && record.effect == AUTH_EFFECT_DENY
        }),
        "allow 记录满 500 后 deny 仍必须落账"
    );
    p.revoke_all_grants();
    p.purge_plugin("plugin:cap-probe");
}
