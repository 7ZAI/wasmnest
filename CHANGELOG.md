# Changelog

本文件记录 **WasmNest 平台仓**（双端宿主 + 端内 SDK + 构建 / 发布工具）的版本变更，中英双语置于同一文件（中文在前，English 在后）。各 wasm 应用的业务变更见应用仓对应应用的 `CHANGELOG.md`。

- 版本真源：`package.json` 的 `version`，与 `release-manifest.json` 的 `product`、双端 `tauri.conf.json` 一致。
- 发布 tag：`v<X.Y.Z>`。
- 发布说明：发布工作流按 `product` 提取本文件对应版本段落（含中英双语）写入 GitHub Release；段落缺失即发布失败。
- 对比口径：本版相对上一版 `v0.0.3`（2026-12-03）。
- 结构参考 [Keep a Changelog 中文](https://keepachangelog.com/zh-CN/1.1.0/) / [Keep a Changelog EN](https://keepachangelog.com/en/1.1.0/)，版本号遵循 [Semantic Versioning](https://semver.org/)。

## [0.0.5] - 2026-12-15

### 中文

#### 新增

- 两段式启动：业务应用首次打开时按需编译，首次激活显示启动态并收敛等待，桌面 / 移动启动更快。
- 浏览器渲染截图能力（`browser@0.0.2`）：news 阅读态原文快照、vision 图像识别接入。
- 双端 WebSocket 客户端域与双端口发现；移动支持远程安装与运行中重载；出站授权账本落主库并支持批量授权；SDK 暴露 host-audio 音频采集面与 peer-node-info / relay 配置原语。
- 应用更新判定下沉为 `wasmnest-app-update`，更新检查走宿主代理并接入出站授权。
- 双端权限词汇并集；Windows 安装包随带 VC++ 运行库并合并安装钩子；dev 专用 Windows exe 手动构建 workflow。

#### 变更

- 双端宿主薄壳继续收口：移动端会话 / 任务等业务枚举与配置下沉应用，插件事件改为零解析原始帧透传；桌面拆分浏览器运行时与命令公共件并收紧模块依赖方向。
- 内核去类型化：PTY 输出搬运下沉宿主，桌面本地 STT 域退役（语音识别统一走 speech 应用服务）。
- Tailwind CSS 3 → 4（双端宿主 / SDK / dev-shell）；z-index 段位 token 与视觉一致性锁。
- 内核路径迁移与系统配置下沉（双端）；多任务槽与卡片之间加缩放飞行；快捷设置面板常驻 DOM。
- 能力仓 lib-v0.3.0、SDK 0.0.5、应用仓 apps-v0.0.6；契约维持 `wasmnest:plugin@0.1.0`（browser 0.0.2、http 0.0.2）。

#### 修复

- 应用切换不闪屏、壳标题栏单实例；首次启动装配未完成时主屏空清单自愈；首次激活等待收敛。
- 快捷设置面板 top 过渡避免合成层闪烁；弹窗遮罩去模糊；设置入口卡头动作与系统页滚动复位；移动壁纸柔光与选中态。
- 移动 dev 日志过滤 libp2p ping / stream 噪音；桌面 dev 日志文件层过滤传输栈噪音。
- 发布链：补 wasip2 target、跨仓按 manifest 发布 tag 检出并对齐依赖版本；修复跨仓发布 tag 暴露的门禁漂移。

#### 安全

- 移动 egress 授权账本落主库，出站授权支持后台非弹窗裁决；审批哈希迁移保留批准时间与权限集。
- 双端权限词汇并集与 bus → broadcast 迁移；SDK CLI 权限白名单同步真源。
- 宿主面命令身份门禁与插件包路径校验收口（沿用 0.0.4 基线）。

### English

#### Added

- Two-phase startup: business apps compile on first open; activation waits converge and show a startup state for faster desktop / mobile launch.
- Browser render / screenshot capability (`browser@0.0.2`): news article snapshots and vision image-recognition integration.
- WebSocket client domain and dual-port discovery on both ends; mobile remote install and in-place reload; egress authorization ledger in the host database with batch grants; SDK host-audio capture surface plus peer-node-info / relay primitives.
- App-update decision logic moved down to `wasmnest-app-update`; update checks go through the host proxy and outbound authorization.
- Permission vocabulary union across both ends; Windows installer bundles the VC++ runtime with a merged install hook; manual dev-only Windows exe build workflow.

#### Changed

- Host thin-shell cleanup continues: mobile session / task business enums and config moved into apps, plugin events forwarded as raw frames with zero parsing; desktop browser runtime and command helpers split with tightened module dependencies.
- Kernel de-typing: PTY output transport moved into the host; desktop local STT domain retired (speech recognition now goes through the speech app service).
- Tailwind CSS 3 → 4 (both hosts / SDK / dev-shell); z-index tier tokens and visual consistency locks.
- Kernel path migration and system config fallback (both ends); scale-flight animation between task slots and cards; quick-settings panel kept mounted.
- Capability repo lib-v0.3.0, SDK 0.0.5, apps apps-v0.0.6; contract stays `wasmnest:plugin@0.1.0` (browser 0.0.2, http 0.0.2).

#### Fixed

- App switching no longer flashes; single shell title bar; empty app list self-heals before first startup assembly completes; first-activation wait converges.
- Quick-settings panel uses top transitions to avoid compositor flashes; dialog backdrop blur removed; settings entry action alignment and system-page scroll reset; mobile wallpaper glow and selected-state parity.
- Mobile dev logs filter libp2p ping / stream noise; desktop dev log files filter transport-stack noise.
- Release chain: wasip2 target added, cross-repo release tags resolved from the manifest with aligned dependency versions; gate drifts exposed by cross-repo tags fixed.

#### Security

- Mobile egress authorization ledger moved to the main database; outbound grants support background non-modal decisions; approval hash migration preserves grant time and permission set.
- Permission vocabulary union with bus → broadcast migration; SDK CLI permission allowlist synced to the single source.
- Host command identity gates and plugin package path validation tightened (carrying the 0.0.4 baseline).

## [0.0.4] - 2026-12-06

### 中文

#### 新增

- 内嵌 worker 调度机制（manifest 声明、摘要注入与终态事件绑定）；双端 SDK contributes 声明白名单补 `globalOverlay`。
- 移动全局悬浮球：应用声明 `globalOverlay`，壳负责开关 / 位置 / 装载。
- 图像识别服务 vision 随包（双端首发）。

#### 变更

- 移动端「添加应用」本地安装改用阻断式 loading 弹窗：延迟 180ms 显示（极快安装不闪）、旧数据恢复询问期间弹窗让位不叠压；LoadingDialog 换环形 spinner，入场 / 退场减速曲线，`role="status"` / `aria-busy` 无障碍标注，reduced-motion 下停转改明暗呼吸。
- 能力仓升级 lib-v0.2.1；随包应用：bedcode 0.0.4（工程文件阅读面：定义跳转 / 折叠 / 面包屑 / diff 基线 + 内嵌 worker）、file-transfer 0.0.4（relay 配置收敛到远程服务，双端只读展示）、net-config 0.0.3（移动面首发）、speech 0.0.2、assistant 0.0.2（移动悬浮球首发）。

### English

#### Added

- Embedded worker scheduling (manifest declaration, digest injection, terminal-event binding); `globalOverlay` added to the SDK contributes allowlist on both ends.
- Mobile global overlay ball: apps declare `globalOverlay`; the shell owns toggle / position / mounting.
- Vision image-recognition service bundled on both ends (first release).

#### Changed

- Mobile「add app」local install now uses a blocking loading dialog: 180ms delayed reveal (fast installs don't flash), yields to the legacy-data restore prompt to avoid stacking; LoadingDialog gets a ring spinner, decelerating enter/leave curves, `role="status"` / `aria-busy` semantics, and reduced-motion fallback (spin stops, opacity breathes).
- Capability repo bumped to lib-v0.2.1; bundled apps: bedcode 0.0.4 (file-reading surface: definition jump / folding / breadcrumb / diff baseline + embedded worker), file-transfer 0.0.4 (relay config unified into remote services, read-only on both ends), net-config 0.0.3 (mobile first release), speech 0.0.2, assistant 0.0.2 (mobile overlay first release).

## [0.0.3] - 2026-12-03

### 中文

#### 新增

- Nest 助手 M1 平台机制：应用调用桥 / 全局入口 / 权限词汇，桌面 `/nest` 挂载路由接通，assistant 应用随包。
- 浏览器渲染能力域 `browser`（桌面实现 + 移动 stub 契约）；宿主支持在系统浏览器打开应用外链。
- 音频采集与本地语音识别能力域（`audio` / `stt`）双端接线，speech 应用随包；STT 模型下载支持代理（环境变量 + Linux 系统代理）。
- 随包应用扩至 9 个：新增 news（新闻聚合，双端）、lanbitou、net-config；latency-bench 与 ai-chatbox 显式登记为不随包。
- HTTP 出站批量授权（`wasmnest:http` 0.0.2）：双端宿主批量授权弹窗与批量应答命令。
- 应用设置面板与全局浮层扩展契约（`contributes.settingsPanel` / `mountSettings` / 桌面 SDK `mountApp`）；桌面设置二级页与移动设置面板装载。
- SDK 共享组件：列表分页器、回到顶部、NumberField；应用展示名支持 `nameI18n` 本地化。
- Go SDK：迁为平台仓子目录模块，绑定对齐 `http` 0.0.2 并补 HostHTTPFetch。
- 快捷设置「悬浮导航」磁贴；移动快捷卡片支持轮播 / 上限 / 点击跳转。
- 受控登录窗口 P0 PoC（登录路由日志脱敏，不回显凭据）。

#### 变更

- 内网穿透装配面继续落地：桌面 / 移动装配 tunnel 服务、`tunnel:probe` 权限与 probe-relay 绑定、穿透配置快照、字面漂移锁与验证矩阵。
- 桌面返回键改为先退应用内页面，应用根页面再返回平台主页面。
- 发布链：CI 发布改为下载应用仓成品包（vendor 三道校验）；本地 dev 预检与内容指纹增量构建；新增 Android 构建输入指纹预检；发布说明改由本 CHANGELOG 版本段落生成（缺段落即失败）。
- 跨仓版本：平台 `0.0.3`、SDK `0.0.3`、能力仓 `lib-v0.1.1`、应用仓 `apps-v0.0.4`；契约维持 `wasmnest:plugin@0.1.0`，新增 `wasmnest:browser` 包。
- 桌面宿主 Linux 原生依赖构建环境改为进程内自举。

#### 修复

- 移动端 WebView 启动白屏 / 首帧闪色修复；开屏最后闸门改为应用清单就绪，启动扫描期间不再误报「尚未安装」。
- 移动终端页面通道按代际令牌注销，旧代不再摘掉新通道；事件通道 WS 升级期加密协商修复。
- 移动插件包与 SAF 路径校验收口（符号链接逃逸 / 路径注入 / 哈希内存上限）；egress 判定绑定调用方并与 reqwest 同源。
- 隧道回环代理的 WS 请求重新提案链路加密；网络配置旧文件缺心跳字段不再炸整体反序列化。
- 桌面多任务层动效收敛、浮层停用误激活与切卡抖动修复；退出提醒只列业务应用。
- 通知栏图标与设置页排版一批 UI 收口。

#### 安全

- 移动 `save_app_settings` 补宿主面身份门禁；宿主面命令身份门继续覆盖退出 / 更新 / 日志级别与容量。

### English

#### Added

- Nest assistant M1 platform mechanics: app call bridge, global entry, permission vocabulary; the desktop `/nest` mount route is wired and the assistant app ships bundled.
- Browser rendering domain `browser` (desktop implementation + mobile stub contract); apps can open external links in the system browser.
- Audio capture and local speech-to-text domains (`audio` / `stt`) wired on both hosts, with the speech app bundled; STT model downloads honor proxies (env vars + Linux system proxy).
- Bundled app set grows to 9: news (news aggregator, both ends), lanbitou, and net-config added; latency-bench and ai-chatbox explicitly registered as unbundled.
- HTTP outbound batch authorization (`wasmnest:http` 0.0.2): batch authorization dialog and answer command on both hosts.
- App settings panel and global overlay extension contracts (`contributes.settingsPanel` / `mountSettings` / desktop SDK `mountApp`); desktop settings second-level page and mobile settings panel loading.
- SDK shared components: list pager, back-to-top, NumberField; app display names support `nameI18n`.
- Go SDK: moved to a platform-repo subdirectory module, bindings aligned with `http` 0.0.2 and HostHTTPFetch added.
- Quick-settings floating navigation tile; mobile quick cards support carousel, limits, and click-through.
- Controlled login window P0 PoC (login routes redact URL logs and never echo credentials).

#### Changed

- NAT traversal assembly keeps landing: tunnel service assembled on both hosts, `tunnel:probe` permission and probe-relay binding, traversal config snapshots, literal drift locks, and a verification matrix.
- Desktop back key now pops in-app pages first; only the app root returns to the platform home.
- Release pipeline: CI now downloads published app packages (vendor with three-way verification); local dev prechecks and content-fingerprint incremental builds; Android build-input fingerprint precheck; release notes generated from this CHANGELOG's version section (missing section fails the release).
- Cross-repo versions: platform `0.0.3`, SDK `0.0.3`, lib `lib-v0.1.1`, apps `apps-v0.0.4`; contract stays `wasmnest:plugin@0.1.0` with the new `wasmnest:browser` package.
- Desktop host bootstraps its Linux native build environment in-process.

#### Fixed

- Mobile WebView startup white flash fixed; the splash gate now waits for the app manifest so the scan state is no longer misreported as "not installed".
- Mobile terminal page channels are unregistered by generation token so an old generation cannot detach a new one; event-channel WS upgrade-time encryption negotiation fixed.
- Mobile plugin package and SAF path validation tightened (symlink escape / path injection / hash memory caps); egress decisions bind to the caller and share URL parsing with reqwest.
- Tunnel loopback-proxy WS requests re-propose link encryption; old network config files missing heartbeat fields no longer break deserialization.
- Desktop multitask animation convergence, overlay deactivation misfire and card-switch jitter fixed; exit confirmation lists business apps only.
- A batch of UI fixes for notification icons and settings page layout.

#### Security

- Mobile `save_app_settings` now has the host-surface identity gate; the host-command identity gate continues to cover exit / update / log level and capacity.

## [0.0.2] - 2026-11-19

### 中文

#### 新增

- 运行指标：双端新增宿主进程维度指标（WebView PSS / RSS / CPU 与 wasm 线性内存分账），只读监控面可按 `present` 分支展示。
- 剪贴板能力域：新增 `clipboard:read` / `clipboard:write` 分域授权，门禁 fail-closed（未声明即拒）。
- 应用更新链路：设置页补齐检查更新入口，SDK 提供 `AppUpdateSection`，根构建脚本生成 `latest.json`。
- 应用生命周期：卸载可选保留数据（`keepData`），全新安装可恢复（`restoreData`）；应用管理页常显当前版本号。
- SDK：新增 Go 后端 SDK 壳 v0；插件类型统一为 `backend` / `frontend` / `full` 三形态。
- 发布线：新增 Android arm64 APK（移动插件现场构建后打进 assets，独立 keystore 签名，空包即判失败）。
- 工具：新增 worktree 共用 target 桶脚本（`pnpm run target:worktrees`），避免每棵 worktree 各自生成整套 Rust 构建产物。
- 文档：新增 [NAT 穿透](docs/nat-traversal.md)、[target 治理](docs/target-governance.md) 与 ADR 0058–0061（信任边界、主题预设、快捷键、WIT 按包拆分）。

#### 变更

- 契约升级：`wasmnest:plugin` 由 `0.0.1` 升至 `0.1.0`，WIT 改为按包版本化（[ADR 0061](docs/adr/0061-wit-package-split.md)）；`release-manifest.json` 成为跨仓版本唯一表达，钉 `lib-v0.1.0` / `apps-v0.0.2` 并更新 WIT 指纹。
- 双端外观：品牌标记重绘并更新图标与双语 README；皮肤并入主题预设，glass 合并为整屏玻璃材质（[ADR 0059](docs/adr/0059-theme-presets-absorb-skins-and-glass-boundary.md)）。
- 桌面多任务卡改为展示真实实例页面，新增悬浮导航磁贴与快捷卡片轮播。
- 状态栏第三方扩展渲染隔离，注册 `id` / `label` 增加非空校验，异常不再冒泡到全局错误弹窗。
- 构建 / CI：Windows 发布改用现场构建的 Rust 响应文件包装器与短 `CARGO_TARGET_DIR`；重发同版本时同步清理陈旧资产与 Release 说明。

#### 修复

- Windows 发布规避 rustc 命令行超 `CreateProcess` 上限（os error 206）及产物落错目录（os error 3）。
- 桌面退出确认修复，接入有界优雅关闭并回收 mDNS 广播句柄；移除玻璃主题每帧整屏重绘（实测 62fps → 11fps）。
- 移动端启动失败原因改为可读正文（不再显示 `[object Object]`）；SAF 中转复制补总超时，避免 provider 不回调时 async 任务永久挂起。
- 发布说明不再无条件断言「Authenticode 已签名」，改由签名状态段落说明。

#### 安全

- 双端 CSP 移除 `'unsafe-eval'`；i18n 消息改为构建期预编译，不再依赖运行时编译。
- 新增宿主命令身份门与调用方解析（[ADR 0058](docs/adr/0058-frontend-trust-boundary-and-command-surface-threat-model.md)），fail-closed 覆盖退出 / 更新 / 日志 / `save_app_settings` 等宿主职权面。
- 链路加密新增 WS 帧级加密与移动端 per-app HTTP 信封，`required` 加密不被本端自愿降级；宿主职权出站按调用方身份记账。

### English

#### Added

- Runtime metrics: both hosts now expose host-process dimensions (WebView PSS / RSS / CPU accounted separately from wasm linear memory), which the read-only monitoring surface can render by `present`.
- Clipboard capability domain: `clipboard:read` and `clipboard:write` are authorized separately and fail closed (denied when undeclared).
- App update flow: a check-for-updates entry in settings, `AppUpdateSection` in the SDK, and `latest.json` generated by the root build script.
- App lifecycle: uninstall can keep data (`keepData`) and a fresh install can restore it (`restoreData`); the app management page always shows the current version.
- SDK: a v0 Go backend SDK shell; plugin types unified into the language-agnostic forms `backend` / `frontend` / `full`.
- Release pipeline: Android arm64 APK added (mobile plugins are built during the job and packaged into assets, signed with a dedicated keystore, and an empty package is a hard failure).
- Tooling: a shared target bucket for worktrees (`pnpm run target:worktrees`), so each worktree no longer grows its own full Rust build tree.
- Docs: [NAT traversal](docs/nat-traversal.md), [target governance](docs/target-governance.md), and ADRs 0058–0061 (trust boundary, theme presets, shortcuts, WIT package split).

#### Changed

- Contract upgrade: `wasmnest:plugin` moved from `0.0.1` to `0.1.0` and WIT is now versioned per package ([ADR 0061](docs/adr/0061-wit-package-split.md)); `release-manifest.json` is the single cross-repository version expression, pinned to `lib-v0.1.0` / `apps-v0.0.2` with an updated WIT fingerprint.
- Both hosts restyled: redrawn brand mark with refreshed icons and bilingual READMEs; skins folded into theme presets, and glass merged into a full-screen glass material ([ADR 0059](docs/adr/0059-theme-presets-absorb-skins-and-glass-boundary.md)).
- Desktop task cards now show the real instance page; added a floating navigation tile and a quick-card carousel.
- Third-party status-bar extensions render in isolation, registration `id` / `label` are validated as non-empty, and render errors no longer bubble up to the global error dialog.
- Build / CI: Windows releases use an on-site-built Rust response-file wrapper and a short `CARGO_TARGET_DIR`; re-releases now clean stale assets and update the release notes together.

#### Fixed

- Windows release avoids exceeding the rustc command-line `CreateProcess` limit (os error 206) and artifacts landing in the wrong directory (os error 3).
- Desktop close confirmation now works, with bounded graceful shutdown and mDNS advertiser cleanup; removed the glass-theme full-screen repaint on every frame (measured 62fps → 11fps).
- Mobile startup failures now surface readable text instead of `[object Object]`; SAF relay copies have an overall timeout so a non-responding provider cannot hang the async task forever.
- Release notes no longer unconditionally claim "Authenticode signed"; signing status is described in its own section.

#### Security

- Both hosts drop `'unsafe-eval'` from CSP; i18n messages are precompiled at build time and no longer require runtime compilation.
- Added a host-command identity gate and caller resolution ([ADR 0058](docs/adr/0058-frontend-trust-boundary-and-command-surface-threat-model.md)), fail-closed across host-privileged surfaces such as exit, update, logs, and `save_app_settings`.
- Link encryption adds WS frame-level encryption and a mobile per-app HTTP envelope; `required` encryption can no longer be downgraded by local opt-outs, and host-privileged egress is accounted by caller identity.

## [0.0.1] - 2026-10-28

### 中文

首个发布基线：双端宿主、端内 SDK、WIT 拼装、跨仓版本清单与发布流水线，版本号与 tag 对齐。

### English

First release baseline: both hosts, the in-host SDK, WIT composition, the cross-repository version manifest, and the release pipeline; version numbers aligned with the tag.
