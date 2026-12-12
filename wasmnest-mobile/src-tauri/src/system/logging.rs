//! 移动端日志初始化与 dev 噪音源头抑制
//!
//! 本模块取代直接调用 `android_logger::init_once`：dev（debug）构建下 logcat 打满
//! Debug，而 Android logcat 主缓冲是系统级环形（每 app 约 256KB~1MB），两类**库内部**
//! 噪音会把业务日志与崩溃证据（FATAL / tombstone）挤出缓冲：
//!
//! 1. **dev 服务代理连接日志**：dev 构建下 WebView 的地址是 `tauri://localhost`，
//!    Tauri 的 `tauri://` protocol handler 用 reqwest 把**每个 WebView 请求**
//!    （模块 import / HMR / 插件前端 import）转发到 `devUrl`（vite dev server，经
//!    adb reverse 落在设备的 `127.0.0.1:<devUrl 端口>`）。reqwest / hyper_util 对每次
//!    新建连接打 Debug ⇒ 实测 3.5 分钟 1400+ 行，占该次 logcat 输出 ~7 成。
//! 2. **wasmtime / cranelift JIT 编译内部 debug**：插件加载瞬间洪水刷屏（历史实测
//!    单日 dev 输出里量级最大的一类）；`mdns_sd::` 库内部 debug 同属此类。
//! 3. **libp2p-swarm poll 心跳与 yamux RTT**：`#[instrument(level = "debug")]` 让每次
//!    `Swarm::poll` / `Connection::poll` / `Pool::poll` 新建一个 span，tracing 的 `log`
//!    feature 把它落成一条 `libp2p_swarm…: {Span}::poll;` 记录——频率 = 事件循环频率 ×
//!    连接数（实测每秒数条，长连接常驻时持续刷屏）；yamux 的 RTT 探活同属此类。
//!    这两类只丢心跳记录本身，同一 crate 的拨号失败 / 协议协商失败 / `Connection
//!    established` 等 debug 事件照常保留（协议栈排障依赖它们）。
//!
//! 判定口径与宿主侧 `:dev:log` 落盘过滤脚本（`scripts/lib/dev-log-filter.js`）一致：
//! - 库内部 target（cranelift / wasmtime JIT / mdns_sd / libp2p ping 心跳 / stream
//!   开流控制面）的 Debug/Trace 一律丢弃——纯实现细节，无排障价值；
//! - libp2p-swarm 只丢 poll 心跳 span；yamux 只丢 RTT 探活 target（按消息/target 判定，
//!   不按 crate 整片丢弃，见上条）；
//! - HTTP 客户端 target 只丢弃**消息含回环 host** 的记录：真机上回环连接只可能是
//!   adb reverse 的 dev 代理（局域网对端是 LAN IP），因此连真实对端的 `reqwest`
//!   连接日志与全部 Info 及以上记录照常保留（认证 / 链路排障依赖它们）。
//!
//! 两道防线分工（改判定口径时同步）：
//! - 本模块：设备侧 logcat（保护环形缓冲，真机崩溃现场不被冲掉）；
//! - 脚本：电脑端控制台与 `.dev-logs` 落盘（按 `devUrl` 的 host:port 精确匹配，
//!   可覆盖 `--host` 指向 LAN 地址的开发模式；本模块按回环匹配、不依赖 devUrl）。
//!
//! release 构建级别收敛到 Info，上述 Debug/Trace 记录本来就进不了 logger，本模块
//! 在其中只是透传（不额外分叉，保持单一初始化路径）。

use log::{Level, LevelFilter, Log, Metadata, Record};

/// logcat tag（与直接 `init_once` 时期保持一致）
const LOG_TAG: &str = "WasmNest";

/// 库内部 debug 噪音 target 的 **crate 名**（与落盘过滤脚本同口径）
const NOISY_LIB_CRATES: &[&str] = &[
    "cranelift_codegen",
    "wasmtime_internal_cranelift",
    "wasmtime_cranelift",
    "mdns_sd",
];

/// wasmtime 内部 JIT 内存管理 target（模块路径而非 crate 名，故单独按段判定）
const WASMTIME_CODE_MEMORY_TARGET: &str = "wasmtime::runtime::code_memory";

/// 同上 target 的子模块前缀（避免 `code_memory_extra` 这类同前缀模块误判）
const WASMTIME_CODE_MEMORY_PREFIX: &str = "wasmtime::runtime::code_memory::";

/// libp2p 传输栈内部流水账模块：逐连接 ping 心跳与每次开流的控制面 debug
///
/// 正常传输期间按连接 / 操作频率持续刷屏；ping 失败等故障诊断由对等网络引擎
/// 自己的日志承载，库内部这些模块无需单独放行。
const NOISY_LIB_TARGETS: &[&str] = &[
    "libp2p_ping::handler",
    "libp2p_stream::control",
    "libp2p_stream::shared",
];

/// libp2p-swarm 的 crate 名（其 debug 只丢 poll 心跳 span，见下方常量）
const LIBP2P_SWARM_CRATE: &str = "libp2p_swarm";

/// libp2p-swarm 逐 poll 心跳 span 名（`#[instrument]` 在 `Swarm` / `Connection` / `Pool`
/// 的 poll 上各建一个 debug span；span 名即这些字面量，字段为空）
const LIBP2P_POLL_SPANS: &[&str] = &["Swarm::poll", "Connection::poll", "Pool::poll"];

/// yamux RTT 探活 target（`sending ping` / `received pong … estimated round-trip-time`）
///
/// 按 target 整片丢弃：该模块只产出探活记录（keep-alive 周期触发），无其余诊断价值；
/// yamux 的连接 / 流生命周期 debug 在 `yamux::connection` 等其它 target 上，照常保留。
const YAMUX_RTT_TARGET: &str = "yamux::connection::rtt";

/// HTTP 客户端库的 crate 名：只抑制其「连回环地址」的连接日志（dev 下这类日志会刷满 logcat）
const HTTP_CLIENT_CRATES: &[&str] = &["reqwest", "hyper_util", "hyper", "h2", "rustls", "tokio_rustls"];

/// 回环 host 字面量（设备上的回环连接 ⇔ adb reverse 的 dev 代理）
const LOOPBACK_HOSTS: &[&str] = &["127.0.0.1", "localhost", "[::1]"];

/// 初始化全局 logger
///
/// 幂等：Android Activity 重建等场景重复调用时保留已注册的 logger
/// （`log::set_boxed_logger` 只在首次成功，第二次返回 `SetLoggerError`）。
pub fn init(log_level: LevelFilter) {
    let config = android_logger::Config::default()
        .with_max_level(log_level)
        .with_tag(LOG_TAG);
    let logger = DevNoiseFilter::new(android_logger::AndroidLogger::new(config));

    if let Err(err) = log::set_boxed_logger(Box::new(logger)) {
        // 重复初始化：logger 已注册，max level 也已设过，无需重设
        log::debug!("logging: set_boxed_logger failed: {err}");
    } else {
        log::set_max_level(log_level);
        // dev 期确认本层已装配（排障锚点：此后 logcat 不应再出现回环 dev 代理连接行）
        #[cfg(debug_assertions)]
        log::info!(
            "logging: dev 噪音源头抑制已装配（dev 代理回环连接 + wasmtime/cranelift 内部 debug + libp2p poll 心跳）"
        );
    }
}

/// 带 dev 噪音抑制的 android_logger 包装（按 crate / span / 地址过滤，业务日志原样保留）
///
/// 泛型只为单测可注入计数替身（生产恒为 `AndroidLogger`）；struct 私有，不外泄类型。
struct DevNoiseFilter<L: Log> {
    inner: L,
}

impl<L: Log> DevNoiseFilter<L> {
    fn new(inner: L) -> Self {
        Self { inner }
    }
}

impl<L: Log> Log for DevNoiseFilter<L> {
    fn enabled(&self, metadata: &Metadata) -> bool {
        self.inner.enabled(metadata)
    }

    fn log(&self, record: &Record) {
        if is_dev_noise(record) {
            return;
        }
        self.inner.log(record);
    }

    fn flush(&self) {
        self.inner.flush();
    }
}

/// 判定 libp2p-swarm 记录是否为逐 poll 心跳 span（纯函数，单测覆盖）
///
/// 消息形如 `Swarm::poll;` / `Connection::poll;`（`Span::new` 路径带 `++ ` 前缀；
/// 带字段时 `;` 后跟 `field=value`），故先剥前缀、再取 `;` 前的 span 名精确比对。
/// 不按 crate 整片丢弃：拨号失败 / 协议协商失败 / `Connection established` 等 debug
/// 事件是有排障价值的，必须保留。
fn is_libp2p_poll_record(message: &str) -> bool {
    let message = message.strip_prefix("++ ").unwrap_or(message);
    LIBP2P_POLL_SPANS.contains(&message.split(';').next().unwrap_or_default())
}

/// target 是否位于指定模块内（模块本身或其子模块，按 `::` 段边界判定）
fn target_is_within(target: &str, module: &str) -> bool {
    target == module || target.strip_prefix(module).is_some_and(|rest| rest.starts_with("::"))
}

/// 判定一条日志记录是否属于 dev 噪音（纯函数，单测覆盖）
///
/// 顺序：级别闸门（Info 及以上一律放行）→ 库内部 target / libp2p poll span / yamux
/// RTT target → HTTP 客户端 target + 消息含回环 host。提前返回的路径不格式化消息
/// （只有 libp2p-swarm 与 HTTP 客户端两类需要读消息，其余零额外开销）。
fn is_dev_noise(record: &Record) -> bool {
    if record.level() < Level::Debug {
        return false;
    }

    let target = record.target();
    // crate 名 = target 的第一段（target 即模块路径，如
    // `hyper_util::client::legacy::connect::http`）；前缀匹配会把
    // `reqwest_extra` / `hyper_utilx` 这类不同 crate 误判，必须按段相等
    let crate_name = target.split("::").next().unwrap_or_default();
    if NOISY_LIB_CRATES.contains(&crate_name) {
        return true;
    }
    if NOISY_LIB_TARGETS.iter().any(|module| target_is_within(target, module)) {
        return true;
    }
    if target == WASMTIME_CODE_MEMORY_TARGET || target.starts_with(WASMTIME_CODE_MEMORY_PREFIX) {
        return true;
    }
    if crate_name == LIBP2P_SWARM_CRATE {
        // 只丢 poll 心跳 span（见 `is_libp2p_poll_record`）；非该 crate 记录零额外开销
        return is_libp2p_poll_record(&record.args().to_string());
    }
    if target == YAMUX_RTT_TARGET {
        return true;
    }
    if !HTTP_CLIENT_CRATES.contains(&crate_name) {
        return false;
    }

    // HTTP 客户端记录只有消息里带目标地址；回环 ⇒ dev 服务代理
    let message = record.args().to_string();
    LOOPBACK_HOSTS.iter().any(|host| message.contains(host))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造 log 记录（判定只看 level / target / 消息，与真实记录同形）
    fn is_noise(level: Level, target: &str, message: &str) -> bool {
        // 先绑定再传：`format_args!` 的临时值必须在 Record 存活期间有效
        let args = format_args!("{message}");
        let record = Record::builder().level(level).target(target).args(args).build();
        is_dev_noise(&record)
    }

    #[test]
    fn drops_dev_proxy_connections_when_message_targets_loopback() {
        // 实测刷屏样例（reqwest / hyper_util 对每次 WebView 请求打 debug）
        assert!(is_noise(
            Level::Debug,
            "reqwest::connect",
            "starting new connection 'Some(\"127.0.0.1\")'"
        ));
        assert!(is_noise(
            Level::Debug,
            "hyper_util::client::legacy::connect::http",
            "connecting to 127.0.0.1:1423"
        ));
        assert!(is_noise(
            Level::Debug,
            "hyper_util::client::legacy::connect::http",
            "connected to 127.0.0.1:1423"
        ));
        assert!(is_noise(
            Level::Debug,
            "hyper_util::client::legacy::pool",
            "pooling idle connection for (\"http\", 127.0.0.1:1423)"
        ));
    }

    #[test]
    fn drops_loopback_alias_forms() {
        assert!(is_noise(
            Level::Debug,
            "hyper::client::connect::http",
            "connecting to localhost:1423"
        ));
        assert!(is_noise(
            Level::Trace,
            "h2::codec::framed_write",
            "flushing frame to [::1]:1423"
        ));
    }

    #[test]
    fn keeps_lan_peer_connections() {
        // 反例防线：连真实对端的链路排障日志必须保留（局域网对端不是回环）
        assert!(!is_noise(
            Level::Debug,
            "reqwest::connect",
            "starting new connection 'Some(\"192.168.1.5\")'"
        ));
        assert!(!is_noise(
            Level::Debug,
            "hyper_util::client::legacy::connect::http",
            "connecting to 192.168.1.5:8765"
        ));
        assert!(!is_noise(
            Level::Debug,
            "hyper_util::client::legacy::pool",
            "pooling idle connection for (\"http\", 10.0.0.2:8765)"
        ));
    }

    #[test]
    fn keeps_info_and_above_even_for_loopback_http_clients() {
        // 反例防线：错误 / 告警级记录不得被噪音抑制吞掉
        assert!(!is_noise(
            Level::Info,
            "reqwest::connect",
            "starting new connection 'Some(\"127.0.0.1\")'"
        ));
        assert!(!is_noise(
            Level::Warn,
            "hyper_util::client::legacy::connect::http",
            "connecting to 127.0.0.1:1423"
        ));
        assert!(!is_noise(
            Level::Error,
            "reqwest::async_impl::client",
            "error sending request to 127.0.0.1:1423"
        ));
    }

    #[test]
    fn keeps_business_targets_mentioning_loopback() {
        // 反例防线：只有 HTTP 客户端 crate 才按消息判定；
        // 业务日志里出现 127.0.0.1（如连接目标回显）必须保留
        assert!(!is_noise(
            Level::Debug,
            "wasmnest_mobile_lib::system::info",
            "peer target 127.0.0.1 listed"
        ));
        assert!(!is_noise(
            Level::Debug,
            "wasmnest_server_peer_net::identity",
            "connecting to 127.0.0.1"
        ));
    }

    #[test]
    fn crate_name_match_is_exact_by_segment() {
        // 反例防线：前缀匹配会误杀 reqwest_extra / hyper_utilx 这类别的 crate
        assert!(!is_noise(
            Level::Debug,
            "reqwest_extra::connect",
            "connecting to 127.0.0.1:1423"
        ));
        assert!(!is_noise(
            Level::Debug,
            "hyper_utilx::client",
            "connecting to 127.0.0.1:1423"
        ));
    }

    #[test]
    fn drops_wasmtime_and_cranelift_internals() {
        // 插件加载瞬间的 JIT 编译洪水（含 wasmtime 的 code_memory 模块）
        assert!(is_noise(
            Level::Debug,
            "cranelift_codegen::machinst::compile",
            "Number of CLIF instructions to lower: 18"
        ));
        assert!(is_noise(
            Level::Trace,
            "cranelift_codegen::timing::enabled",
            "timing: Ending VCode lowering: 0ms"
        ));
        assert!(is_noise(
            Level::Debug,
            "wasmtime_internal_cranelift::compiler",
            "compiled in 1.4ms"
        ));
        assert!(is_noise(Level::Debug, "wasmtime_cranelift::compiler", "x"));
        assert!(is_noise(
            Level::Debug,
            "wasmtime::runtime::code_memory",
            "memory image mapped"
        ));
        assert!(is_noise(Level::Debug, "mdns_sd::service_daemon", "daemon tick"));
    }

    #[test]
    fn drops_libp2p_poll_heartbeat_spans() {
        // 真实 logcat 样例（tracing→log 桥接的 span 记录；module 路径做 target）
        assert!(is_noise(Level::Debug, "libp2p_swarm", "Swarm::poll;"));
        assert!(is_noise(Level::Debug, "libp2p_swarm::connection", "Connection::poll;"));
        assert!(is_noise(Level::Debug, "libp2p_swarm::connection::pool", "Pool::poll;"));
        // `Span::new` 路径带 `++ ` 前缀；带字段时 `;` 后跟 field=value
        assert!(is_noise(Level::Debug, "libp2p_swarm", "++ Swarm::poll;"));
        assert!(is_noise(
            Level::Debug,
            "libp2p_swarm::connection",
            "Connection::poll; addr=/ip4/192.168.1.5/tcp/4001"
        ));
    }

    #[test]
    fn drops_libp2p_transport_pipeline_debug_keeps_other_modules() {
        // 真实 logcat 样例：ping 心跳与开流控制面流水账
        assert!(is_noise(
            Level::Debug,
            "libp2p_ping::handler",
            "ping succeeded rtt=22.1874ms"
        ));
        assert!(is_noise(
            Level::Debug,
            "libp2p_stream::control",
            "Requesting new stream"
        ));
        assert!(is_noise(
            Level::Debug,
            "libp2p_stream::shared",
            "Returning sender to existing connection"
        ));
        // 反例防线：Info 及以上（ping 失败告警）必须保留
        assert!(!is_noise(Level::Info, "libp2p_ping::handler", "ping failed"));
        // 反例防线：同 crate 其它模块的协议栈排障 debug 必须保留
        assert!(!is_noise(
            Level::Debug,
            "libp2p_stream::behaviour",
            "protocol registered"
        ));
        // 反例防线：只是前缀相同的别的模块不能按段误杀
        assert!(!is_noise(Level::Debug, "libp2p_stream::controlx", "not a submodule"));
    }

    #[test]
    fn keeps_libp2p_diagnostic_debug_records() {
        // 反例防线：只丢 poll 心跳，协议栈排障 debug 事件必须保留
        assert!(!is_noise(
            Level::Debug,
            "libp2p_swarm",
            "Connection attempt to peer failed with Transport([...])"
        ));
        assert!(!is_noise(
            Level::Debug,
            "libp2p_swarm::connection",
            "failed to upgrade inbound stream: Protocol(\"negotiation failed\")"
        ));
        assert!(!is_noise(
            Level::Debug,
            "libp2p_swarm::connection::pool",
            "Failed to close connection to peer: KeepAliveTimeout"
        ));
        // 非 poll 的 span 名（每次拨号一条，带地址）也保留
        assert!(!is_noise(
            Level::Debug,
            "libp2p_swarm",
            "Transport::dial; address=/ip4/192.168.1.5/tcp/4001"
        ));
        // 同名 span 名来自别的 crate（非 libp2p_swarm）不套用本规则
        assert!(!is_noise(
            Level::Debug,
            "wasmnest_server_peer_net::swarm",
            "Swarm::poll;"
        ));
    }

    #[test]
    fn drops_yamux_rtt_keepalive_but_keeps_other_yamux_targets() {
        // 真实 logcat 样例：yamux RTT 探活（keep-alive 周期触发）
        assert!(is_noise(
            Level::Debug,
            "yamux::connection::rtt",
            "received pong 13, estimated round-trip-time 50.467135ms"
        ));
        assert!(is_noise(Level::Debug, "yamux::connection::rtt", "sending ping 14"));
        // 反例防线：yamux 连接/流生命周期 debug 有排障价值
        assert!(!is_noise(
            Level::Debug,
            "yamux::connection",
            "new connection: 1 (Client)"
        ));
        assert!(!is_noise(Level::Debug, "yamux::connection::stream", "1/3: eof"));
        assert!(!is_noise(
            Level::Info,
            "yamux::connection::rtt",
            "received pong 13, estimated round-trip-time 50.467135ms"
        ));
    }

    #[test]
    fn keeps_other_wasmtime_targets_and_higher_levels() {
        // 反例防线：wasmtime 其余模块（如配置 / 错误路径）与 Info 及以上必须保留
        assert!(!is_noise(
            Level::Debug,
            "wasmtime::runtime::code_memory_extra",
            "not the code_memory module"
        ));
        assert!(!is_noise(Level::Info, "mdns_sd::service_daemon", "daemon started"));
        assert!(!is_noise(
            Level::Warn,
            "cranelift_codegen::machinst",
            "fallback to interpreter"
        ));
    }

    /// 计数替身：断言记录是否真的落到下游 logger（验证包装器的转发行为本身）
    #[derive(Default)]
    struct CountingSink {
        records: std::sync::Mutex<Vec<String>>,
    }

    impl Log for CountingSink {
        fn enabled(&self, _metadata: &Metadata) -> bool {
            true
        }

        fn log(&self, record: &Record) {
            self.records
                .lock()
                .expect("sink 锁不可中毒")
                .push(record.args().to_string());
        }

        fn flush(&self) {}
    }

    #[test]
    fn wrapper_forwards_business_records_and_blocks_noise() {
        // 行为契约：噪音记录被拦在包装器内（不触达下游 logger），业务记录原样转发
        let filter = DevNoiseFilter::new(CountingSink::default());

        let noise_args = format_args!("connecting to 127.0.0.1:1423");
        let noise = Record::builder()
            .level(Level::Debug)
            .target("hyper_util::client::legacy::connect::http")
            .args(noise_args)
            .build();
        filter.log(&noise);

        let business_args = format_args!("pty spawn ok");
        let business = Record::builder()
            .level(Level::Info)
            .target("wasmnest_mobile_lib::pty")
            .args(business_args)
            .build();
        filter.log(&business);

        let records = filter.inner.records.lock().expect("sink 锁不可中毒");
        assert_eq!(*records, vec!["pty spawn ok"], "只有业务记录应触达下游 logger");
    }
}
