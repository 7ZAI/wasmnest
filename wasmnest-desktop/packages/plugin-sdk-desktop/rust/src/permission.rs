//! Permission Manager
//!
//! 插件权限校验 — 双重校验的后端最终仲裁层（guest 编译期消费面）
//!
//! **权限词汇真源 = `wasmnest-wasm-core::permission`**（2026-10-14 移动权限面收口
//! 裁定：双端唯一真源、机制层零 SDK 依赖）。本文件是 SDK guest 面的同形拷贝，供
//! 插件编译期引用常量；打包 CLI 生成物 `bin/permission-vocabulary.json` 由本文件
//! 经 `cargo run --manifest-path rust/Cargo.toml --example gen_permission_vocabulary`
//! （即 SDK 的 `pnpm run gen:permissions`）重出，禁止手抄。core 真源 ↔ 生成物的
//! 一致性由跨端测试仓 `cross-end-tests` 的 `permission_vocabulary_lock.rs` 断言
//! （生成物链：core ←锁→ JSON ←gen← 本文件）。宿主权限门已改读 core 真源、不再
//! 经本文件（平台仓 issue #36 批 1）。

use std::collections::{HashMap, HashSet};

/// 所有合法权限常量
pub const PERMISSION_TERMINAL_INPUT: &str = "terminal:input";
pub const PERMISSION_TERMINAL_OUTPUT: &str = "terminal:output";
// v27 退役（会话引擎下沉票 10）：`terminal:observe`（提交输入行观察面，票 03 删派发点）
// 与 `session:write`（宿主会话写原语，随 `host-session` 整 interface 删除）。
/// 会话读取（前端 `session.*` 窗口原语面）：**票 10 起只剩宿主终端窗口事实**
/// （预测初始网格 / 打开 / 关闭窗口 / 窗口在场查询）——会话数据面与事件面已分别
/// 随票 08 / 09 退役（插件读会话走自家命令通道）。
pub const PERMISSION_SESSION_READ: &str = "session:read";
/// 宿主 server 在册连接清单读取（WIT `host-connection`，票 04，desktop 独有）：枚举宿主
/// WS 连接注册表的原始条目（含 `fingerprint` 设备标识、未认证连接也在册）。
///
/// **为什么单独立位**（票 04 裁决）：原挂 `session:read`，但那回答不了审计问题
/// 「谁能读到别人的连接清单」——连接在册与否与会话读写无关（会话真源已在插件登记域）。
/// 域名与权限位同源：`host-connection` ↔ `connection:read`。
pub const PERMISSION_CONNECTION_READ: &str = "connection:read";
pub const PERMISSION_UI_SIDEBAR: &str = "ui:sidebar";
pub const PERMISSION_UI_TOOLBOX: &str = "ui:toolbox";
pub const PERMISSION_UI_STATUSBAR: &str = "ui:statusbar";
pub const PERMISSION_UI_DIALOG: &str = "ui:dialog";
/// 页面工具栏项贡献（纯前端贡献面）：`ui.registerPageToolbarItem`
pub const PERMISSION_UI_PAGE_TOOLBAR: &str = "ui:pageToolbar";
/// 设置分组贡献（纯前端贡献面，无 WASM 宿主函数对应）：`ui.registerSettingsSection`
pub const PERMISSION_UI_SETTINGS: &str = "ui:settings";
pub const PERMISSION_UI_INPUT: &str = "ui:input";
/// 移动端动态路由：注册 / 跳转插件路由页（移动宿主 `addRoute` / `removeRoute`）
///
/// **移动端专属词汇**：桌面宿主没有对应 API；本常量进入桌面词表只为与
/// 双端并集真源一致，桌面侧是惰性位（无门禁、无前端方法）。
pub const PERMISSION_UI_ROUTE: &str = "ui:route";
/// 移动端返回键接管（移动宿主 `ui.onBackPressed`）
///
/// **移动端专属词汇**：桌面无对应 API，同 [`PERMISSION_UI_ROUTE`] 口径。
pub const PERMISSION_UI_BACK: &str = "ui:back";
/// 文件处理器贡献（纯前端贡献面）：`ui.registerFileHandler`
pub const PERMISSION_UI_FILE_HANDLER: &str = "ui:fileHandler";
pub const PERMISSION_NETWORK_HTTP: &str = "network:http";
/// 浏览器渲染（WIT `host-browser` 的 `fetch-rendered`）：宿主在隔离浏览器进程里
/// 导航到目标页并回取文本。比 `network:http` 多出「执行页面内固定提取脚本」与
/// 「跟随导航 / 重定向」两面，SSRF 与资源占用面更大，故独立成位、fail-closed；
/// 与 `network:http` **不互相隐含**（声明其一不自动获得另一）。移动端契约同形，
/// 但实现恒返回 `browser.unsupported`。
pub const PERMISSION_NETWORK_BROWSER: &str = "network:browser";
pub const PERMISSION_STORAGE: &str = "storage";
pub const PERMISSION_FS_READ: &str = "fs:read";
pub const PERMISSION_FS_WRITE: &str = "fs:write";
/// 系统文件选择器（WIT `host-platform` 的 `pick-files` / `pick-folders`）：
/// 调起**系统原生**对话框（Windows IFileDialog / Linux
/// xdg-desktop-portal），用户可在**整盘任意位置**浏览与选择。
///
/// **为什么单独立位**（与 `fs:read` / `fs:write` 分域）：
/// - 「能调起选择器」与「能读写任意路径」是两种权力。前者只让插件把用户**已经
///   亲手选中**的路径拿到手（拿到后仍要过 `fs_auth` 授权校验），后者是任意路径
///   读写。合成一位会让「只想让用户挑一个文件传出去」的插件被动获得全盘读取面；
/// - 选择器是**平台交互动作**（系统对话框由用户驱动，宿主不读任何数据），但
///   选择结果落到具体路径，因此**选择结束后必须做路径授权校验**（宿主
///   `fs_auth` 三层校验的第二/第三层）：已授权目录下的选择静默放行，未授权的
///   弹一次授权框；「记住」按**所在目录**落账，使同目录后续选择免弹。
///
/// 声明即信任「本插件会调起系统文件选择器」这一行为面；不代表任意路径读写
/// （那仍是 `fs:read` / `fs:write` 的门）。
pub const PERMISSION_FS_PICK: &str = "fs:pick";
/// 用系统查看器打开本地文件 / 定位文件（移动宿主 `system.openFile` /
/// `system.revealInDir`）
///
/// **移动端专属词汇**：桌面无对应 API；本常量进桌面词表只为双端并集一致，
/// 桌面侧是惰性位。
pub const PERMISSION_SYSTEM_OPEN: &str = "system:open";
pub const PERMISSION_BROADCAST: &str = "broadcast";
/// 定时器：注册宿主周期回调（到点调用插件 command，见 ADR 0003）
pub const PERMISSION_TIMER: &str = "timer:schedule";
/// 进程执行：在桌面端进程内 spawn 外部命令/脚本（host-process，v8）
///
/// 高危能力（执行任意命令），插件 manifest 声明即信任；
/// 每次执行由宿主全量审计日志（命令/参数/cwd/env/结果）
pub const PERMISSION_PROCESS: &str = "process:run";
/// 随包 CLI 生命周期：安装/卸载到用户 bin 目录并注册 PATH（host-app，v8）
///
/// 与 process:run 同信任域（CLI 本质是进程执行入口的封装）；
/// 幂等安装/卸载，仅操作本插件声明的文件与 PATH 条目
pub const PERMISSION_APP_CLI: &str = "app:cli";
/// 用户级 PATH 目录登记（host-app `register-path` / `unregister-path`）
///
/// 与 `app:cli` 分域：`app:cli` 管「插件随包 CLI 装到宿主默认 bin 目录」，
/// 本位管「把某个**已有目录**登记进用户 PATH」——两者写的 PATH 条目来源不同
/// （宿主 bin 目录 vs 插件自持目录，如插件自己下载的运行时）。
///
/// **必须单独立位**：PATH 是**持久化**用户环境面——一条被塞进用户 PATH 的目录
/// 会在之后每个新开的终端/进程里生效，恶意插件借此获得持久化劫持面。
/// 审批文案必须让用户看清「把某个目录加入你的用户 PATH，新开终端生效」。
pub const PERMISSION_APP_PATH: &str = "app:path";
/// 对等网络：发现/信任/拨号/收发/浏览的宿主 peer-net 能力（host-peer）
pub const PERMISSION_PEER: &str = "peer";
/// mDNS 基础能力服务（host-mdns v2）：浏览 + 广播原语，事件按属主定向投递
pub const PERMISSION_MDNS: &str = "mdns";
/// WebSocket 客户端域（host-websocket 出站连接：connect / 收发 / 关闭 / 状态查询）
///
/// 与 `ws:server` 分域：出站连接是 SSRF 面（插件可代宿主访问任意 `ws://` 地址），
/// 入站端点是在局域网新增暴露面——单权限通吃会让「只需出站」的插件被动获得
/// 入站监听能力（spec D6）
pub const PERMISSION_WS_CLIENT: &str = "ws:client";
/// WebSocket 服务端域（host-websocket 入站端点：注册 / 收发 / 广播 / 踢出 / 注销 / 清单）
pub const PERMISSION_WS_SERVER: &str = "ws:server";
/// 密钥托管（host-auth / secret-store，v15）：属主隔离的凭据读写
///
/// 认证中心语义下沉的基础权限——声明即信任宿主代管凭据（JWT 密钥 / 配对种子），
/// 插件间互不可见；密钥明文不落日志、持久化于主库 plugin_secrets 表
pub const PERMISSION_AUTH: &str = "auth";
/// 插件私有伪终端·创建域（host-pty，v16）：`spawn` / `kill`
///
/// 与 `pty:io` 分域：spawn 是「在宿主机器上执行任意命令」的高风险面
/// （与 `process:run` 同信任域），kill 决定进程生死；数据面（读写/尺寸/
/// 游标拉取/存活查询）单独一域，便于「只做输出观测」的插件最小授权
pub const PERMISSION_PTY_SPAWN: &str = "pty:spawn";
/// 插件私有伪终端·数据域（host-pty，v16）：`write` / `resize` / `ring-fetch` / `is-running`
pub const PERMISSION_PTY_IO: &str = "pty:io";
/// 宿主并发任务域（host-task，v20，desktop 独有）：`execute-batch` / `submit` /
/// `status` / `cancel` / `list-jobs`
///
/// 管「占用宿主线程池资源」这件事本身（宿主专用 OS 线程池真并行执行单元操作
/// 计划）。**双门结构**：每个单元另过其 kind 对应的既有域权限门（`fs:read` /
/// `fs:write` / `process:run` / `network:http`），仅授本权限不授域权限的插件所有
/// 单元都会失败——并发能力与数据访问能力解耦授权、解耦审计。
pub const PERMISSION_TASK_RUN: &str = "task:run";
/// 内嵌 worker 调度域（host-worker，worker 机制 / ADR 0059）：`submit` / `cancel`
///
/// 与 `task:run` 同款判据：并发能力与数据访问能力解耦授权。worker 本体是声明
/// 插件的私属子资源（manifest `workers` 块 + 插件包 `worker/` 目录），经宿主
/// 中介调用、终态经 `events-worker` 回调；submit / cancel 同门。
pub const PERMISSION_WORKER_RUN: &str = "worker:run";
/// 宿主加密引擎·AEAD 域（host-crypto，v26，desktop 独有双端偏离）：加解密 / 密钥 / nonce
pub const PERMISSION_CRYPTO_AEAD: &str = "crypto:aead";
/// 宿主加密引擎·非对称/密钥交换域（host-crypto，v26）：X25519（rsa 按需扩展）
pub const PERMISSION_CRYPTO_ASYM: &str = "crypto:asym";
/// 宿主加密引擎·密钥派生域（host-crypto，v26）：HKDF
pub const PERMISSION_CRYPTO_KDF: &str = "crypto:kdf";
/// 运行监控（WIT `host-metrics.snapshot`）：读取所有已加载插件的运行时指标快照
///
/// 只读、只含计数与 plugin_id；但可读**全局**插件维度，能推断其他应用活跃度，
/// 故单独立位（与 `session:read` 同款判据：能读到「别人在做什么」必须可单独拒绝）。
pub const PERMISSION_METRICS_READ: &str = "metrics:read";
/// 系统通知与提醒反馈（共享域契约 `host-notify`，ADR 0052 D3）：通知 / 震动 / 声音
/// 是用户打扰面，独立成位、fail-closed。无前端 API 面（WASM-only 权限）。
///
/// **双端口径**（批 2 收口，平台仓 issue #36）：真源与门禁落点在 core /
/// 移动宿主（词汇锁扫描面已扩移动宿主源码）；桌面 host-notify 实现暂无独立
/// 权限门（缺口已记录于 #36）。本位进桌面词汇是为与 core 真源集合相等
/// （词汇锁①）——桌面插件声明它当前是惰性位。
pub const PERMISSION_NOTIFY: &str = "notify";
/// 系统剪贴板读取（共享域契约 `host-clipboard`，ADR-0006）：读取剪贴板文本
///
/// 与 `clipboard:write` 分域：读是「获取其他应用放入剪贴板的数据」——用户隐私面
/// （剪贴板可能含密码 / 令牌等敏感文本），写是「把数据放入剪贴板供其他应用消费」
/// ——数据泄露面方向不同。分开授权让「只需粘贴」的插件不获得复制面，反之亦然。
/// 门禁落点 = 各端宿主 `src-tauri/src/plugin/domains/clipboard.rs` 的 `require_clipboard_read` /
/// `require_clipboard_write`（fail-closed，未声明即拒）。
pub const PERMISSION_CLIPBOARD_READ: &str = "clipboard:read";
/// 系统剪贴板写入（共享域契约 `host-clipboard`，ADR-0006）
pub const PERMISSION_CLIPBOARD_WRITE: &str = "clipboard:write";
/// 内网穿透·服务端（T06）：`host-tunnel` 的 expose / unexpose / issue-pairing-ticket
///
/// **为什么单独成位**（与 `tunnel:connect` 分域）：服务端是「在局域网/中继上新增
/// 入站暴露面」，客户端是「把远端端口映射到本机回环」——两种权力方向相反。
/// 合成一位会让「只想连别人」的应用被动获得对外暴露能力（与 `ws:client` /
/// `ws:server` 同款判据，spec D6）。
///
/// 未声明本位的应用**永远 lan-only**：即使对端已匹配，也不能登记暴露规则。
/// 本位不携带「允许外网」语义——`allowWan` 是应用设置经 `tunnel.configure` 写入
/// 的通道配置，关闭它只关外网通道，不改变加密（加密永久强制）。
pub const PERMISSION_TUNNEL_SERVE: &str = "tunnel:serve";
/// 内网穿透·客户端（T06）：`host-tunnel` 的 connect / close
///
/// 客户端只在本机 `127.0.0.1` 起临时端口（不变量 1），但会把远端端口映射成
/// 本机可访问面，且拨号可消耗中继带宽；故与应用侧配对语义分开授权。
pub const PERMISSION_TUNNEL_CONNECT: &str = "tunnel:connect";
/// 内网穿透·只读探测（T19）：`host-tunnel` 的 probe-relay
///
/// **为什么不复用 `tunnel:connect`**：connect 能把任意远端端口映射到本机回环，
/// 那是比「测一下通不通」大得多的权力；配置中心（`servers/net-config`）只为一
/// 个诊断按钮，不应获得端口映射能力。本位不蕴含任何写面。
pub const PERMISSION_TUNNEL_PROBE: &str = "tunnel:probe";
/// 通用应用调用桥（前端贡献面，无 WASM 宿主函数对应）：`AppControlAPI`
///
/// 允许插件前端调用**其他应用已声明**的应用命令（列应用 / 调声明工具 / 打开
/// 应用），宿主做白名单与审计。**强权限**：持有者可代表用户触发目标应用的
/// 已声明命令，审批文案必须写明这一点，不能弱化成「读取应用信息」。
///
/// 门禁落点：宿主桥实现（桌面 `AppControlAPI` 注入前的权限校验、移动插件
/// 上下文注入处）；未声明本位的插件前端拿不到 `apps` 桥。
pub const PERMISSION_APPS_CONTROL: &str = "apps:control";
/// 全局入口贡献（纯前端贡献面，无 WASM 宿主函数对应）：manifest
/// `contributes.globalEntries` 在壳的全局入口区登记入口
///
/// 入口只对「已安装、已启用、激活成功」的应用渲染；停用即消失。
/// 门禁落点：宿主聚合 `globalEntries` 时按本位过滤。
pub const PERMISSION_UI_GLOBAL_ENTRY: &str = "ui:globalEntry";

/// 音频采集（WIT `host-audio` 的 open/start/stop/close）：占用麦克风的高风险面
pub const PERMISSION_AUDIO_CAPTURE: &str = "audio:capture";
/// 音频数据面 / 元数据面（WIT `host-audio` 的 list-devices/status/ring-fetch/level）
pub const PERMISSION_AUDIO_IO: &str = "audio:io";

/// 权限词汇反射表：`(常量标识符, 权限串)`
///
/// 标识符由 `stringify!` 取自常量本身，与值同源、不可能漂移。有了这一列，宿主测试
/// 就能把「源码里出现的 `PERMISSION_*` 引用」机械还原成权限串，从而断言
/// 「每一条词汇都有真实门禁落点」（见桌面 `src-tauri/src/plugin/permission.rs` 的词汇漂移锁），
/// 而不需要再手抄一份清单。
pub const PERMISSION_VOCABULARY: &[(&str, &str)] = &[
    (
        stringify!(PERMISSION_TERMINAL_INPUT),
        PERMISSION_TERMINAL_INPUT,
    ),
    (
        stringify!(PERMISSION_TERMINAL_OUTPUT),
        PERMISSION_TERMINAL_OUTPUT,
    ),
    (stringify!(PERMISSION_SESSION_READ), PERMISSION_SESSION_READ),
    (
        stringify!(PERMISSION_CONNECTION_READ),
        PERMISSION_CONNECTION_READ,
    ),
    (stringify!(PERMISSION_UI_SIDEBAR), PERMISSION_UI_SIDEBAR),
    (stringify!(PERMISSION_UI_TOOLBOX), PERMISSION_UI_TOOLBOX),
    (stringify!(PERMISSION_UI_STATUSBAR), PERMISSION_UI_STATUSBAR),
    (stringify!(PERMISSION_UI_DIALOG), PERMISSION_UI_DIALOG),
    (
        stringify!(PERMISSION_UI_PAGE_TOOLBAR),
        PERMISSION_UI_PAGE_TOOLBAR,
    ),
    (stringify!(PERMISSION_UI_SETTINGS), PERMISSION_UI_SETTINGS),
    (stringify!(PERMISSION_UI_INPUT), PERMISSION_UI_INPUT),
    (stringify!(PERMISSION_UI_ROUTE), PERMISSION_UI_ROUTE),
    (stringify!(PERMISSION_UI_BACK), PERMISSION_UI_BACK),
    (
        stringify!(PERMISSION_UI_FILE_HANDLER),
        PERMISSION_UI_FILE_HANDLER,
    ),
    (stringify!(PERMISSION_NETWORK_HTTP), PERMISSION_NETWORK_HTTP),
    (
        stringify!(PERMISSION_NETWORK_BROWSER),
        PERMISSION_NETWORK_BROWSER,
    ),
    (stringify!(PERMISSION_STORAGE), PERMISSION_STORAGE),
    (stringify!(PERMISSION_FS_READ), PERMISSION_FS_READ),
    (stringify!(PERMISSION_FS_WRITE), PERMISSION_FS_WRITE),
    (stringify!(PERMISSION_FS_PICK), PERMISSION_FS_PICK),
    (stringify!(PERMISSION_SYSTEM_OPEN), PERMISSION_SYSTEM_OPEN),
    (stringify!(PERMISSION_BROADCAST), PERMISSION_BROADCAST),
    (stringify!(PERMISSION_TIMER), PERMISSION_TIMER),
    (stringify!(PERMISSION_PROCESS), PERMISSION_PROCESS),
    (stringify!(PERMISSION_APP_CLI), PERMISSION_APP_CLI),
    (stringify!(PERMISSION_APP_PATH), PERMISSION_APP_PATH),
    (stringify!(PERMISSION_PEER), PERMISSION_PEER),
    (stringify!(PERMISSION_MDNS), PERMISSION_MDNS),
    (stringify!(PERMISSION_WS_CLIENT), PERMISSION_WS_CLIENT),
    (stringify!(PERMISSION_WS_SERVER), PERMISSION_WS_SERVER),
    (stringify!(PERMISSION_AUTH), PERMISSION_AUTH),
    (stringify!(PERMISSION_PTY_SPAWN), PERMISSION_PTY_SPAWN),
    (stringify!(PERMISSION_PTY_IO), PERMISSION_PTY_IO),
    (stringify!(PERMISSION_TASK_RUN), PERMISSION_TASK_RUN),
    (stringify!(PERMISSION_WORKER_RUN), PERMISSION_WORKER_RUN),
    (stringify!(PERMISSION_CRYPTO_AEAD), PERMISSION_CRYPTO_AEAD),
    (stringify!(PERMISSION_CRYPTO_ASYM), PERMISSION_CRYPTO_ASYM),
    (stringify!(PERMISSION_CRYPTO_KDF), PERMISSION_CRYPTO_KDF),
    (stringify!(PERMISSION_METRICS_READ), PERMISSION_METRICS_READ),
    (stringify!(PERMISSION_NOTIFY), PERMISSION_NOTIFY),
    (
        stringify!(PERMISSION_CLIPBOARD_READ),
        PERMISSION_CLIPBOARD_READ,
    ),
    (
        stringify!(PERMISSION_CLIPBOARD_WRITE),
        PERMISSION_CLIPBOARD_WRITE,
    ),
    (stringify!(PERMISSION_TUNNEL_SERVE), PERMISSION_TUNNEL_SERVE),
    (
        stringify!(PERMISSION_TUNNEL_CONNECT),
        PERMISSION_TUNNEL_CONNECT,
    ),
    (stringify!(PERMISSION_TUNNEL_PROBE), PERMISSION_TUNNEL_PROBE),
    (
        stringify!(PERMISSION_AUDIO_CAPTURE),
        PERMISSION_AUDIO_CAPTURE,
    ),
    (stringify!(PERMISSION_AUDIO_IO), PERMISSION_AUDIO_IO),
    (stringify!(PERMISSION_APPS_CONTROL), PERMISSION_APPS_CONTROL),
    (
        stringify!(PERMISSION_UI_GLOBAL_ENTRY),
        PERMISSION_UI_GLOBAL_ENTRY,
    ),
];

/// 合法权限集合 — 桌面端权限词汇的**唯一真源**（由 [`PERMISSION_VOCABULARY`] 派生）
///
/// 未列入本表的权限在 [`PermissionManager::grant_permissions`] 授权时被静默过滤，
/// 因此 manifest 声明了这里没有的字段等于没声明（票 01 的词汇清零即为此而设）。
/// 新增/拆分权限位只需在反射表加一行，再重跑生成器（见模块头），
/// 否则宿主词汇漂移锁转红。
const fn valid_permissions() -> [&'static str; PERMISSION_VOCABULARY.len()] {
    let mut out = [""; PERMISSION_VOCABULARY.len()];
    let mut i = 0;
    while i < out.len() {
        out[i] = PERMISSION_VOCABULARY[i].1;
        i += 1;
    }
    out
}

pub static VALID_PERMISSIONS: &[&str] = &valid_permissions();

/// 权限到 API 方法的映射
///
/// 两种消费者共用本表（生成物由前端与打包 CLI 各自读取）：
/// - **前端 context API 面**（活锁）：`ui.*` / `session.*` / `terminal.*` / `storage.*`
///   / `http.*` 这些名字就是插件前端实际调用的方法名，宿主前端
///   `src/plugin/context.ts` 的 `requirePermission` 按本表快速失败；
/// - **`PermissionManager::check_api` 审计名**：`pty.*` / `ws.*` / `peer.*` / `mdns.*`
///   等 WASM-only 方法无前端调用点，登记于此仅作审计与互调面口径，
///   实际门禁在 host_impl 各函数入口的 `check_permission`。
///
/// 表内每个权限都必有一条门禁落点（前端 `requirePermission` 或 host_impl
/// `check_permission`）——无落点的权限位由宿主词汇漂移锁拒绝。
pub static PERMISSION_API_MAP: &[(&str, &[&str])] = &[
    // 票 08：`terminal.sendInput` 随宿主输入通道（`plugin_terminal_send_input`）
    // 注销——插件写自家会话输入走自有命令通道（不受本表管辖）。
    (PERMISSION_TERMINAL_INPUT, &["terminal.onInput"]),
    (PERMISSION_TERMINAL_OUTPUT, &["terminal.onOutput"]),
    (
        PERMISSION_SESSION_READ,
        &[
            // 票 08：`session.list` / `session.get` 随宿主会话数据命令面注销
            // （插件读会话走自有命令通道 `session.list` / `session.get`）。
            // 票 09：`session.onStatusChange` 随内核状态订阅转接通道注销。
            // 本表剩下的全是**宿主窗口事实**（窗口本体 / 字体测量在宿主，
            // spec D3）：预测初始网格 / 打开 / 关闭宿主终端窗口 / 窗口在场查询。
            "session.predictTerminalSize",
            "session.openTerminal",
            "session.closeTerminal",
            "session.isTerminalOpen",
        ],
    ),
    (
        PERMISSION_UI_SIDEBAR,
        &["ui.registerSidebarPanel", "ui.registerPage"],
    ),
    (PERMISSION_UI_TOOLBOX, &["ui.registerToolboxPage"]),
    (
        PERMISSION_UI_STATUSBAR,
        &["ui.registerStatusBarItem", "ui.registerTitleBarItem"],
    ),
    (PERMISSION_UI_DIALOG, &["ui.showDialog"]),
    (PERMISSION_UI_PAGE_TOOLBAR, &["ui.registerPageToolbarItem"]),
    (PERMISSION_UI_SETTINGS, &["ui.registerSettingsSection"]),
    (
        PERMISSION_UI_INPUT,
        &[
            "ui.registerInputExtension",
            "ui.registerTerminalToolbarItem",
        ],
    ),
    (PERMISSION_UI_FILE_HANDLER, &["ui.registerFileHandler"]),
    (PERMISSION_NETWORK_HTTP, &["http.registerEndpoint"]),
    // 浏览器渲染：WIT 原语 `fetch-rendered`（能力域审计名 `host_browser_fetch_rendered`），
    // 前端面无对应贡献方法，条目按「无方法省略」约定不入表；门禁派生走 manifest-gen
    // 的 WIT 名正则
    (
        PERMISSION_STORAGE,
        &[
            "storage.get",
            "storage.set",
            "storage.delete",
            "storage.flush",
        ],
    ),
    // 票 08（websocket 业务下沉）：`broadcast.sync` 随 host-events.broadcast-sync
    // 退役（插件事件走 bus/emit）——PERMISSION_BROADCAST 不再映射任何宿主方法。
    // `broadcast` 位保留：前端 events.on/emit 仍经 manifest-gen FRONTEND_PERMISSION_RULES
    // 声明它（apiMap 空清单按 api_map_keys_must_be_known_permissions 约定省略条目）。
    (PERMISSION_FS_READ, &["fs.read", "fs.copy"]),
    (PERMISSION_FS_WRITE, &["fs.write", "fs.copy"]),
    // 系统文件选择器（WASM-only：宿主 `host-platform.pick-*`，无前端调用点）。
    // 与权限位同源命名，前缀 `platform.` 区别于 `fs.*`（后者是 host-fs 域）
    (
        PERMISSION_FS_PICK,
        &[
            "platform.pickFiles",
            "platform.pickFolder",
            "platform.pickFolders",
        ],
    ),
    (PERMISSION_TIMER, &["timer.register"]),
    (PERMISSION_PROCESS, &["process.run", "process.kill"]),
    (PERMISSION_APP_CLI, &["app.cliInstall", "app.cliUninstall"]),
    // 用户级 PATH 目录登记：审批文案必须点明「新开终端生效」（持久化用户环境面）
    (
        PERMISSION_APP_PATH,
        &["app.pathRegister", "app.pathUnregister"],
    ),
    (
        PERMISSION_PEER,
        &[
            "peer.listDevices",
            "peer.dial",
            "peer.disconnect",
            "peer.respondConsent",
            "peer.listTrusted",
            "peer.revokeTrusted",
            "peer.sendFiles",
            "peer.listTransfers",
            "peer.cancelTransfer",
            "peer.retryTransfer",
            "peer.clearTransferHistory",
            "peer.listReceiving",
            "peer.respondTransfer",
            "peer.cancelReceiving",
            "peer.clearReceivingHistory",
            "peer.getReceiveSettings",
            "peer.setReceivePolicy",
            "peer.listSharedDirectories",
            "peer.removeSharedDirectory",
            "peer.addSharedDirectory",
            "peer.listSharedRoots",
            "peer.browseDirectory",
            "peer.pullFiles",
            "peer.pickFiles",
            // ADR 0022 v2 新增原语
            "peer.dialEndpoint",
            "peer.close",
            "peer.setSharedRoots",
        ],
    ),
    (
        PERMISSION_MDNS,
        &[
            "mdns.browse",
            "mdns.stopBrowse",
            "mdns.advertise",
            "mdns.stopAdvertise",
            "mdns.isAdvertising",
        ],
    ),
    (
        PERMISSION_WS_CLIENT,
        &[
            "ws.connect",
            "ws.sendText",
            "ws.sendBinary",
            "ws.close",
            "ws.isConnected",
        ],
    ),
    (
        PERMISSION_WS_SERVER,
        &[
            "ws.registerEndpoint",
            "ws.sendTextToClient",
            "ws.sendBinaryToClient",
            "ws.broadcastText",
            "ws.broadcastBinary",
            "ws.closeClient",
            "ws.unregisterEndpoint",
            "ws.listClients",
            "ws.listEndpoints",
        ],
    ),
    (PERMISSION_PTY_SPAWN, &["pty.spawn", "pty.kill"]),
    (
        PERMISSION_PTY_IO,
        &["pty.write", "pty.resize", "pty.ringFetch", "pty.isRunning"],
    ),
    (
        PERMISSION_CRYPTO_AEAD,
        &[
            "crypto.aeadEncrypt",
            "crypto.aeadDecrypt",
            "crypto.aeadGenerateKey",
            "crypto.aeadGenerateNonce",
        ],
    ),
    (
        PERMISSION_CRYPTO_ASYM,
        &["crypto.keyAgreementGenerate", "crypto.keyAgreementShared"],
    ),
    (PERMISSION_CRYPTO_KDF, &["crypto.kdfDerive"]),
    // 运行监控（WASM-only：宿主 `host-metrics.snapshot`，无前端调用点）
    (PERMISSION_METRICS_READ, &["metrics.snapshot"]),
    // 系统剪贴板读写（WASM-only：宿主 `host-clipboard.read-text/write-text`，无前端调用点）。
    // 门禁落点 = 各端 `src-tauri/src/plugin/domains/clipboard.rs` 的 Host impl 首行（同 notify 范式）。
    // 读 / 写分域授权：「只需粘贴」的插件不获得复制面，反之亦然（ADR-0006）。
    (PERMISSION_CLIPBOARD_READ, &["clipboard.readText"]),
    (PERMISSION_CLIPBOARD_WRITE, &["clipboard.writeText"]),
    // 内网穿透（T06）：服务端 / 客户端分域授权。`status` 与 `configure` 允许
    // 任一权限——它们是只读投影与通道配置，不单独构成暴露面，故不登记为某一位
    // 专属的审计名（门禁在 `tunnel/plugin_binding.rs` 的 `require_either`）。
    (
        PERMISSION_TUNNEL_SERVE,
        &[
            "tunnel.expose",
            "tunnel.unexpose",
            "tunnel.issuePairingTicket",
        ],
    ),
    (
        PERMISSION_TUNNEL_CONNECT,
        &["tunnel.connect", "tunnel.close"],
    ),
    // T19：只读连通性探测（与 serve / connect 都不共享权力面）
    (PERMISSION_TUNNEL_PROBE, &["tunnel.probeRelay"]),
    // 通用应用调用桥（前端贡献面）：`AppControlAPI` 的三个方法都是前端注入面，
    // 无 WASM 宿主函数；门禁落点 = 宿主桥实现（注入前校验本位 + 白名单 + 审计）。
    (
        PERMISSION_APPS_CONTROL,
        &["apps.list", "apps.invoke", "apps.open"],
    ),
    // `ui:globalEntry` 是纯 manifest 贡献面（contributes.globalEntries），无前端
    // API 方法，按「无 API 方法的权限省略映射条目」约定不登记（同 `broadcast`）。
    // 内嵌 worker 调度（WASM-only：宿主 `host-worker.submit/cancel`，无前端调用点）
    (PERMISSION_WORKER_RUN, &["worker.submit", "worker.cancel"]),
];

/// 权限管理器
pub struct PermissionManager {
    /// 插件 ID → 已授予的权限集合
    granted: std::sync::RwLock<HashMap<String, HashSet<String>>>,
}

impl PermissionManager {
    pub fn new() -> Self {
        Self {
            granted: std::sync::RwLock::new(HashMap::new()),
        }
    }

    /// 为插件授权（从 manifest permissions 字段解析，过滤非法权限）
    ///
    /// 只授予 manifest 声明且在本表内的权限——**没有任何默认授予**（票 02：
    /// 旧形态在此无条件塞进 `storage`，使主库/私有库权限门恒过，
    /// 「manifest 声明即信任」变成了「不声明也有」）。
    /// 词汇表外的声明会被过滤，调用方（宿主激活路径）负责把被过滤项告警出来，
    /// 不允许静默丢弃。
    pub fn grant_permissions(&self, plugin_id: &str, requested: &[String]) -> HashSet<String> {
        let valid_set: HashSet<&str> = VALID_PERMISSIONS.iter().copied().collect();
        let granted: HashSet<String> = requested
            .iter()
            .filter(|p| valid_set.contains(p.as_str()))
            .cloned()
            .collect();

        let mut lock = self.granted.write().unwrap_or_else(|e| e.into_inner());
        lock.insert(plugin_id.to_string(), granted.clone());

        granted
    }

    /// 检查插件是否拥有指定权限
    pub fn check(&self, plugin_id: &str, permission: &str) -> bool {
        let lock = self.granted.read().unwrap_or_else(|e| e.into_inner());
        lock.get(plugin_id)
            .map(|perms| perms.contains(permission))
            .unwrap_or(false)
    }

    /// 检查插件是否拥有调用指定 API 方法的权限
    pub fn check_api(&self, plugin_id: &str, api_method: &str) -> bool {
        let lock = self.granted.read().unwrap_or_else(|e| e.into_inner());
        let perms = match lock.get(plugin_id) {
            Some(p) => p,
            None => return false,
        };

        for (perm, apis) in PERMISSION_API_MAP {
            if apis.iter().any(|a| *a == api_method) {
                return perms.contains(*perm);
            }
        }
        false
    }

    /// 移除插件的权限（停用时调用）
    pub fn revoke_all(&self, plugin_id: &str) {
        let mut lock = self.granted.write().unwrap_or_else(|e| e.into_inner());
        lock.remove(plugin_id);
    }

    /// 获取插件的已授予权限列表
    pub fn get_granted(&self, plugin_id: &str) -> HashSet<String> {
        let lock = self.granted.read().unwrap_or_else(|e| e.into_inner());
        lock.get(plugin_id).cloned().unwrap_or_default()
    }
}

impl Default for PermissionManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_grant_filters_invalid() {
        let pm = PermissionManager::new();
        let granted = pm.grant_permissions(
            "test-plugin",
            &[
                "terminal:input".to_string(),
                "invalid:permission".to_string(),
            ],
        );
        assert!(granted.contains("terminal:input"));
        assert!(!granted.contains("invalid:permission"));
        // 票 02：storage 不再是「人人自动持有」的默认位
        assert!(
            !granted.contains(PERMISSION_STORAGE),
            "storage 不得再被默认授予——它曾是主库/私有库权限门恒过的根因"
        );
    }

    /// 票 02 反例：不声明就没有，声明了才给（无默认授予、无隐式扩权）
    #[test]
    fn storage_is_not_granted_unless_declared() {
        let pm = PermissionManager::new();
        pm.grant_permissions("quiet-plugin", &[]);
        assert!(!pm.check("quiet-plugin", PERMISSION_STORAGE));
        assert!(!pm.check_api("quiet-plugin", "storage.get"));

        pm.grant_permissions("loud-plugin", &[PERMISSION_STORAGE.to_string()]);
        assert!(pm.check("loud-plugin", PERMISSION_STORAGE));
        assert!(pm.check_api("loud-plugin", "storage.get"));
    }

    /// 票 02：主库面与私有库面是两个位，互不代持
    #[test]
    fn test_check_permission() {
        let pm = PermissionManager::new();
        pm.grant_permissions("test-plugin", &["terminal:input".to_string()]);
        assert!(pm.check("test-plugin", "terminal:input"));
        assert!(!pm.check("test-plugin", "terminal:output"));
    }

    #[test]
    fn test_check_api() {
        let pm = PermissionManager::new();
        pm.grant_permissions("test-plugin", &["terminal:input".to_string()]);
        // 票 08（session-engine 线）：`terminal.sendInput` 已随宿主输入通道退役，
        // 词汇表 apiMap 现挂 `terminal.onInput`——断言跟演，否则 SDK 门禁恒红
        assert!(pm.check_api("test-plugin", "terminal.onInput"));
        assert!(!pm.check_api("test-plugin", "terminal.onOutput"));
    }

    #[test]
    fn test_revoke_all() {
        let pm = PermissionManager::new();
        pm.grant_permissions("test-plugin", &["terminal:input".to_string()]);
        pm.revoke_all("test-plugin");
        assert!(!pm.check("test-plugin", "terminal:input"));
    }

    #[test]
    fn test_unknown_plugin_has_no_permissions() {
        let pm = PermissionManager::new();
        assert!(!pm.check("unknown", "storage"));
        assert!(!pm.check_api("unknown", "storage.get"));
    }

    /// 票 01：词汇表由反射表派生，两处必须逐项同序一致（加位只改一张表）
    #[test]
    fn valid_permissions_are_derived_from_vocabulary_table() {
        assert_eq!(
            VALID_PERMISSIONS.len(),
            PERMISSION_VOCABULARY.len(),
            "VALID_PERMISSIONS 与 PERMISSION_VOCABULARY 条数不符"
        );
        for ((ident, value), perm) in PERMISSION_VOCABULARY.iter().zip(VALID_PERMISSIONS.iter()) {
            assert_eq!(value, perm, "反射表与派生词汇顺序不符");
            assert!(
                ident.starts_with("PERMISSION_"),
                "反射表标识符 {ident} 不是 PERMISSION_* 常量"
            );
        }
    }

    /// 票 01：前端确有门禁落点的贡献面权限必须在词汇表内
    ///
    /// `ui:pageToolbar` / `ui:fileHandler` 曾只存在于前端手抄清单：插件声明了却在
    /// 授权时被过滤，宿主侧等于零权限，正是「声明即静默丢弃」的形态。
    #[test]
    fn frontend_contribution_permissions_survive_grant() {
        for perm in [
            PERMISSION_UI_PAGE_TOOLBAR,
            PERMISSION_UI_FILE_HANDLER,
            PERMISSION_UI_SETTINGS,
            PERMISSION_UI_INPUT,
            PERMISSION_UI_SIDEBAR,
            PERMISSION_UI_DIALOG,
        ] {
            let pm = PermissionManager::new();
            let granted = pm.grant_permissions("com.wasmnest.contrib", &[perm.to_string()]);
            assert!(
                granted.contains(perm),
                "{perm} 声明后被过滤——SDK 词汇表缺位"
            );
        }
    }

    /// 选择器位与读写位是**三把独立的钥匙**：调起系统选择器、读、写互不代持。
    ///
    /// 判据（选择器单独立位的理由，见常量文档）：选择器只交付「用户亲手选中的
    /// 路径」，而「任意路径读写」是另一种权力。合成一位会让只想让用户挑文件的
    /// 插件被动获得全盘读取面。
    #[test]
    fn pick_bit_is_independent_from_read_and_write() {
        let pm = PermissionManager::new();
        pm.grant_permissions("com.wasmnest.pick-only", &[PERMISSION_FS_PICK.to_string()]);
        assert!(pm.check("com.wasmnest.pick-only", PERMISSION_FS_PICK));
        assert!(
            !pm.check("com.wasmnest.pick-only", PERMISSION_FS_READ),
            "声明 fs:pick 不得顺带获得任意路径读"
        );
        assert!(!pm.check("com.wasmnest.pick-only", PERMISSION_FS_WRITE));

        // 不声明就没有：选择器位同样没有默认授予
        pm.grant_permissions("com.wasmnest.no-pick", &[PERMISSION_FS_READ.to_string()]);
        assert!(!pm.check("com.wasmnest.no-pick", PERMISSION_FS_PICK));

        // 持 fs:read 的插件不得因此拿到选择器面
        assert!(!pm.check_api("com.wasmnest.no-pick", "platform.pickFiles"));
        pm.grant_permissions("com.wasmnest.pick-api", &[PERMISSION_FS_PICK.to_string()]);
        assert!(pm.check_api("com.wasmnest.pick-api", "platform.pickFiles"));
        assert!(pm.check_api("com.wasmnest.pick-api", "platform.pickFolder"));
        assert!(pm.check_api("com.wasmnest.pick-api", "platform.pickFolders"));
    }

    /// 票 01：每条有 API 映射的权限，其映射键必须与词汇表同名（不认陌生键）
    #[test]
    fn api_map_keys_must_be_known_permissions() {
        for (perm, apis) in PERMISSION_API_MAP {
            assert!(
                VALID_PERMISSIONS.contains(perm),
                "PERMISSION_API_MAP 含词汇表外的键 {perm}"
            );
            assert!(
                !apis.is_empty(),
                "{perm} 登记了空 API 清单（应直接省略该条目）"
            );
        }
    }

    /// ADR-0006：剪贴板读 / 写分域进词汇表（能力仓真源已有，SDK 不得再落后）
    #[test]
    fn clipboard_vocabulary_registered() {
        assert!(VALID_PERMISSIONS.contains(&PERMISSION_CLIPBOARD_READ));
        assert!(VALID_PERMISSIONS.contains(&PERMISSION_CLIPBOARD_WRITE));
        let read = PERMISSION_API_MAP
            .iter()
            .find(|(perm, _)| *perm == PERMISSION_CLIPBOARD_READ)
            .expect("clipboard:read 应在 API 映射表内");
        assert_eq!(read.1, &["clipboard.readText"]);
        let write = PERMISSION_API_MAP
            .iter()
            .find(|(perm, _)| *perm == PERMISSION_CLIPBOARD_WRITE)
            .expect("clipboard:write 应在 API 映射表内");
        assert_eq!(write.1, &["clipboard.writeText"]);
    }
}
