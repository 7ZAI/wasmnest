# Code Map —— 平台仓代码导航

> **本文件是 `AGENTS.md` 的拆分文档（代码文件导航）**：仓结构树、端内模块导览、任务路由、代码查找纪律、文档索引。
> 本文件与 `AGENTS.md` 的硬约束（「必须 / 禁止」字样）**同级别**；机制细节与契约真源仍以代码头注释 / 能力仓 WIT / `release-manifest.json` 为准。
> 引用任何路径 / 命令 / 锁名前先 `ls` / `rg` 核对（**文档字面 ≠ 事实**）；与实际不符先修文档再继续。

## 1. 仓结构

**平台仓 = 双端宿主 + 端内 SDK + 根工具；Rust 无根 workspace。** 代码真源：能力仓（`../wasmnest-lib`，全部内部依赖 crate）、应用仓（`../wasmnest-apps`）、测试仓（`../wasmnest-test`）。平台经 Cargo sibling path 直接消费能力仓，不复制、不挂载。

```text
wasmnest/                                   # 平台仓根（本文件所在）
├─ AGENTS.md                                # 定位 / 冲突裁决 / 红线判据 / 导航骨架
├─ docs/                                    # ★ 本目录：AGENTS.md 的拆分文档（本文 + commands/architecture/…）
│                                           #   + knowledge/（迁自旧仓的 wasm 应用开发检查清单，issue #14）
├─ wasmnest-desktop/                        # 桌面宿主（Tauri 2 + Vue 3）
│   ├─ src/                                 # 宿主壳（ShellHost：主屏 + 系统页 + 挂载槽），见 §2.1
│   ├─ src-tauri/                           # 桌面 Rust 宿主（插件机制接线 / 安全闸门 / 服务器），见 §2.2
│   ├─ packages/plugin-sdk-desktop/         # 桌面端内 SDK（npm + crates；bin/ dev 工具与 tools/componentize 随包发布）
│   ├─ packages/plugin-{bench-test,sdk-fixtures,system-test}/  # 宿主测试夹具包
│   ├─ docs/                                # wasm 应用开发指南 + knowledge/ API 参考（迁自旧仓，issue #14）
│   ├─ scripts/                             # dev-run / tauri-build / plugin-build / plugin-dev /
│   │                                       # package-host / 图标生成 / target 治理
│   ├─ e2e/ · bench/                        # WDIO E2E（smoke/bench）· 基准数据打包（驱动在 wasmnest-test/perf-tests）
│   └─ resources/ · tailwind/postcss/stylelint/tsconfig/wdio…
├─ wasmnest-mobile/                         # 移动宿主（Tauri 2 Android + Vue 3）
│   ├─ src/                                 # 宿主壳（/mobile/shell：注册表 + 运行面）＋ 少量既有页面，见 §3.1
│   ├─ src-tauri/                           # 移动 Rust 宿主（含 gen/android 手写 Kotlin 面），见 §3.2
│   ├─ packages/plugin-sdk-mobile/          # 移动端内 SDK（wasmnest-plugin-api-mobile）
│   ├─ packages/plugin-component-test/      # 组合件桥测试夹具
│   ├─ docs/                                # 移动 wasm 应用开发指南（迁自旧仓，issue #14）
│   └─ scripts/                             # dev-run / plugin-build / android-dev-log / target 治理
├─ scripts/                                 # 根工具（见 §5）：compose-wit / app-paths / lib-paths / app-script /
│                                           # adaptive-run / bump-version / package-sdks / target 治理 / wasip3-toolchain
├─ release-manifest.json                    # 跨仓版本唯一表达（判据见 docs/contracts.md §2.1）
├─ .cargo/config.toml                       # sccache 强制前置 + 并发兜底（未装 sccache 直接失败，显性设计）
├─ .husky/pre-commit                        # WIT 漂移锁 + 暂存前端文件 eslint + markdown 死链锁（见 docs/commands.md §7）
└─ eslint.config.js                         # 双端共用前端静态锁（零资源访问红线，见 docs/frontend.md）
```

**能力仓（仓外 sibling `../wasmnest-lib`）**：`wasmnest-contract/`（包名 / 版本常量）、`wasmnest-wasm-core/`（机制内核 + `wit/core.wit` + `db/schema.sql`）、各能力域 / 传输面 crate；平台宿主 Cargo path 写死 `../../../wasmnest-lib/<crate>`，版本由 `release-manifest.json` 的 `repos.lib.tag` 钉住。

**双端一句话**：桌面 = 同窗口全屏挂载独立构建的应用包（机制 B）；移动 = 宿主壳运行面（`registerSurface` 等运行时注册），共享模块外置宿主全局与桌面不同（差异细则见 docs/architecture.md §4）。

**应用清单**（真源 = 各端构建注册表 + `release-manifest.json`；本表只是导航）：

| slug（应用仓目录） | 插件 id | 端 | 前端形态 |
| --- | --- | --- | --- |
| bedcode（显示名 BedCode） | `com.wasmnest.bedcode` | desktop + mobile | 挂载包 / 壳运行面 |
| file-transfer | `com.wasmnest.file-transfer` | desktop + mobile | 双端单产物（移动经 `desktop-compat` 桩） |
| news | `com.wasmnest.news` | desktop + mobile | 双端单产物（应用级共享 rust） |
| monitor | `com.wasmnest.monitor` | desktop + mobile | 挂载包 / 壳运行面（只读运行指标） |
| vision | `com.wasmnest.vision` | desktop + mobile | 挂载包 / 壳运行面（图像识别服务） |
| lanbitou | `com.wasmnest.lanbitou` | desktop | 挂载包 |
| speech | `com.wasmnest.speech` | desktop + mobile | 挂载包 / 壳运行面（语音识别服务） |
| assistant | `com.wasmnest.assistant` | desktop + mobile | 挂载包 / 壳运行面（Nest 助手） |
| auth-center | `com.wasmnest.auth-center` | desktop | 挂载包（认证中心服务） |
| net-config | `com.wasmnest.net-config` | desktop + mobile | 挂载包 / 壳运行面（远程服务） |
| ai-chatbox | `com.wasmnest.ai-chatbox` | — | **不随包**：apps 开发范例（worker / 多语言 wasm 测试；默认不自动构建，显式 `--plugin` 可构建；`release-manifest.unbundledApps`）。长期路线见应用仓 `docs/adr/0012-ai-chatbox-multilanguage-backends-and-worker-reference.md` |

**产物流向**（应用源码住应用仓，产物落本仓宿主资源目录；`resources/plugins/**` 不入库）：

```text
../wasmnest-apps/apps/<slug>/<end>/            源码（前端 + rust/）
   │ 前端：desktop = vite 单文件包（全依赖打包，无 externals）
   │       mobile  = SDK vite 插件（vue/vue-i18n/pinia 外置宿主全局 __WASMNEST_SHARED__）
   │ 后端：desktop = wasm32-wasip3 直出 Component；mobile / file-transfer = wasm32-unknown-unknown + 桌面 SDK 的 tools/componentize
   ▼
wasmnest-desktop/src-tauri/resources/plugins/desktop/<id>/   { index.js, plugin.json, icon.svg, <rustLibrary>.wasm }
wasmnest-mobile/src-tauri/resources/plugins/mobile/<id>/     { 同上 }
   │ 桌面经 useAppMount 运行时装载；移动经壳运行面注册
   ▼
宿主扫描（桌面资源目录 + 用户安装目录；移动 APK assets + 安装目录）
```

**相邻仓**（本地 R1 布局）：`../wasmnest-lib`（能力仓，全部内部依赖 crate 的真源；平台经 Cargo sibling path 直接消费，版本由 `release-manifest.json` 钉 tag）、`../wasmnest-apps`（应用仓，业务主场，其 `AGENTS.md` 是应用侧硬约束）、`../wasmnest-test`（跨端测试仓，工程本体在 `cross-end-tests/`）。旧仓 `BedCode`（工作区外一级 `../../BedCode/`）代码冻结，转为**文档真源与回退点**（ADR / knowledge / code-map）。

## 2. 桌面端导览（`wasmnest-desktop/`）

### 2.1 前端宿主壳（`src/`）

| 路径 | 职责（头注释为准） |
| --- | --- |
| `main.ts` | 宿主入口（壳装配 / 路由 / i18n / 权限配置） |
| `router/index.ts` | 路由真源之一：`/` 主屏、`/sys/:pageId` 系统页（`:sub` 子路由 = 同卡二级页，如 `/sys/settings/appearance` 外观）、各 app 路由（指向 `AppMountSlot`）、未匹配显性 not-found |
| `shell/` | 宿主壳：`ShellHost.vue` 根组件；`mount/`（`AppMountSlot.vue` + `useAppMount.ts` = 挂载槽 + 装载机制，`appSurfaceRegistry.ts` = 表面实例记账（attach / detach / dispose / 多任务卡 preview 态 / 飞行态，表面保活），`appSurfaceFlight.ts` = 槽 ↔ 多任务卡的缩放飞行（逐帧写 `transform`、不挂 CSS 过渡 + 落地交接），`layerFade.ts` = 多任务层逐帧 `opacity` 淡入淡出（同样不挂 CSS 过渡），`motion.ts` = 壳动效 token / cubic-bezier 缓动 / 动效开关，`AppSurfaceTile.vue` = 多任务卡内的真实实例容器（实例搬运 / 等比缩放 / 回退品牌卡））；`sys/`（系统页）；`settings/`；`auth/`；`extensions/`（壳扩展点注册表：状态栏项 / 设置项 / 主题，只注册排序、不解释业务语义） |
| `shell/composables/useShellApps.ts` | **应用路由真源**：`SURFACE_ROUTES`（新增桌面应用必须同步，见 §6） |
| `shell/composables/shortcutsModel.ts` · `useShellShortcuts.ts` | 壳快捷键（ADR 0060）：纯模型（动作表 / `e.code` 组合键规范化 / 标准策略校验 / 应用卡轮换）+ capture 抢占装配与动作执行；配置页 `sys/SysShortcutsView.vue`（`/sys/settings/shortcuts`，存储 = `ShellUiPrefs.shortcuts` 壳偏好轨） |
| `shell/types.ts` · `state.ts` / `useShellState.ts` | 壳状态面（宿主零业务状态：首次打开创建、切走只藏、停用 / 卸载才销毁） |
| `components/` · `composables/` · `stores/` | 宿主公共组件 / 逻辑 / 存储 |
| `i18n/host-{zh-CN,en}.ts` | 宿主消息集（只装宿主壳文案；app 文案归各应用仓，2026-10-27 起无逐字副本锁） |
| `utils/` | `frontendLogger.ts`（落盘差异见头注释）、`invoke.ts`（带超时 IPC，错误信封）、`appCommands.ts`、`userError.ts` 等 |
| `__tests__/` | vitest 测试树（含各锁，见 §7） |

### 2.2 Rust 宿主（`src-tauri/src/`）

| 路径 | 职责（头注释为准） |
| --- | --- |
| `lib.rs` | crate 入口：模块声明、整核抽出垫片、bench_channel（`#[cfg(debug_assertions)]`）、PluginDevWatcher（emit `plugin:dev-reload`） |
| `browser_runtime.rs` + `browser_runtime/` | 桌面浏览器运行时（组件分发 / sidecar 生命周期 / CDP 渲染）；子模块 `component_store`（锁 / 下载 / 解包）、`sidecar`（进程生命周期）、`cdp`（协议客户端） |
| `commands.rs` + `commands/` | 宿主命令面（按域分组；`config_path` / `image_picker` 公共件）；插件命令定义在 `plugin/commands/`（按域分文件），注册面直接写真实路径 |
| `system.rs` · `server.rs` | 系统面（配置 / 日志）/ 服务器（peer 网络命令）；`system/` 与 `server/` 不得反向依赖 `plugin/`（`crate_boundary_lock` 钉住方向） |
| `plugin.rs` | 宿主侧插件能力面总入口（二级分层声明 + `require_host_frontend` 宿主门 + AbiPolicy 注入） |
| `plugin/{app,domains,commands,host}/` | ★ **插件域接线解密入口**（2026-12-17 二级分层）：`app/` 应用生命周期编排与装配（lifecycle / services / assets / dev_watcher）；`domains/` 能力域接线每域一文件（api_call / app / audio / auth / browser / clipboard / connection / crypto / fs / http / mdns / notify / peer / platform / process / pty / task / timer / tunnel / ws，端口 adapter + 白名单条目同处）；`commands/` 前端 invoke 命令面（identity / registry / activation / diagnostics / storage / invoke / auth / install / install_picker）；`host/` 平台缝（host_adapters / host_app / host_facts / peer_ctx / platform_picker）；根保留 `bindings` / `guest_events` / `test_ctx`。**先读文件头注释** |
| `plugin/app/assets.rs` | `plugin_get_asset_dir`（启动装配解析的唯一 plugins_dir，含 dev 回退） |
| `plugin/domains/crypto.rs` | 宿主加密引擎（无业务语义的中性原语） |
| `first_party_dirs.rs` | 第一方免弹窗归属清单 |
| `plugin/domains/mdns.rs` · `server/` | mDNS 发现 / 服务器实现 |
| `system/logging.rs` | tracing 装配（reload filter / 前端落盘） |
| `tests/` | 集成测试 + 大量锁：`capabilities_lock.rs`（CSP 三层封锁，见 docs/frontend.md §2.2）、`capability_crates_no_product_ids.rs`（宿主零业务类型）、`capability_crates_unit_tests_only.rs`、`hot_path_logging_lock.rs`、`component_e2e.rs`、`domain_contract_structure_locks.rs`、`empty_dir_lock.rs`、`production_artifacts_probe.rs` 等（头注释各自点名锁什么） |

### 2.3 桌面端测试夹具包（`packages/`）

| 包 | 用途 |
| --- | --- |
| `plugin-sdk-desktop` | 端内 SDK（见 docs/contracts.md §5） |
| `plugin-bench-test` | 桥接基准夹具 |
| `plugin-sdk-fixtures` | SDK 契约测试夹具 |
| `plugin-system-test` | 系统面测试夹具 |

### 2.4 桌面脚本（`scripts/`）

`dev-run.js`（宿主 dev：端口预检 → 默认按内容指纹增量更新插件产物（`plugin-precheck` → `ensurePluginBuilds`，只重建有变化的前端 / 后端）→ tauri dev；插件前端 watch 默认关闭，`--watch` 开启、`--fresh` 强制全量、`--reuse` 退回 mtime 补齐；bedcode 前端不参与 watch（`skipWatch` 只关闭运行期热加载），但启动前仍按前端指纹参与增量预检）、`plugin-build.js`（`PLUGINS` 注册表 = 5 个应用名单单一真源）、`plugin-dev.js`（单插件 dev）、`tauri-build.js`（updater 签名 + 安装包重命名，本地/CI 同名；本地构建前跑 `plugin-precheck` 增量更新插件产物，CI 发布使用 vendor 成品）、`package-host.mjs`（`host:pack` 宿主产物分发，见 docs/commands.md §3）、`check-target-size.js`（target 治理）、`generate-*.js`（图标生成）、`install-tauri-deps.sh`。**每个脚本头注释自解释。**插件前端 watch 闭环（`plugin-watch.js`）已随桌面 SDK 发布（`packages/plugin-sdk-desktop/bin/`），`dev-run.js` 反向引 SDK 内同一份实现。

## 3. 移动端导览（`wasmnest-mobile/`）

### 3.1 前端宿主壳（`src/`）

| 路径 | 职责（头注释为准） |
| --- | --- |
| `main.ts` | 宿主入口（含全局 `errorHandler` / `unhandledrejection` → 友好兜底 toast，技术详情只进日志） |
| `utils/userError.ts` | 错误信封消费层（ADR 0030，与桌面同口径）：`parseInvokeError` / `showUserError` / `userErrorText`，用户面永不渲染 code / request_id / 技术详情 |
| `shell/` | ★ **移动宿主壳优先（强制）**：新功能 / 重构 / 样式调整默认落这里（docs/frontend.md §3） |
| `shell/registry.ts` | 运行面注册表（**只注册不决策**；`registerSurface` 等） |
| `shell/index.ts` · `types.ts` · `permissions.ts` · `utils.ts` | 壳类型面 / 权限面 / 工具 |
| `shell/adapters/` · `components/` · `composables/` · `views/` | 壳公共组件 / 机制（复制进壳，不 import 旧目录，L7 锁） |
| `plugin/` | 移动插件系统：`loader.ts`（插件装载）、`registry.ts`（注册表）、`context.ts`（invoke 上下文 + **四点退役扩展点抛错桩**）、`commands.ts`、`permission.ts`、`terminal-stream.ts`、`sessionCommands.ts`、`shared-runtime.ts`（`__WASMNEST_SHARED__` 代理）等 |
| `utils/` | `frontendLogger.ts`（release 整体空实现，见头注释）、`userError.ts`（错误信封消费层）、`connectionError.ts`、`clipboard.ts` 等 |
| `locales/{zh-CN,en}/` | 宿主 i18n（`errors.ts` = 错误信封 `errors.<code>` 文案，与桌面同码表） |
| `components/` · `views/` · `composables/` · `stores/` · `services/` | 既有旧页面 / 服务（**只接受缺陷修复**，直到被 shell 彻底替换） |
| `__tests__/` | vitest 测试树（shell 系列锁 22 个，见 §7） |

### 3.2 Rust 宿主（`src-tauri/src/`）

| 路径 | 职责（头注释为准） |
| --- | --- |
| `plugin/` | 插件系统：`loader.rs` / `manager.rs` / `registry.rs` / `bindings.rs` / `commands.rs` / `approval.rs`（**内容 SHA-256 钉扎审批**）/ `desktop_compat.rs`（双端共享产物的桌面独有 import fail-visible 桩）/ `terminal_stream.rs` / `saf_io.rs` / `saf_path.rs` / `fs_mobile.rs` / `downloader.rs` / `host_ports.rs` / `peer_ports.rs` / `android_plugins.rs` / `types.rs` 等 |
| `auth/` · `connection/` · `peer/` | 认证 / 连接 / 配对面 |
| `file_service/` | SAF 文件服务 |
| `router.rs` · `handler.rs` · `commands.rs` | 路由 / 处理 / 命令注册（`command_registration_completeness_lock` 钉住） |
| `egress.rs` | 出站判定（三层，fail-closed） |
| `system.rs` · `mdns.rs` · `enums.rs` · `model.rs` · `state.rs` | 系统面 / 枚举 / 模型 / 状态 |
| `gen/android/` | **混装面**：`app/src/main/java/com/wasmnest/mobile/` 下手写 Kotlin（`MainActivity.kt` + 各 `*Plugin.kt`：SafPicker / FileDelete / AllFilesAccess / BiometricKey / DownloadsDir / DeviceInfo / TaskNotification / StatusBarStyle / ForegroundService / PluginAssetExtractor 等）——`tauri android init` 重建后需手工恢复；改 Kotlin 后由 `android-precheck` 检测变化并清理 Gradle 构建产物，再 gradlew 验证 |

> 移动宿主业务代码分桶盘点与薄壳例外表（B1–B6 判据 / 处置方向与票号 / Q2 截止条件，Rust 与旧前端五目录）→ `docs/host-exceptions.md`。

### 3.3 移动脚本（`scripts/`）

`dev-run.js`（Android dev：adb 定位 / 默认按内容指纹增量更新移动插件（`plugin-build`，只重建有变化的前端 / 后端）→ tauri android dev；插件前端 watch 默认关闭，`--watch` 开启，`--fresh` 强制全量；插件改动进应用后需**手动重新激活**生效）、`plugin-build.js`（扫描 `../wasmnest-apps/apps/*/mobile`，默认全量、`--incremental` 供 dev 增量，无宿主侧注册表；共用根 `scripts/build-fingerprint.mjs`）、`android-precheck.mjs`（Kotlin / Android 配置内容指纹预检，变化时清理 Gradle 构建产物强制重编）、`android-dev-log.js`、`build-terminal-font.mjs`、`check-target-size.js`、`adb-fd0-shim.sh`、`lib/`。

## 4. 根工具（`scripts/` 与 `tools/`）

| 脚本 | 职责 |
| --- | --- |
| `compose-wit.mjs` | 双端 WIT 拼装（版本注入唯一发生处；`--all --check` = 漂移锁判据） |
| `check-release-manifest.mjs` | `release-manifest.json` 一致性校验（`--print-hash` 打印 WIT 指纹，更新 manifest 用） |
| `app-paths.mjs` | **应用仓路径 resolver 唯一入口**（`WASMNEST_APPS_ROOT` / R1 兄弟布局，缺仓显性抛错） |
| `lib-paths.mjs` | **能力仓路径 resolver 唯一入口**（`WASMNEST_LIB_ROOT` / R1 兄弟目录 `../wasmnest-lib`，缺仓显性抛错） |
| `build-fingerprint.mjs` | 插件构建输入内容指纹 + `.wasmnest-build-cache.json` 增量缓存（双端 dev 共用；前端 / 后端分开判定） |
| `app-script.mjs` | 转发到应用仓单 app 脚本（如 `build:frontend`） |
| `adaptive-run.mjs` | 自适应构建包装（档位 / 逃生阀） |
| `build-profile.mjs` | 构建档位采样（`adaptive-run` 底层） |
| `bump-version.mjs` | 双端版本号（各 3 处） |
| `package-sdks.mjs` | 双端 SDK 构建 + 打包（npm tarball + crates + zip，校验 npm/Cargo 版本一致） |
| `audit-rust-tests.mjs` · `split-rust-tests.mjs` · `run-test-split.sh` | Rust 测试体量审计 / 拆分 / 批量跑（见 docs/testing.md §3） |
| `wasip3-toolchain.sh` | wasip3 工具链 pinned nightly 单一事实源（`WASIP3_NIGHTLY`；切换点写在该脚本头注） |
| `packages/plugin-sdk-desktop/tools/componentize/` | Component 化工具（wasm32-unknown-unknown → Component；file-transfer 与移动产物用；随 npm 包发布） |

## 5. 能力仓（`../wasmnest-lib`）——记住边界

- 能力仓是**全部内部依赖 crate 的唯一真源**：平台宿主 Cargo path 写死 `../../../wasmnest-lib/<crate>`，不复制、不镜像、不挂 submodule。
- 能力仓改动一律去 `../wasmnest-lib` 提交、打 tag（`lib-vX.Y.Z`），平台只更新 `release-manifest.json` 的 `repos.lib.tag`（完整流程见 docs/git.md §1 与 docs/contracts.md §3）。
- 常用真源落点：`wasmnest-wasm-core/wit/core.wit`、能力域 `wit/<domain>.wit`（pty / http / ws 等）、`wasmnest-contract/src/lib.rs`、`wasmnest-base/src/constants.rs`（`PLUGIN_DEV_RELOAD = "plugin:dev-reload"` 等事件名）、`wasmnest-base` 的 `error.rs`（ADR 0030 错误信封）。
- `WASMNEST_LIB_ROOT` 可覆盖默认兄弟目录；node 侧唯一 resolver = `scripts/lib-paths.mjs`，测试仓 = `tests/common/repo_paths.rs::lib_root()`。

## 6. 任务路由：改 X 先读 Y

> 动手前先在 `git status` 认领改动来源，再按本表读对应文件头注释；**新增 / 改名桌面应用**涉及多仓多面，逐项点名（见「新增桌面应用」行）。

| 任务 | 动手前必读 |
| --- | --- |
| 改桌面宿主壳 / 挂载槽 / 系统页 | `wasmnest-desktop/src/main.ts` + `src/shell/**`（`src/shell/composables/useShellApps.ts` = 应用路由真源）+ docs/architecture.md §2；跑桌面 `test:run` + 真实 `tauri:dev` 目验 |
| 改桌面快捷键 | `src/shell/composables/shortcutsModel.ts`（动作表 / 规范化 / 校验，纯函数）+ `useShellShortcuts.ts`（capture 抢占装配，ADR 0060）+ `sys/SysShortcutsView.vue`（配置页）+ `shell/ShellHost.vue`（装配点）；动键盘让位语义先读 ADR 0060 与 `useHomeSearch` 让位判据；跑桌面 `test:run`（含 `shortcutsModel` / `useShellShortcuts` / `i18nDriftLock`） |
| 改桌面悬浮导航 | `src/shell/components/ShellFloatingNav.vue`（返回 / 回主屏 / 多任务胶囊，与移动端 ShellFloatingNav 同构；返回的可用判据与动作 = `useShellState` 的 `canGoBack` / `goBack`，与工具栏同一份）+ `ShellHost.vue`（装配点：bareWindow 不渲染、`floatNavBottomReserve` 让位状态栏）+ `src/shell/styles/shell.css` 的 `.shell-floatnav` 段（Liquid Glass 材质与三层降级）+ `useShellSettings` 的 `floatingNav` / `floatingNavPos` 偏好；改动后必须同步 dev-shell 的 `src/styles/shell.css` 副本（visualParity 锁）；跑桌面 `test:run`（含 `shellFloatingNav` / `useShellSettingsFloatingNav`） |
| 改桌面设置页 / 状态栏 / 主题 | `src/shell/extensions/**`（注册表契约）+ `src/shell/components/ShellStatusBar.vue` + `src/shell/settings/Settings{Theme,Extensions}Section.vue` + `src/shell/sys/SysSettingsView.vue`（**关于固定最后**；样式调整项在外观二级页 `SysAppearanceView.vue`）+ `src/styles/theme-presets.css`（内置主题 token 与结构规则）；机制口径见 docs/frontend.md §6 与 ADR 0059；跑桌面 `test:run`（含 `settingsOrderLock` / `shellExtensions` / `themePresetCoverage` / `shellStatusBar`） |
| 改多任务卡片（真实实例 / 卡片尺寸） | `wasmnest-desktop/src/shell/components/ShellTaskSwitcher.vue` + `src/shell/mount/{AppSurfaceTile.vue,appSurfaceRegistry.ts,appSurfaceFlight.ts,useAppMount.ts}`（`attachPreview` / `fitPreview` / `detachPreview` = 实例搬运与缩放（contain 等比缩小到整幅可见；2026-11-04 取代 cover 裁切；2026-11-06 起 `attachPreview` / `fitPreview` 可传显式盒子尺寸 `PreviewBoxSize`，由 `recentsThumbSize` 解算、首帧即准）；`returnAppSurfaceToSlot` = 普通收起送回挂载槽；**2026-12-13 槽 ↔ 卡改缩放飞行**（`flyAppSurfaceToPreview` / `flyAppSurfaceToSlot` / `whenAppSurfaceLanded`）：前台实例入场时飞进自己的卡、收起 / 切换时该回槽的实例飞回槽，层的进出场由 `entering` / `leaving` 驱动并在淡出期间保持卡片挂载（`<Transition>` 会在离场开始时就卸载卡片组件、实例被提前摘走）；**飞行与层淡入淡出逐帧写 `transform` / `opacity`、不挂 CSS 过渡 / 动画**（WebKitGTK 2.54 合成器动画结束帧回放：CSS transition / WAAPI / @keyframes 均复现，逐帧写 0/3），层淡入淡出见 `mount/layerFade.ts`、时长 / 曲线见 `mount/motion.ts`）+ `src/shell/composables/recentsLayout.ts`（卡片尺寸 = 高度优先（行高 × 0.94 夹 `[300, 620]`）+ 卡宽 = 缩略区宽（由卡高按应用区比例反解）+ 描边；横向放不下按列宽等比收窄。2026-11-07 撤除外框收缩系数：它让缩略区比例变 `0.88 × aspect`、contain 必然留边，与「铺满」互斥；`RecentsCardMetrics` / `recentsThumbSize`）；卡片 = 保活实例本身（2026-10-30 起不再有应用自绘预览面）；应用侧内容裁决在 `../wasmnest-apps`；跑桌面 `test:run` + 真实 `tauri:dev` 目验（多实例实时渲染成本） |
| 改移动宿主壳 / 运行面 / 注册表 / 多任务卡 / 快捷卡片 | `wasmnest-mobile/src/shell/registry.ts`（职责边界：只注册不决策）+ `surfaceAppRegistry.ts`（每应用独立 Vue 应用；`attach` / `detach` / `attachPreview` / `fitPreview` / `detachPreview` / `dispose`）+ `surfaceRuntime.ts`（注册表单例 + 对账 + 卡片搬运包装）+ `surfaceIntent.ts`（快捷卡片 → 运行面的入口意图通道：按 appId 排队 / 订阅补投 / 停用清空）+ `components/screens/ShellSwitcherScreen.vue` / `components/ShellSurfaceTile.vue`（运行中卡展示真实实例，未运行卡回退图标 + 元信息）+ 快捷卡片面 `slotCards.ts`（展示上限）+ `composables/useSlotCarousel.ts`（自动轮播）+ SDK `src/ui/QuickCard.vue`（公共外观）+ 移动 SDK `src/types.ts`（`UIRegistry`）+ 悬浮导航（App 根装配，`components/ShellFloatingNav.vue`；返回键与系统返回同源：壳内 `composables/useShellSystemBack.ts` 的 `useShellBackAction`，壳外整页路由 `router/standaloneBack.ts`；壳内屏栈见 `composables/useShellNavigation.ts`）+ docs/architecture.md §2；优先移动 SDK dev-shell 预览，真机 `tauri:android:dev` 验证 |
| 改前端动效 / 过渡 / 手势反馈 | `docs/frontend.md` §4.3（7 个动效 skill 的分工与本仓硬边界：无动效运行时依赖 / 单文件产物 / 禁止常驻动画 / 必须 reduced-motion / detach 不卸载）+ 现有取值真源与锁：桌面 `src/utils/pageTransition.ts` + `src/style.css` 的 `.page-*` / `.page-swap` 段 + `src/__tests__/style/pageTransition.test.ts`（时长 token 单一来源 + reduce 分支）；动效编排先例 `useSlotCarousel`（切后台 / reduced motion 停走）；含动效改动必须显式 `/skill:review-animations` 审；跑该端 `test:run` + 真实 webview 目验（桌面 `tauri:dev` / 移动真机） |
| 改插件机制 / 生命周期 / 能力接线（Rust） | 该端 `src-tauri/src/plugin/**`（`app/` 生命周期 / `domains/` 能力域接线 / `commands/` 命令面 / `host/` 平台缝；每域一文件，端口 adapter + 白名单条目同处，**先读文件头注释**）+ 能力仓对应 crate；跑该端 `cargo test` |
| 改权限 / 授权闸门 | 本端 SDK `rust/src/permission.rs`（词汇真源）+ docs/contracts.md §4 + docs/security.md §1；生成物重出（桌面 SDK 目录 `pnpm run gen:permissions`）；跑相关锁 |
| 改 WIT / ABI / 契约 | docs/contracts.md §2/§3 全链 + `scripts/compose-wit.mjs`；**不在端生成物里改**；改完重拼、重建受影响 app 产物、同步 manifest |
| 改 WIT 包划分 / 加能力域包（ADR 0061） | 能力仓 crate 的 `wit/<domain>.wit`（`package` 行 + `WIT_PACKAGE`）→ 端 `compose.json` 的 `caps.<key>.{file,package}` → 端 `wit-src/` 新分片（含 `world cap-<key>`）→ `node scripts/compose-wit.mjs --all` → 宿主 `MODULE_INTERFACES` / SDK import 路径按包改写 → docs/testing.md §3「拆包最小验证集」；顶层 `wit/` 只放 `wasmnest:plugin` 包（其余进 `deps/`） |
| 改 SDK（TS / Rust 面） | 该端 `packages/plugin-sdk-*/`（README + `src/types.ts` / `rust/src/lib.rs`）；跑 SDK `test:run`；发布走 `package-sdks.mjs`。**桌面 SDK 的 README / template 仍是旧贡献面形态（已知漂移，docs/contracts.md §5.2）——写新代码以应用仓现有 app 为形态基准** |
| 改桌面 dev-shell（浏览器预览） | `packages/plugin-sdk-desktop/dev-shell/`（`src/shell/types.ts` = 挂载契约声明 + `src/shell/mount/devAppMount.ts` = 装载 + `src/shell/components/**` = 宿主 chrome + `src/mock/**` = 命令 / 事件 mock）；**改宿主 `src/shell/mount/useAppMount.ts` 的契约或 `src/style.css` / `src/shell/styles/shell.css` 的 token 时必须同步 dev-shell 侧**（两道锁：`dev-shell/__tests__/shell/contractDrift.test.ts` + `dev-shell/__tests__/visualParity.test.ts`）；跑 SDK `test:run` |
| 改构建 / dev 脚本 | 对应脚本头注释（自解释）+ 根 `scripts/app-paths.mjs`；桌面还有 `src/__tests__/scripts/pluginWatchCopy.test.ts` 等脚本锁 |
| 新增 / 改名 / 停用桌面应用 | 应用仓先按 `../wasmnest-apps/AGENTS.md` §5 清单走；本仓四处注册表 + 一处路由 + 两处锁必须同步：`scripts/plugin-build.js` `PLUGINS`、`scripts/plugin-dev.js` `PLUGINS`、`scripts/dev-run.js` `PLUGIN_WATCH_CMDS`、`src/shell/composables/useShellApps.ts` `SURFACE_ROUTES`（+ `src/router/index.ts` 路由条目）、`hostAppBoundaryLock.test.ts` 的 `APP_ENTRIES` + `release-manifest.json` |
| 新增 / 停用移动应用 | 移动构建自动扫描 `apps/*/mobile`（无注册表）；只需同步 `release-manifest.json`；机制差异读 docs/architecture.md §4 |
| 改跨端传输 / 认证 / 配对面 | docs/architecture.md §6（跨端协议）；穿透链路（中继预留 / relay 地址 / WAN 放行）另读 docs/nat-traversal.md；改完去 `../wasmnest-test/cross-end-tests` 跑真实互连（零 mock），穿透改动另跑其成员 `relay-transport`（`cargo test -p relay-transport`） |
| 改 Android 原生（Kotlin / manifest / gradle） | `wasmnest-mobile/src-tauri/gen/android/**`；改 Kotlin 必须 gradlew 验证；`tauri android init` 重建后手工恢复手写面 |
| 清 target / 磁盘吃紧 | `docs/target-governance.md`（落点全景 + 三级阶梯 + 前置检查；清共享 target 前先查有无并行构建）；产物落点排查见本文末行 |
| 排查「改了没生效」/ 产物路径 | 桌面 `scripts/{dev-run,plugin-build}.js` 与 `packages/plugin-sdk-desktop/bin/plugin-watch.js`、移动 `scripts/plugin-build.js`、根 `scripts/app-paths.mjs`；先确认产物是否真写进 `src-tauri/resources/plugins/<end>/<id>/`；再确认宿主扫描目录（桌面 dev 是 `target/debug/resources/…` 运行时副本——源目录删除不会自动同步，幽灵目录只在这里活着） |
| 发布 / 版本 | **端到端入口 docs/release-spec.md**（顺序 + 版本决策）+ docs/contracts.md §2.1（manifest 判据）+ `scripts/bump-version.mjs` + `scripts/package-sdks.mjs`；tag 规则见 docs/public/git.md §6 |
| 定位代码 | 本文 §7（代码查找纪律） |

## 7. 代码查找纪律

- 探索定位**先读目录级头注释**：本文 §1 树 → 目标目录（如 `src-tauri/src/plugin/` 二级分层：`commands/` / `app/` / `domains/` / `host/`，头注释写明职责与接线口径）→ 再 `ls` / `rg` 找文件；禁止未读头注释就全仓盲 grep。
- 两端同构文件（`frontendLogger` / `invoke` / `check-target-size` / `dev-run` / i18n 等）改动前先看另一端是否有同源副本——同构纪律要求同批修改或写明只改一端的原因。
- 生成物与源文件同名混淆高发（`rust/wit` vs `compose.json`；权限词汇 vs `permission.rs`）：改前确认自己在改「真源」还是「生成物」（docs/contracts.md §2.3）。
- 锁索引：分析「为什么这么写」时，优先找同名 `.test.ts` / `*_lock.rs`——本仓大量设计约束以锁形态存在，读锁最快（锁清单见 §8）。

## 8. 锁索引（读锁最快的设计约束）

| 锁 | 位置（本仓） | 钉住什么 |
| --- | --- | --- |
| `hostAppBoundaryLock.test.ts` | `wasmnest-desktop/src/__tests__/` | 宿主零 app 源码 import、零 `__WASMNEST_SHARED__`、零旧贡献面；逐字校验五个桌面 app `src/entry.ts` 的 `mountApp` 契约；**L5 自绘预览契约退役锁**：宿主不得再声明 / 装载 `mountPreview`、`AppPreviewTile.vue` 不得回归、app 卡必须挂 `AppSurfaceTile`、卡片搬运路径禁用 `refreshChannelToken` / 写存储（**新增 / 改名桌面应用必须同步其 `APP_ENTRIES`**） |
| `tailwindContentCoverage.test.ts` | 同上 | 宿主 Tailwind content 不得残留 app 路径 |
| `appBundlePathLock.test.ts` · `appChromeLock.test.ts` | `wasmnest-desktop/src/__tests__/shell/` | 挂载包路径单一来源（`resources/plugins/desktop` 层级）；壳标题栏常驻、应用不得自绘标题栏/窗口控制/拖拽区 |
| `appSurfaceKeepAlive.test.ts` · `useAppMountKeepAlive.test.ts` | `wasmnest-desktop/src/__tests__/shell/mount/` | **表面保活**：挂载槽常驻（`v-show`，不得回 `v-if` 分支）、销毁点唯一在 `ShellHost` 运行态 disposer、挂载槽切走只 `detach`、界面租约跟实例生命周期（首次创建 acquire / dispose release）、`setActive?` 是可选契约；装载层行为（复用不重建、detach 不销毁、并发首次 mount 合并为一次） |
| `appSurfaceFlight.test.ts` · `layerFade.test.ts` · `appSurfaceRegistry.test.ts` · `appSurfaceTile.test.ts` | `wasmnest-desktop/src/__tests__/shell/mount/` | **槽 ↔ 多任务卡缩放飞行**（2026-12-13）：从当前可见矩形起飞 / **逐帧写 `transform` / `opacity`、不挂 CSS 过渡**（WebKitGTK 合成器动画结束帧回放；CSS transition / WAAPI / @keyframes 均复现，逐帧写 0/3）/ 落地后待接手实例仍停在飞行层（**有停靠实例不拆层**）/ 兜底定时器（rAF 停摆也能落地，不依赖 `transitionend`）/ 改向不跳变 / 取消不触发旧落地意图 / 动效关闭与后台实例不飞；`layerFade` 逐帧 opacity 补间（中途改向续接、动效关闭直接到位）；注册表飞行态（`detachPreview` 无效、`attach` / `attachPreview` / `detach` / `dispose` 接手时清飞行样式）；卡片 `deferred`（飞行期间不自己搬实例、`canPresent()` 不抢飞行中实例）与缩略区不做淡入 |
| `shellExtensions.test.ts` · `shellStatusBar.test.ts` · `shellExtensionWiring.test.ts` · `settings/settingsOrderLock.test.ts` | `wasmnest-desktop/src/__tests__/shell/` | 壳扩展点注册语义（排序 / 覆盖 / Disposable / 主题 token 与 glyph 校验）、状态栏分区与动作失败隔离、ShellHost 装配接线、设置页顺序（**关于固定最后**） |
| `shell/composables/shortcutsModel.test.ts` · `useShellShortcuts.test.ts` | `wasmnest-desktop/src/__tests__/shell/composables/` | 快捷键（ADR 0060）：**出厂键位自洽**（九动作默认绑定必须全部通过标准策略——含 Ctrl/Alt、互不冲突、不踩保留键，改默认表即红）、`e.code` 组合键规范化 / sparse 合并 / 应用卡轮换；capture 抢占边界（命中才拦截、未注册组合放行、总闸与 IME 让位、teardown、覆盖生效与清空归还应用） |
| `shell/shellFloatingNav.test.ts` · `shell/composables/useShellSettingsFloatingNav.test.ts` | `wasmnest-desktop/src/__tests__/shell/` | 悬浮导航：开关默认关不渲染、返回 / 回主屏 / 多任务动作接线（返回与工具栏同用 `canGoBack`，无可退时置灰）、拖拽阈值与归一化位置落盘、拖拽余波 click 吞没（断言 preventDefault——happy-dom 13.10.1 捕获期 stopPropagation 失效，升级后可恢复 spy 口径）、键盘替代路径（WCAG 2.2）、bottomReserve 状态栏让位、ShellHost 装配与 bareWindow 豁免、双语 key 在场；偏好读取默认值 / 单轴 clamp / 写穿 |
| `style/themePresetCoverage.test.ts`（双端各一）· `shell/composables/useShellTheme.test.ts` | `wasmnest-{desktop,mobile}/src/__tests__/` | 主题目录 ↔ 主题样式表一一对应、决策面不变量（授权/弹窗永不用玻璃、`--bg-card` 不变半透明）、玻璃主题核心表面覆盖（chrome / 卡片 / 控件 / 浮层，防止退化成只改圆角）、动效主题真有 keyframes 且 reduced-motion 守卫在位；主题落到 `<html data-theme>`、切回默认移除属性、扩展主题内联变量被摘除 |
| `pluginWatchCopy.test.ts` · `pluginPrecheck.test.ts` | `wasmnest-desktop/src/__tests__/scripts/` | 插件 watch 复制闭环（`copyIfChanged` / `copyManifestIfChanged` / `copyWatchArtifacts` 三组临时目录行为锁，#23 将复制链提为可注入依赖的导出）；**dev 预检行为锁**：旧 mtime 补齐（陈旧判定 / `--out` 直写 resources / `--rust-only` 快路径 / fail-fast / WASM→前端→清单→退役清理）+ **内容指纹增量**（`ensurePluginBuilds` 前后端指纹分离 / 无缓存保守重建 / 只重建变化半面 / 产物缺失补建 / 构建失败不更新缓存 / `skipWatch` 仅跳过运行期 watch、前端仍参与启动前预检 / 应用级 `shared/` 计入前端指纹）+ `refreshBuildCache`；**fresh 显式全量通道锁**（`cleanPluginArtifacts` 删旧产物含幽灵目录 + 删不掉 fail-fast / `rebuildAllPluginArtifacts` 走 `plugin-build --all`）+ 接线锁：`startPluginWatch` 调用共享复制链、`dev-run.js` 的 `runPluginPrecheck` 先于宿主启动点、默认「不 watch + 指纹增量」（issue #12 / #23，内部函数名不再逐个点名）；bedcode `--frontend-only` 由沙箱 fixture 驱动真实 build.js |
| 移动壳系列锁：`shellConstraintLocks`（含 **L7 壳内自足**）、`retiredHostUIRetirementLocks`、`shellRegistry` / `shellPermissions` / `shellMechanisms` / `shellHostEvents` / `shellAppSurface` / `shellAppRunScreen` / `appSurfaceKeepAlive` / `useAppSurfaces` / `shellHomeScreen` 等 20+ | `wasmnest-mobile/src/__tests__/shell/` | 壳内自足（不依赖旧界面目录）、退役路由 / 符号不回接、壳迁移面不得缩水、注册表 / 权限 / 机制行为；**运行面保活**（每应用独立 Vue 应用：注册表按「打开过 ∩ 运行中 ∩ 有运行面」对账建实例、停用即 dispose、切走只 detach） |
| `crate-structure-lock.test.mjs` | 根 `scripts/`（`pnpm run test:run`） | 契约 crate 常量保持 node 正则可解析的字面量形状；能力仓（`../wasmnest-lib`）无逃出 crate 目录的 `include!` / `include_str!` / `bindgen!` 路径；双端 `compose.json` 声明的 WIT 路径存在 |
| `check-markdown-links.mjs` | 根 `scripts/`（`pnpm run check:links`；husky pre-commit 暂存含 .md 时自动跑，issue #14） | 仓内跟踪 markdown 的**相对链接**（含图片）目标必须存在；外链 URL 与纯锚点不探测（跳过即明说，不做假绿）。挪动 / 改名 .md 或其链接目标时同一提交内过此锁 |
| `with-global-tauri-lock.test.mjs`（issue #22 / #16 / ADR 0058） | 根 `scripts/`（`pnpm run test:run`） | 双端 `tauri.conf.json` 的 `app.withGlobalTauri === false`（纯配置项无行为面，文本断言是唯一防回归手段；Seam 3 已跑红一次） |
| 跨端机制锁：`dual_end_approval_hash_lock`、`dual_end_ws_port_discovery_lock`、`permission_vocabulary_lock`（扩展）、`egress_contract_parity_lock`、`sdk_host_surface_parity_lock` | `../wasmnest-test/cross-end-tests/tests/` | 双端审批哈希同源且根级 `plugin.db` 不参与；health/mDNS 暴露 `wsPort`、移动直连缺字段 fail-visible + 隧道回退；双端权限并集 == 核心真源且零 `bus`；egress 理由码/事件名共享 + 移动 `may_prompt=false` 不弹窗；双端 SDK host 面与 WIT 一致（端差异白名单） |
| Rust 测试锁：`capabilities_lock.rs`（CSP）、`capability_crates_no_product_ids.rs`（零业务类型）、`capability_crates_unit_tests_only.rs`、`hot_path_logging_lock.rs`、`domain_contract_structure_locks.rs`、`empty_dir_lock.rs`、`lifecycle_command_registration_lock`、`command_registration_completeness_lock`（移动）、`crate_boundary_lock`（桌面 `tests/`：拆分产物清单全图 / 组合根唯一装配点 / **`system`·`server` 不反向依赖 `plugin` 域**） | 双端 `src-tauri/tests/` | 见各自头注释（含「迁移锁后跑红一次」纪律，docs/testing.md §4） |

**锁是契约清单，不是障碍**：你的合法改动若使某把锁的清单 / 白名单过期，必须**同一提交内同步更新该清单**（并在交付说明里点名）；禁止删锁、缩窄 glob、把断言改恒真来「变绿」。

### 8.1 源码文本锁盘点清单（owner + 处置，issue #18，2026-10-24）

上表之外的逐文件盘点：所有**读仓内源码 / 配置 / 清单文本做断言**的测试文件（判据：`readFileSync` 源文件并对文本做 `toContain` / 正则断言；读临时目录 fixture 的纯行为测试不在列）。新增源码文本锁的准入门槛见 docs/testing.md §4；本清单过期与代码同批更新。

**owner 一律 `binblink`**（现状无人认领）。性质三档：**边界契约**（跨构建单元 / 跨仓 / 发布面 / 退役面 / 安全红线，无编译期约束只能文本比对）、**接线锁**（入口真的调用了共享模块，应保持单条轻量）、**源码文本锁**（裁决 / 样式 / 结构事实——部分给出豁免理由保留，给不出理由的标待改造）。

| 锁文件（端） | 锁对象 | 性质 | 处置方向 | 为何不能用行为测试表达 |
| --- | --- | --- | --- | --- |
| `hostAppBoundaryLock.test.ts`（桌面） | 宿主零 app 源码 import / 零 `__WASMNEST_SHARED__`；`mountApp` 契约逐字同形；自绘预览契约退役（不得回接 `mountPreview`） | 边界契约 | 保留 | 宿主与独立挂载包是运行时装载关系，无编译期约束；契约漂移只在文本可比对时可见 |
| `tailwindContentCoverage.test.ts`（桌面） | Tailwind content 只扫宿主源码 + SDK 组件 | 边界契约 | 保留 | 被测对象就是 `tailwind.config.js` 的扫描范围文本本身 |
| `appBundlePathLock.test.ts`（桌面） | 挂载包路径单一来源；禁 `plugins/desktop` 落点字面量 | 边界契约 | 保留 | 同一路径约定前后端各写一遍的事故只能靠禁字面量防复发 |
| `i18nTemplateKeys.test.ts`（桌面） | 全壳 `t('字面量')` key 必须在 zh-CN 与 en 消息集存在 | 边界契约 | 保留（含防空转断言） | 跨全部模板与两套消息集的交叉一致性，无单点行为可测 |
| `style/pageTransition.test.ts`（桌面） | 过渡统一：退役过渡名零残留、命名唯一、无 out-in、token 单一来源 | 边界契约（行为面已提纯函数） | 保留 | 跨 6 文件的统一性契约；效果切换已行为化（`applyPageTransitionEffect`） |
| `shell/mount/appSurfaceKeepAlive.test.ts`（桌面） | 销毁点唯一、挂载槽常驻 `v-show`、租约跟实例生命周期 | 源码文本（结构事实） | 保留（头注释已述理由） | 覆盖停用 / 全部关闭 / 卸载 / 错误终态全路径的组件测试不现实；结构性事实是跨组件装配不变量 |
| `shell/shellExtensionWiring.test.ts`（桌面） | ShellHost 真的挂状态栏 / 主题接文档根 | 接线锁 | 保留单条轻量 | 组件测试全绿而装配缺失的场景无运行时覆盖；接线点唯一 |
| `shell/shellStyleWiring.test.ts`（桌面） | 入口接线 shell.css（含顺序）+ 被消费共享类仍在 | 接线锁 | 保留单条轻量 | 零引用死样式静默失效教训：类名照写而 CSS 没进构建，组件测试测不出 |
| `shell/recentsWiring.test.ts`（桌面） | 多任务四处装配点（主屏无运行区 / 工具栏入口 / 全屏层 / Host 挂载） | 挂载行为 + 接线锁 | 已改造（#23，2026-10-24） | 原 81 处 `toContain` 逐调用点按 #12 样板收敛为挂载行为（主屏无运行区 / 导航顺序 / 开关状态收敛=工具栏↔全屏层联合挂载共享 useShellState 同一 ref / 动作转发 / 卡片装配 DOM / 图标接线）；接线剩 1 条（ShellHost 模板挂 `<ShellTaskSwitcher />`）+ 退役面存在性扫描（ShellRecentsPanel / ShellCommandPalette）；几何纯函数面归 recentsLayout.test.ts |
| `shell/recentsLayout.test.ts`（桌面） | 卡片尺寸方向 / 几何 / 卡高上下限 / 缩略区比例铺满（纯函数行为测试在场）+ 组件接线与样式同源 | 接线锁（混合） | 2026-11-06 按「高度优先 + 缩略区零留边」重写 | 方向 / 几何 / 卡高三重交集 / 缩略区比例恒等 = 行为化；接线断言只证 `ShellTaskSwitcher` 真的用了 `recentsLayout` 且把 `thumbSize` 交给 `AppSurfaceTile`；contain 口径由 `appSurfaceRegistry.ts` 源码锁钉住 |
| `shell/settings/settingsOrderLock.test.ts`（桌面） | 设置分组顺序（关于固定最后） | 挂载行为（DOM 顺序） | 已改造（#23，2026-10-24） | 已按预告改法落地：挂载 SysSettingsView（主页面序）与 SysAppearanceView（外观二级页序，2026-10-28）断言分组标题的 DOM 顺序（分组组件以桩替身渲染），关于固定最后；源码顺序正则已删 |
| `shell/selectionStyle.test.ts`（桌面） | 选中态两套语言（勾章 / 黑底白字） | 源码文本（样式裁决） | 保留 | happy-dom 不计算 scoped CSS，选中填充色是样式表事实 |
| `shell/surfaceLadder.test.ts`（桌面） | 透明度三档阶梯（92% / 96%+blur / 实心） | 源码文本（样式裁决） | 保留 | 同上：透明度 / blur 是 CSS 事实，DOM 断言不可达 |
| `shell/wallpaperScope.test.ts`（桌面） | 壁纸挂壳根、宿主页面不得自铺底色 | 源码文本（裁决） | 保留 | 挂载层级与背景归属是渲染结构事实；「不得存在」的禁令只能扫描 |
| `shell/appChromeLock.test.ts`（桌面） | 壳标题栏常驻、应用不得自绘标题栏 / 窗口控制 / 拖拽区 | 源码文本（裁决 + 禁字面量） | 保留（改 bedcode 时同批维护） | 「不得出现标题栏 / 100vh」是宿主与 app 双侧禁令，禁字面量形态只能文本断言 |
| `shell/sysPermsChrome.test.ts`（桌面） | 系统页 chrome 常驻、权限页去「页中页」、SVG 图标重画 | 源码文本（裁决） | 保留（图标在场可随 Phase 2 顺带行为化） | 分层越界（fixed 悬浮胶囊压图标）是布局事实；SVG path 是品牌几何延续 |
| `shell/toolbarThemeToggle.test.ts`（桌面） | 主题切换按钮图标画当前态、文案说目标态 | 挂载行为 | 已改造（#23，2026-10-24） | 已按预告改法落地：mount ShellToolbar + 切主题断言图标（DOM path）/ aria-label / 尺寸；sun 光线内缩几何以 ShellIcon 渲染 DOM 断言（渲染资产），双语动作文案以消息对象断言（跨两套消息集契约）保留 |
| `shell/customWallpaper.test.ts`（桌面） | 偏好只存文件名 / URL 防穿越（行为测试在场）+ 命令调用落点 3 处 | 接线锁（混合） | 收敛：调用点 3 条 → 单条 | 行为部分已行为化；调用落点只证接线唯一性 |
| `brandMark.test.ts`（桌面） | 品牌位全仓 2 处、笔画与 icon.svg 逐字同源、旧笔画零残留 | 源码文本（品牌几何） | 保留 | SVG 描边曲线与图标的逐字同源是渲染资产事实，DOM 比对不了 path 数据 |
| `components/SplashLoading.test.ts`（桌面） | 绘画动画行为 + 品牌位尺寸与描边偏移公式（纯函数真源）+ CSS 动画回退退役扫描 | 挂载行为 + 纯函数 + 退役面 1 条 | 已改造（#23，2026-10-24） | clamp 档位与 offset 公式提纯到 splashTiming.ts（`SPLASH_LOGO_SIZE` / `splashStrokeOffset`，组件内联绑定消费，happy-dom CSSOM 丢 clamp 值 → 组件面以哨兵值注入证明绑定）；rAF 内联样式字符串断言已删（行为由逐帧驱动用例承载）；CSS animation 回退退役禁令 1 条保留（WebKitGTK 退化静态事故，行为测不出「曾经会动」） |
| `components/SplashLoadingTheme.test.ts`（桌面） | 开屏双主题四条不变量（SFC + 静态首屏 css + index.html 接线） | 源码文本（样式裁决） | 保留 | happy-dom 不解析 scoped CSS 变量；静态首屏在 JS 挂载前，只有文本可断言 |
| `shell/SplashLoading.test.ts`（移动） | 启动面真源线框与 icon.svg 逐字同源（120 条 / 双色 / 品牌 token）+ rAF 绘画行为 + 测量失败与 reduced-motion 降级 + 尺寸 / 偏移纯函数 | 挂载行为 + 纯函数 + 退役面 1 条 | 新增（2026-10-24） | 与桌面同组件、移动端只做前端展示（Android 原生开屏不动）；壳内禁硬编码色，品牌色走 `shell.css` 的 `:root` token（SplashLoading teleport 到 body，token 由 `main.ts` 提前加载） |
| `scripts/pluginWatchCopy.test.ts`（桌面） | copyIfChanged / copyManifestIfChanged / copyWatchArtifacts 行为（临时目录 fixture）+ 接线组：watch 1 条、dev-run 1 条、bedcode build.js（fixture 驱动真实脚本） | 行为测试 + 接线锁 | 已改造（#23，2026-10-24） | watch 复制链提为可注入依赖的导出 `copyWatchArtifacts`（plugin-watch.js 最小 diff，命令形态不变）并临时目录行为锁定（幂等 / 摘要感知 / fail-visible 记账）；接线剩 2 条轻量（startPluginWatch 调用共享复制链、dev-run 的 `runPluginPrecheck(...)` 先于宿主启动点——后者理由成立保留）；bedcode `--frontend-only` 由源码正则改为沙箱 fixture 驱动真实 build.js（假 vite / cargo 记账，不触发真实构建） |
| `scripts/runtimeCrateGate.test.ts`（桌面） | runtime crate 打包门禁纯函数行为 + Cargo.toml crate 身份（包名 / 二进制名 / git tag 依赖） | 边界契约（发布面） | 保留（tag 升级同批更新） | crate 身份就是 Cargo.toml 文本事实，`cargo package` / install 契约无行为替身 |
| `package-contents.test.ts`（桌面 SDK） | SDK 发布内容自足（files / exports / bin / 工具落点） | 边界契约（发布面） | 保留 | 「npm 包里必须有什么」本身就是包清单文本契约 |
| `composables/useLinkEncryption.test.ts`（移动） | 配置持久化 / 子开关行为 + WS 加密退役零残留扫描 | 边界契约（退役面） | 保留退役面 | 退役面 fail-visible：残留以任何形式回接即违规，只能扫描源码面 |
| `shell/appSurfaceKeepAlive.test.ts`（移动） | 每应用独立 Vue 应用：对账建实例 / 离开运行态 dispose +「打开过 ∩ 运行中」过滤 | 行为断言 | 保留 | 实例生命周期判据（T1–T13）见 `surfaceAppRegistry.test.ts` |
| `shell/retiredHostUIRetirementLocks.test.ts`（移动） | 旧宿主 UI 退役路由 / 符号零回接 + 正面钉（mobile-shell 默认路由在位）；R6 = #24 死码批次（死路由视图 / 路由名 / 孤儿组件零回接 + 路径级不在场钉）、R7 = #24 迁移批次（宿主提供组件五件套文件不在场 + `wasmnestHostComponents` 契约符号零回接）、R8 = 应用设置贡献面（`registerSettingsEntry` / `ShellSettingsEntry` 零回接；2026-10-25 退役，宿主设置页只陈列平台项，设置归应用自持） | 边界契约（退役面） | 保留 | 退役面防回接 = 禁字面量扫描；测试期门禁与 ESLint 分工（防 ignores 改窄） |
| `host_product_vocabulary_lock.rs`（移动 `src-tauri/tests/`，issue #24） | 移动宿主 Rust 源码 B1–B6 产品词汇零未登记（17 针 + 机制复合词 carve-out；白名单逐文件×逐词登记，来源 `docs/host-exceptions.md` §3/§4，#25 直连栈收敛后对应行随之删） | 边界契约（薄壳红线） | 保留（Seam 3 已跑红一次：`struct TestSessionStatus;` ⇒ 红点名文件与词） | B1–B6 命中是词汇存在性事实，产品语义没有行为替身；命中处置 = 例外登记或迁移票 |
| `shell/shellConstraintLocks.test.ts`（移动） | L1–L7 壳层约束（零资源访问 / 裸 invoke / 授权弹窗单挂载 / 无静默 catch / i18n / token-bound / 壳内自足） | 边界契约（安全红线） | 保留 | 安全三层封锁与壳内自足是禁区扫描不是行为；与 ESLint 分工为测试期门禁 |
| `with-global-tauri-lock.test.mjs`（根 scripts） | 双端 `tauri.conf.json` 的 `app.withGlobalTauri === false`（issue #22 / #16 / ADR 0058，2026-10-24） | 边界契约（暴露面收缩 + 跨构建单元） | 保留（Seam 3 已跑红一次） | 纯配置项无行为面：其全部效果恰是「`window.__TAURI__` 全局永不注入」这个否定事实，行为测试只能断言在场行为、断言不了缺席；conf 是 Rust 侧构建输入，改它不经任何编译检查。owner=binblink（平台仓）。已知例外：wdio 手动 harness（`@wdio/tauri-plugin` 1.4.0 webview execute 硬依赖该全局）属仓外测试基础设施、不进 CI 门禁，不构成回开理由 |
| `shell/shellHomeScreen.test.ts`（移动） | 主屏行为契约 + 跨端系统图标 path 与桌面 ShellIcon 逐字一致 | 边界契约（跨端，行为面不动） | 保留跨端契约 | 移动 / 桌面两套独立构建的图标资产无共享真源，一致性只有文本可比对 |
| `shell/shellNotifications.test.ts`（移动） | 通知行为契约 + 滑动指示层 color-mix 派生 1 条 | 源码文本（样式，单条） | 保留 | happy-dom 不解析 CSS，color-mix 派生色是样式表事实 |
| `shell/shellRecents.test.ts`（移动） | 多任务行为契约 + CSS 视觉裁决 + 退役 key 零残留 + ShellHost 过渡名接线 1 条 | 源码文本（混合） | 保留（CSS 与退役面有理由；接线单条合规） | CSS 视觉事实同上；退役 key 零残留同退役面；接线单条符合门槛 |
| `shell/wallpaperScope.test.ts`（移动） | 壁纸挂宿主根 + 运行面例外（app-run 底色层） | 源码文本（裁决） | 保留 | 同桌面壁纸作用域锁（双端同口径镜像） |
| `cli.test.ts`（移动 SDK） | validate 权限白名单子进程回归 + CLI 常量 ↔ `rust/src/permission.rs` 双真源同步 | 边界契约（副本同步） | 保留 | JS 硬编码白名单与 Rust 真源无编译期约束，漂移只有双文本比对可断言 |
| `componentize-manifest.test.ts`（移动 SDK） | 组件化工具落点（桌面 SDK exports + CLI 搜索链） | 边界契约（发布面） | 保留 | 跨包发布落点是 package.json exports 文本契约 |
| `contractDrift.test.ts`（移动 dev-shell） | dev-shell mini 壳 ↔ 宿主壳 types / nav 同形 | 边界契约（同构漂移） | 保留 | npm 自包含同构实现无编译期约束（头注释已述） |
| `visualParity.test.ts`（移动 dev-shell） | dev-shell ↔ 宿主视觉真源（token / Tailwind 主题）同源 | 边界契约（同构漂移） | 保留 | 同上；视觉漂移事故（墨纸体系）实证 |
| `crate-structure-lock.test.mjs`（根） | 契约 crate 字面量形状 / 无 `include!` 逃逸 / compose.json WIT 路径存在 | 边界契约（结构） | 保留（已在上表登记） | 字面量形状是给 node 正则消费的构建契约，非运行时行为 |
| `crate_boundary_lock.rs`（桌面 `src-tauri/tests/`） | 拆分产物清单全矩阵 / 组合根唯一装配点 / `system`·`server` 不反向依赖 `plugin` 域 | 边界契约（结构 + 模块方向） | 保留（Seam 3 已跑红一次：注入 `crate::plugin` 探针 ⇒ 红点名文件与行） | 拆 crate 清单跨目录、同 crate 模块可互引，均无编译期约束；全图只有宿主同时看得见六份清单 |

**Phase 2 首批改造建议（误红风险最高，均桌面端——已随 issue #23 于 2026-10-24 全部落地，#12 样板推广执行）**：

1. `shell/recentsWiring.test.ts`（已改造）：81 处逐调用点断言收敛为挂载行为 + ShellHost 接线 1 条 + 退役面扫描；mutate 证明：删 ShellHost 挂载 / 主屏回铺运行带 / 工具栏脱离共享开关各红一次。
2. `scripts/pluginWatchCopy.test.ts` watch 组 2 条 + bedcode `build.js` 1 条（已改造）：复制链提纯为 `copyWatchArtifacts` 行为锁，bedcode 改沙箱 fixture 驱动真实 build.js；mutate 证明：复制链退回无条件 cpSync / `--frontend-only` 漏调 buildFrontend 各红一次。
3. `shell/settings/settingsOrderLock.test.ts`（已改造）：mount 断言分组 DOM 顺序；mutate 证明：关于挪到复位之前红两次。
4. `shell/toolbarThemeToggle.test.ts`（已改造）：mount + 切主题断言图标 / aria-label；mutate 证明：图标写死月亮红两条。
5. `components/SplashLoading.test.ts` rAF / clamp 2 条（已改造）：clamp 档位与 offset 公式提纯 `splashTiming.ts` + 挂载断言；mutate 证明：档位回退 96px / 组件解绑尺寸常量各红一次。

## 9. 文档索引

| 需求 | 入口 |
| --- | --- |
| 本仓命令全集（根 / 桌面 / 移动 / 应用 / target 治理 / husky） | `docs/commands.md` |
| 架构硬约束（宿主薄壳六判据 / 桌面挂载形态 / 双端差异 / 权限闸门 / 数据库 / 跨端协议） | `docs/architecture.md` |
| 内网穿透（中继原理 / 部署与防火墙 / 客户端配置真源 / 排障） | `docs/nat-traversal.md` |
| 插件与 SDK 契约（plugin.json / 权限 / WIT 链 / 生成物 / 变更流程） | `docs/contracts.md` |
| 发布规范（发布顺序 / 有变化才发决策 / 各阶段门禁 / 失败回滚） | `docs/release-spec.md` |
| 前端规范（零资源访问三层封锁 / 挂载包形态 / 移动壳优先 / i18n） | `docs/frontend.md` |
| 对外品牌文案（主标 / 副标句 / 技术意象句 / 备选池 / 落地位置） | `docs/brand.md` |
| Rust 规范与注释命名 | `docs/backend.md` |
| 安全与日志红线 | `docs/security.md` |
| 宿主受控登录窗口（browser-login）跨仓 spec | `docs/design/host-credential-login.md` |
| 决策记录（ADR 索引；0055–0057 出处登记 / 0058 前端信任边界威胁模型） | `docs/adr/README.md` |
| 单元测试 / 完成定义与验证 | `docs/testing.md` |
| 构建资源与 target 清理（四仓落点 / 三级阶梯 / 验证） | `docs/target-governance.md` |
| wasm 应用开发检查清单（双端红线，迁自旧仓 issue #14） | `docs/knowledge/wasm-app-development-checklist.md` |
| 本机 agent 技能集（pstack）使用指南 | `docs/pstack-skills-guide.md` |
| 桌面 wasm 应用开发指南 / API 参考（迁自旧仓 issue #14；SDK README 死链的现去向） | `wasmnest-desktop/docs/wasm-app-dev-desktop.md`、`wasmnest-desktop/docs/knowledge/wasm-app-dev-guide.md` |
| 移动 wasm 应用开发指南（迁自旧仓 issue #14） | `wasmnest-mobile/docs/wasm-app-dev-mobile.md` |
| 提交回滚与 Git 规则 | `docs/git.md` |
| 依赖方向 / 跨仓锁 / 禁行清单 | `docs/boundaries.md` |
| 跨仓版本 / 发布装配 | `release-manifest.json`、`scripts/check-release-manifest.mjs`、`scripts/bump-version.mjs` |
| WIT 拼装 / 契约版本 | `scripts/compose-wit.mjs`、`../wasmnest-lib/wasmnest-contract/src/lib.rs`、双端 `compose.json` |
| 应用侧硬约束（业务主场） | `../wasmnest-apps/AGENTS.md` + 各 app `plugin.json` / `scripts/build.js` |
| 能力仓（引擎 / 契约真源） | `../wasmnest-lib/`（`wasmnest-wasm-core/wit/core.wit`、各域 `wit/<domain>.wit`、`wasmnest-contract/`；平台侧唯一 resolver = `scripts/lib-paths.mjs`） |
| 跨端互连测试 | `../wasmnest-test/cross-end-tests/` |
| 本机 Docker 部署事实 | `docs/docker.md` |
| 旧仓（代码冻结 · 文档真源与回退点） | `../../BedCode/`：`docs/adr/`（ADR 0017/0019/0022/0030/0033/0051/0052 等，冻结于 0054；0055–0057 正文未成文，出处登记在本仓 `docs/adr/README.md`）、`docs/knowledge/`（build-process / wasip3-toolchain / logging / plugin 清单等）、`docs/commands.md`、两端 `docs/code-map.md`——引用时注意旧仓代码与三仓现状有差异，机制以新仓代码为准 |
| 桌面 SDK | `wasmnest-desktop/packages/plugin-sdk-desktop/`（README 有已知漂移，docs/contracts.md §5.2） |
| 移动 SDK / 运行面类型 | `wasmnest-mobile/packages/plugin-sdk-mobile/`（`src/types.ts` = `UIRegistry` 真源） |
| 宿主构建 / dev 脚本 | 各端 `scripts/`（头注释自解释）+ 根 `scripts/{app-paths,app-script,adaptive-run}.mjs` |
| 沙箱 / 基准 | `e2e/specs/`、`../wasmnest-test/perf-tests/`（宿主侧基准驱动）、`packages/plugin-sdk-desktop/tools/componentize/` |
| 编辑器 / 格式化 | `.editorconfig`、`.prettierrc.json`、根 `eslint.config.js`、两端 `tailwind.config.js` / `.stylelintrc.json` |