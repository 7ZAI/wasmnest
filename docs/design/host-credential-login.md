# 宿主受控登录窗口（`host-browser-login`）Spec

> **目的**：把「用户在弹出的可见窗口里完成第三方站点登录，宿主把该站点的 cookie 交给插件」做成一条应用无关的宿主通用原语，替代 news 当前的手工复制 Cookie。
>
> **性质**：跨仓提案（平台仓为主体）。WIT 真源在能力仓 `../wasmnest-lib/wasmnest-server-browser/wit/browser.wit`；桌面实现在平台仓；消费方在应用仓 news。本文只定义形状、闸门、实现路径与验收口径，不替代真源。
>
> **依据（2026-12-01 代码核查）**：`news` 凭据面（`../wasmnest-apps/apps/news`）、平台仓宿主浏览器能力（`wasmnest-desktop/src-tauri/src/browser_runtime.rs`、`plugin/browser.rs`）、Tauri 2.12.4 与 webkit2gtk 2.0.2 本地 crate 源码、`docs/contracts.md` / `docs/security.md` / `docs/architecture.md`。
>
> **范围**：桌面端落地；契约双端同形，移动端本期显式 `unsupported`。不改变 news 已交付的 v1 能力。

---

## 0. 一句话总结

宿主新增 `host-browser-login.open`：插件传一个 origin，宿主打开**可见且按插件隔离 profile** 的 WebView 登录窗口；用户完成登录并关闭窗口后，宿主只归还该 origin 的 cookie 列表，插件自行校验必需键并保存。宿主不判断「登录成功」、不落盘、不记日志。

---

## 1. 背景与现状

### 1.1 现状

- news 支持 8 个需要登录态的平台：源（X / Instagram）与热榜（微博 / 抖音 / 小红书 / X / Instagram / YouTube）。
- 凭据全部靠用户手工从浏览器 DevTools 复制 Cookie / Bearer，粘贴进 `desktop/src/components/CredentialForm.vue`，明文落 `plugin.db.credentials`。
- 不存在任何自动获取路径：不读系统浏览器 cookie 库、不扫码、不 OAuth、不内嵌登录窗。
- 宿主已有无头浏览器 sidecar（Obscura + CDP，`browser_runtime.rs`），但无头、每次渲染前 `Network.clearBrowserCookies`，不能承载交互登录。

### 1.2 为什么不是其他方案

| 方案 | 否决理由 |
| --- | --- |
| 各平台官方 OAuth | 微博 / 抖音 / 小红书 / Instagram / YouTube 均不向第三方开放网页登录态；X 需开发者应用审核且拿不到网页 cookie。开放平台审核属产品语义，不是通用机制。 |
| 读系统浏览器 cookie 库 | 需 `fs:read` + 各浏览器库解密（DPAPI / Keychain / secret-service），跨平台成本与安全审查成本高；且插件不应获得用户全站 cookie。 |
| 复用 Obscura 无头浏览器 | 用户看不见窗口，无法输入密码或扫码；且契约无 cookie 字段、渲染前主动清 Cookie。 |
| 应用内 iframe | 跨域读不到 cookie；主流平台拒绝被 iframe 嵌入。 |

### 1.3 目标

1. 一条通用原语，任何应用可调用，不携带 news 业务语义。
2. 登录过程用户可见、可取消；窗口显示的站点身份不可被调用方伪装。
3. 只归还调用方请求的 origin 的 cookie；不泄露用户其他站点登录态。
4. 宿主不落盘、不日志、不缓存 cookie；会话结束即销毁窗口 profile。
5. news 侧一次点击完成「打开登录 → 取 cookie → 校验 → 保存」，与现有凭据表单共存。

### 1.4 非目标

- 不做自动登录、自动续期、后台静默刷新。
- 不做平台风控绕过；登录失败即显性报错，不降级为匿名。
- 不做系统浏览器 cookie 导入。
- 不解释「登录是否成功」；成功判定归调用方（例如 news 校验 `sessionid` / `ct0` / `SUB` / `web_session`）。
- 移动端本期不实现真实能力（契约同形，stub 返回 `unsupported`）。

---

## 2. 需求

### 2.1 用户故事

- 作为 news 用户，我在凭据表单点「浏览器登录」，窗口打开对应平台登录页；我完成扫码或密码登录后关闭窗口，凭据自动保存并显示掩码。
- 作为用户，我能清楚看到当前窗口登录的是哪个站点；窗口跳到其他站点时，标题同步显示当前 host。
- 作为用户，我随时可关闭窗口取消；取消不产生半截凭据。
- 作为其他应用的开发者，我调用同一原语完成任意站点的登录态获取，不需要 news 的映射表。

### 2.2 功能需求

| 编号 | 需求 | 验收 |
| --- | --- | --- |
| F1 | 插件可请求打开指定 origin 的登录窗口 | 窗口可见、加载该 origin、标题含 host |
| F2 | 用户在窗口内完成登录 | 窗口内可正常交互、扫码、输入 |
| F3 | 窗口关闭后归还原 origin 的 cookie | 返回列表只含 domain-match / path-match 的 cookie |
| F4 | 调用方可取消 / 超时关闭 | 返回稳定的取消 / 超时错误码，无残留窗口 |
| F5 | 会话结束销毁 profile | 临时目录被删除，磁盘无长期登录态 |
| F6 | 移动端同契约返回 `unsupported` | 应用可据错误码展示「仅桌面可用」 |
| F7 | news 一键登录 | 桌面凭据表单新增按钮；成功后凭据列表出现掩码 |

### 2.3 非功能需求

- **安全**：见 §5，全部为硬约束。
- **性能**：窗口冷启动 ≤ 3 s（不含组件下载）；cookie 读取 ≤ 500 ms。
- **可观测**：只记 `plugin_id` / `origin` / `outcome` / `duration_ms` / `cookie_count`，不记 cookie 名值。
- **兼容**：不改变现有 `host-browser.fetch-rendered` 的契约与行为。

---

## 3. 归属裁定（AGENTS.md §2）

| 三问 | 结论 |
| --- | --- |
| ① 离宿主能实现吗？ | 不能。插件没有建窗、读 WebView cookie 的权限面；宿主必须提供。 |
| ② 携带产品语义吗？ | 不。宿主只回答「打开哪个 origin、归还哪些 cookie」；「这是微博、登录是否成功、怎么存」全部在 news。未命中 B1–B6。 |
| ③ 满足宿主准入吗？ | WIT 纯增量（同包新增 interface）；权限独立门禁；停用可回收（窗口随插件停用关闭）。 |

结论：机制落平台仓宿主侧，news 只做调度与校验。

---

## 4. 契约设计

### 4.1 包与分片选择

- 复用包 `wasmnest:browser`，**新增 interface `host-browser-login`**，加入现有 world `cap-browser`。
- 版本 `0.0.1` → `0.1.0`（interface 增删 = minor，按 ADR 0061 / 0051 D4）。
- 不新开 package 的理由：与 `host-browser` 共享 WebView / 窗口 / 组件基础设施；`compose.json` 与 manifest 不新增分片；独立权限位已满足最小声明。
- 不放进 `host-browser` interface 的理由：渲染提取与交互登录的内核不同（无头 sidecar vs 可见 WebView），合并会让权限位无法按风险拆分。

### 4.2 WIT 草案（评审输入，真源以能力仓为准）

```wit
package wasmnest:browser@0.1.0;

/// 受控登录窗口（桌面实现；移动端返回 browser-login.unsupported）
interface host-browser-login {
    record login-request {
        /// 只接受 http(s) origin，禁止 path / query / fragment
        origin: string,
        /// 宿主展示的调用方标题；宿主另行强制附加当前 host
        title: string,
        /// 总超时；宿主收敛到 30_000..=900_000 毫秒
        timeout-ms: u32,
    }

    record cookie {
        name: string,
        value: string,
        domain: string,
        path: string,
        secure: bool,
        http-only: bool,
        /// Unix 秒；会话 cookie 为 none
        expires-at: option<u64>,
    }

    record login-result {
        /// 用户关闭窗口时的最终 URL
        final-url: string,
        /// 只含初始 origin 的 domain-match / path-match cookie
        cookies: list<cookie>,
        /// true = cookie 数量或体积超限被截断
        truncated: bool,
    }

    /// 打开可见登录窗口并阻塞等待用户关闭。
    /// 权限 `network:browser-login`：未声明 / 未批准即 Err。
    open: func(req: login-request) -> result<login-result, string>;
}

world cap-browser {
    import host-browser;
    import host-browser-login;
}
```

**同步签名原因**：pinned 工具链下 WIT `async func` 不可用（见能力仓 `fixtures/p3-async-host-import-test/wit/p3-async-host-probe.wit` 头注释）；宿主实现侧用 `wasmnest_wasm_core::runtime_util::block_on_async` 桥接真 async，等待期间不占 Tauri 主线程。

### 4.3 错误码

| 错误码 | 触发 | 调用方处理 |
| --- | --- | --- |
| `browser-login.denied` | 未声明 / 未批准 `network:browser-login` | 提示声明或去审批 |
| `browser-login.unsupported` | 端不提供真实实现（移动端） | 展示「仅桌面可用」 |
| `browser-login.invalid-request` | origin 非 http(s)、带 path/query/fragment、timeout 越界、title 超长 | 修参数（调用方 bug） |
| `browser-login.blocked-private` | origin 为私网且无授权记录 | 走授权或改目标 |
| `browser-login.unavailable` | 窗口创建 / WebView 组件不可用 | 提示重试或降级手工粘贴 |
| `browser-login.timeout` | 超过 `timeout-ms` 仍未关闭 | 提示重试 |
| `browser-login.cancelled` | 用户主动关闭且未取到任何 cookie | 静默恢复表单 |
| `browser-login.lookup-failed` | 平台 cookie store 读取失败 | 提示重试 |

### 4.4 与现有能力的关系

- 与 `network:http`：登录窗口的页面加载不走插件 egress 记录，但私网 origin 仍走既有私网授权记录（fail-closed）。
- 与 `network:browser`：互不隐含。`fetch-rendered` 继续走 Obscura 无头 sidecar；本能力走 Tauri 可见 WebView。
- 与 `auth`（密钥托管）：不自动写入 auth-center；cookie 仍由 news 自存，后续可评估托管。

---

## 5. 权限与安全闸门

### 5.1 权限

- 新权限位 `network:browser-login`，真源 = 桌面 / 移动 SDK `permission.rs`；生成物经 `gen:permissions` 更新。
- 与 `network:browser`、`network:http` **互不隐含**；news 只需新增这一位。
- 审批文案必须如实写明：「允许该应用打开登录窗口，并获取你在该站点登录后的 Cookie。窗口内容由对应站点提供，请确认地址无误。」

### 5.2 闸门（顺序固定，fail-closed）

1. manifest 声明 `network:browser-login`；
2. 用户已批准（随包应用按现行信任域自动授予）；
3. 参数校验：origin 必须 http(s)、无 path/query/fragment、host 非空；`timeout-ms` 收敛到 30_000..=900_000；title 截断到 128 字符；
4. 私网 origin 查既有私网授权记录，无记录即 `blocked-private`（绝不弹窗代授权）；
5. 同一 plugin 同时只允许一个登录窗口，重复调用即 `invalid-request`；
6. 窗口创建失败即 `unavailable`，不降级为成功。

### 5.3 窗口安全约束（硬约束）

1. **可见**：`visible(true)`，禁止离屏 / 无头 / 最小化启动。
2. **身份不可伪装**：标题由宿主拼成 `<应用显示名> 登录 — <当前 host>`，随每次页面加载更新；调用方 title 只能作为前缀，不能覆盖 host。
3. **导航**：允许跨站跳转（YouTube 需跳 Google 账号页），但宿主持续更新标题中的 host；`window.open` / 新窗口 / 下载一律拒绝。
4. **cookie 隔离**：只返回初始 origin 的 domain-match（RFC 6265，含子域）且 path-match 的 cookie；不返回其他 origin 的任何 cookie。
5. **上限**：最多 200 条、序列化后最多 64 KiB；超限置 `truncated=true`，不报错。
6. **数据留存**：`data_directory` 使用按 `plugin_id + origin` 命名的临时目录；窗口关闭或插件停用即递归删除。
7. **不落盘 / 不日志**：cookie 只在内存中经端口交给 guest；`tracing` 只记数量与长度，禁止记 name / value。
8. **禁止调试面**：release 下不开启 devtools；`cfg(debug_assertions)` 可开。
9. **生命周期**：插件停用 / 卸载 / 宿主退出时强制关闭窗口并删除 profile（沿用 `BROWSER_RUNTIME` 的进程级回收模式）。

### 5.4 凭据边界

- 宿主在内存中持有 cookie 是机制必需，但不缓存、不复用、不写数据库。
- 返回后即释放；再次调用重新开窗。
- news 落库仍是应用侧决定（现状明文 `plugin.db`），本 spec 不改变；如需加密另立提案。

---

## 6. 桌面实现

### 6.1 窗口形态

- 使用 `tauri::WebviewWindowBuilder` + `WebviewUrl::External(url)` + `.data_directory(temp_profile)`；Tauri 2.12.4 已核实三个 API 均存在。
- 窗口标签：`browser-login-<plugin_id>-<session_id>`，会话表按 plugin 记账。
- 监听：`on_navigation`（记录当前 URL、拒绝 `window.open` / 下载）、`on_page_load`（刷新标题中的 host）、`on_window_event(CloseRequested / Destroyed)`（会话结束信号）。
- **窗口通道隔离**：登录窗口不得接入宿主 `frontend_channel` / 插件通道；页面加载不触发宿主应用会话重置（PoC 实测：未隔离时会以 `webview=login-spike` 走进前端通道重置）。
- 不自动关闭：用户关闭即完成；宿主只负责超时。

### 6.2 cookie 读取

- 通过 `with_webview` 拿平台原生 WebView（现有先例：`wasmnest-desktop/src-tauri/src/bootstrap/context_menu.rs:85`）。
- Linux：webkit2gtk 2.0.2 的 `CookieManager`（`webkit2gtk::CookieManagerExt::cookies`，异步回调）。
- Windows：WebView2 `ICoreWebView2CookieManager::GetCookies`。
- macOS：`WKHTTPCookieStore.getAllCookies`。
- 统一在平台适配层转成 `login-result.cookies`；平台差异不外溢到能力层。

### 6.3 阻塞桥

- WIT 同步调用 → 宿主创建 oneshot → `block_on_async` 等待窗口关闭事件 → 返回结果。
- 等待的是插件执行线程，不是 Tauri 主线程；期间该插件的其他调用排队（用户正在登录，语义可接受）。
- 超时由宿主定时器触发关闭，返回 `browser-login.timeout`。

### 6.4 与无头浏览器能力的关系

- 不复用 `browser_runtime.rs` 的 Obscura：其无头、独立 profile、清 Cookie，无法承载交互。
- 共享 `plugin_id` 生命周期与回收钩子；两套运行时互不影响。

---

## 7. 移动端

- 契约同形，`host-browser-login.open` 恒返回 `browser-login.unsupported`；不启动进程、不下载组件。
- 实现落点：`wasmnest-mobile/src-tauri/src/plugin/host_domains/browser.rs`（与现有 `browser.unsupported` 同一 stub 形态），并在 `host_domains/mod.rs` 白名单登记。
- 后续可选路径（不在本期）：Android `CookieManager`、iOS `WKWebsiteDataStore`（非持久）。移动端 cookie store 全局单例，隔离设计需单独评审。

---

## 8. news 侧消费

### 8.1 映射表（应用侧产品语义）

| kind | origin |
| --- | --- |
| `weibo` | `https://weibo.com` |
| `douyin` | `https://www.douyin.com` |
| `xiaohongshu` | `https://www.xiaohongshu.com` |
| `x-graphql` | `https://x.com` |
| `ig-graphql` | `https://www.instagram.com` |
| `youtube` | `https://www.youtube.com` |

### 8.2 新命令

- `news.login-credential`：入参 `{ kind, label? }`；应用侧映射 origin → 调 `host-browser-login.open` → 拼 `name=value; ...` → 校验必需键 → 复用 `save_credential`。
- 必需键校验：微博 `SUB`、抖音任意登录 cookie、小红书 `web_session`、Instagram `sessionid`、YouTube 任意登录 cookie；校验失败返回 `auth.required`（不是宿主错误）。
- X 的特殊性：`Bearer` 不是 cookie，登录窗口拿不到。本期自动登录只填 cookie，Bearer 仍由用户填写；后续可评估内置公开网页 token 或官方 API。

### 8.3 UI

- `CredentialForm.vue` 增加「浏览器登录」按钮（桌面）；调用中禁用表单并显示「等待登录完成」；成功后回填掩码并关闭表单。
- 失败按 §4.3 错误码映射 i18n；`unsupported` 在桌面不出现，移动端隐藏入口。
- 移动端本期不加入口（与 §7 一致）。

### 8.4 权限

- 桌面 `plugin.json` 增加 `network:browser-login`；移动端不声明（stub 不会成功，声明也无意义），保持最小声明。

---

## 9. 失败语义与用户体验

| 场景 | 用户看到 | 系统行为 |
| --- | --- | --- |
| 用户关窗但未登录 | 「未获取到有效登录信息」 | 返回空 cookie，news 校验失败，表单保留可重试 |
| 用户关窗且已登录 | 凭据列表新增掩码 | 自动保存，表单关闭 |
| 超时 | 「登录超时，请重试」 | 宿主关窗、删 profile |
| 平台风控拦截 | 窗口内平台自己的提示 | 宿主不解释；用户可改用粘贴 |
| 组件缺失 | 「浏览器组件不可用」 | `unavailable`，不降级 |

---

## 10. 验证计划

### 10.1 PoC 门禁（先于任何契约变更）

1. **spike A（技术）——已通过（2026-12-01）**：Tauri 2.12.4 外部 URL 窗口 + `data_directory` + `with_webview` 读 WebKitGTK cookie，Linux 本机跑通。实测 `https://weibo.com` 匿名访问读出 4 个 cookie（`SUB` / `SUBP` / `XSRF-TOKEN` / `WBPSESS`），日志只记 `name@domain`。发现的两条实现约束已折入 §6.1 / §12。
2. **spike B（平台）——待人工验证**：微博扫码登录、X 登录在 WebView 中可完成，不触发硬性风控拦截。需真实账号手动执行。
3. 任一 spike 失败 → 本 spec 回到评审，不进入契约阶段。

### 10.2 单元测试（实施阶段）

- 能力仓：origin 校验、domain/path 匹配、cookie 上限与 `truncated`、错误映射、权限门。
- 平台仓：窗口标签唯一性、会话回收、超时、插件停用清理、日志不落 cookie。
- news：origin 映射、必需键校验、保存链路、错误码 → i18n。

### 10.3 锁与门禁

- `pnpm run check:wit`、`pnpm run check:manifest`；
- 桌面 SDK `pnpm run gen:permissions` 后比对生成物；
- `cd wasmnest-desktop/src-tauri && cargo test`；
- news `cargo test` + `pnpm run test:run`；
- 手动 e2e：真实账号登录（不做自动化，记录到 `../wasmnest-apps/docs/verification/`）。

---

## 11. 任务拆解（按仓顺序）

| 阶段 | 仓 | 内容 | 验证 |
| --- | --- | --- | --- |
| P0 | 平台仓（spike） | 外部 URL 窗口 + 临时 profile + cookie 读取 PoC | 技术 spike 已跑通（2026-12-01）；登录风控待人工验证 |
| P1 | 能力仓 `../wasmnest-lib` | `wasmnest-server-browser` 新增 `login` 模块 / 端口 / WIT interface；`WIT_PACKAGE` → 0.1.0；单测 | `cargo test -p wasmnest-server-browser` |
| P2 | 平台仓 | 权限词汇 + 生成物；桌面 `browser_login_runtime` + `plugin/browser_login.rs` + 装配白名单；移动 stub；拼 WIT；manifest | `check:wit` / `check:manifest` / `cargo test` |
| P3 | 应用仓 news | `news.login-credential` + 表单按钮 + i18n + 单测；重建产物 | `cargo test` / `test:run` / 手动 e2e |
| P4 | 发布 | 三仓 tag 顺序、manifest 版本与 `witSha256`、随包产物重建 | `check:manifest` |

---

## 12. 风险与开放问题

| 风险 | 等级 | 说明与对策 |
| --- | --- | --- |
| 平台风控拒绝 WebView 登录 | 高 | PoC 门禁；失败则保留手工粘贴，不承诺自动登录 |
| Linux WebKitGTK cookie 明文残留在临时 profile | 中 | 关窗即删；读 cookie 用内存 API 而非 SQLite 文件 |
| 宿主被强杀时临时 profile 残留 | 中 | PoC 实测 SIGTERM 不走 async 清理；正式实现必须在宿主退出钩子同步删除，不能只依赖窗口关闭 |
| 窗口无地址栏，防钓鱼依赖标题 | 中 | 标题强制显示当前 host 并随导航更新；禁止调用方覆盖 |
| 阻塞调用占用插件线程最长 15 分钟 | 中 | 上限 900 s；文档化；用户可随时关窗 |
| X 的 Bearer 无法自动获取 | 中 | 本期保留手工；后续评估公开网页 token |
| YouTube / Instagram 跨站登录跳转 | 中 | 允许导航，但只归还初始 origin cookie |
| 移动端 cookie 隔离 | 低（后置） | 本期 stub；后续单独设计 |

**开放问题**

- **Q1 登录窗口是否复用 per-origin 出站授权记录？** **已裁决（2026-12-01，用户）：不复用**。普通站点开窗不再弹出站授权；理由：登录导航由用户在可见窗口内驱动，与插件后台抓取语义不同，风险由权限审批文案 + 窗口可见性承担。私网 origin 仍复用既有私网授权记录（fail-closed）。
- **Q2 profile 是否持久化？** 推荐临时目录、关窗即删（news 自己保存 cookie，无需复用 profile）。
- **Q3 cookie 返回结构化列表还是 header 字符串？** 推荐结构化列表（通用、便于按 domain/path 过滤），由调用方拼 header。

---

## 13. 参考

- `docs/contracts.md` §2–§3（WIT 真源链与变更流程）、§4（权限）。
- `docs/security.md` §1–§2（凭据禁令、日志红线）。
- `docs/architecture.md` §5（权限与安全闸门总览）。
- `docs/adr/0061-wit-package-split.md`（按包版本化）。
- `../wasmnest-lib/wasmnest-server-browser/src/lib.rs`（能力域分层与 `WIT_PACKAGE`）。
- `wasmnest-desktop/src-tauri/src/plugin/browser.rs`、`browser_runtime.rs`（现有浏览器能力装配与回收）。
- `../wasmnest-apps/apps/news/rust/core/src/domain.rs`、`hot.rs`、`desktop/src/components/CredentialForm.vue`（消费面现状）。