# 命令全集（根 / 桌面 / 移动 / 应用 / 工具）

> **本文件是 `AGENTS.md` 的拆分文档（命令）**：双端与根工具的全部命令、通用约定、target 治理、测试门禁。
> **包管理器一律 pnpm（禁止 npm）**；根 `pnpm install` 只为根 lint / husky / 根脚本，**两端依赖各自目录安装**；Rust **无根 workspace**，命令在各自 crate 根跑（宿主 = `<end>/src-tauri`）。

## 1. 通用约定

| 项 | 要求 |
| --- | --- |
| Tauri | **2**（写 API 前确认是 v2） |
| wasmtime | **双端 48**，升级必须双端同步（ADR 0019）；桌面 `[patch.crates-io]` 把 `wasmnest-plugin-api` 指回工作树 SDK（平台仓根 `.cargo/config.toml`），**patch 目标版本必须与能力仓声明一致**（不一致 cargo 直接失败，别去放宽） |
| wasip3 工具链 | 桌面一般应用走 `wasm32-wasip3`，pinned nightly 单一事实源在 `scripts/wasip3-toolchain.sh`（`WASIP3_NIGHTLY`，当前 `nightly-2026-09-16`；切换点 stable ≥ 1.99 写在该脚本头注） |
| sccache | 根 `.cargo/config.toml` 强制 `rustc-wrapper = "sccache"`——未装则一切 cargo 命令直接失败，**这是显性失败设计，不要加降级绕过**；绝不要设 `CARGO_INCREMENTAL=1`（sccache 会拒绝执行，见 `.cargo/config.toml` 注释） |
| 构建资源自适应 | 重型构建用 `node ../scripts/adaptive-run.mjs -- <cmd>`（可在任一目录以正确 cwd 执行）；逃生阀 `WASMNEST_ADAPTIVE=0`、档位 `WASMNEST_BUILD_PROFILE=parallel\|balanced\|serial` |
| Android 工具链 | JDK / SDK / NDK 由移动端 `src-tauri/gen/android` 分发包管理，不自行安装另一套 |

## 2. 平台仓根（`wasmnest/`）

| 命令 | 说明 |
| --- | --- |
| `pnpm install` | 根依赖（eslint / prettier / husky） |
| `pnpm run test:run` | 根脚本自测（`node --test "scripts/*.test.mjs"`：adaptive-run / build-profile / build-fingerprint） |
| `pnpm run check:wit` | WIT 拼装漂移锁（== husky 判据；改了契约真源后必跑） |
| `node scripts/compose-wit.mjs --all` | 双端重拼 WIT 生成物（bump / 改真源后） |
| `pnpm run check:manifest` | `release-manifest.json` 一致性（判据见 docs/contracts.md §1；含 `hostRuntime` 段） |
| `pnpm run check:links` | markdown 死链锁（仓内跟踪 .md 的相对链接目标存在性；husky pre-commit 暂存含 .md 时自动跑；外链 / 锚点不探测——issue #14） |
| `node scripts/check-release-manifest.mjs --print-hash` | 打印当前双端 WIT 指纹（更新 manifest 用） |
| `node scripts/set-host-version.mjs <x.y.z>` | **发布时**同步宿主运行时版本三处（manifest `hostRuntime.version` / `tauri.conf.json` / `src-tauri/Cargo.toml`）；只写文件，不发布、不提交 |
| `node scripts/bump-version.mjs --patch\|--minor\|--major\|-v X.Y.Z [--desktop\|--mobile\|--both] [--commit] [--tag]` | 双端版本号（各 3 处） |
| `node scripts/package-sdks.mjs --list \| --target <desktop\|mobile\|all>` | 两端 SDK 构建 + 打包（npm tarball + crates + zip + SHA256 清单） |
| `node scripts/app-script.mjs <slug> <desktop\|mobile> <script>` | 转发到应用仓单 app 脚本（见 §5.3） |
| `node scripts/vendor-apps.mjs [--dest <目录>] [--end desktop] [--only <id,...>] [--dry-run]` | 把应用仓已发布的成品包（`<slug>-<end>-v<ver>.zip`）校验后铺进宿主随包目录（默认 `wasmnest-desktop/src-tauri/resources/plugins/desktop`）。三道校验：zip sha256 / 元数据 `source.libRef` == 清单 `repos.lib.tag` / 解出的 `plugin.json` 对齐清单；发布流水线用它内置应用（见 docs/contracts.md §7.1） |
| `node scripts/adaptive-run.mjs -- <cmd>` | 自适应构建包装 |
| `node scripts/audit-rust-tests.mjs` · `scripts/run-test-split.sh --crate <子串>` | Rust 测试体量审计 / 批量拆分（见 docs/testing.md §3） |

## 3. 桌面端（`wasmnest-desktop/`）

| 命令 | 说明 |
| --- | --- |
| `pnpm install` | 本端依赖（独立 workspace，`packages/*`） |
| `pnpm run tauri:dev` | 宿主 dev（`scripts/dev-run.js`）：端口预检 → **按内容指纹增量更新插件产物**（逐应用比对前端 / 后端输入指纹，只重建有变化的应用 / 半面；2026-12-01 起为默认）→ `tauri dev`。**插件前端 watch（热加载）默认关闭**——产物启动后不再变动，宿主不被打断；需要会话内热改前端加 `--watch`；`--fresh` 强制删旧产物 + 全量重建，`--reuse` 退回 mtime 陈旧补齐。宿主启动的 file watch 覆盖整个 `src-tauri/`——**别在宿主冷构建期间手工往 `src-tauri/` 拷产物**，会触发重启风暴（机制见 `scripts/dev-run.js` 头注释） |
| 裸 `tauri dev` | 等价地保证插件产物最新：`tauri.conf.json` 的 `beforeDevCommand` 串入 `node scripts/plugin-precheck.mjs`（与 dev-run 共用同一预检模块），**默认也按内容指纹增量构建**（dev-run 路径下该预检经 env 得知已更新，只做幂等增量复核）；`node scripts/plugin-precheck.mjs --fresh` 强制全量、`--reuse` 退回 mtime 陈旧补齐 |
| `pnpm run tauri:build` | 生产构建（`scripts/tauri-build.js` 解析 updater 签名；无密钥时自动关闭更新包产物；成功后把安装包重命名为 `<name>-<version>-release-<arch>[-setup].exe/.deb` —— **本地与 CI 同名**，命名规则在脚本头注释固定）。**插件来源**：本地构建前按内容指纹增量更新 app / server 产物（`plugin-precheck`）；GitHub Actions 发布构建使用 vendor 阶段铺入的已发布成品（`WASMNEST_BUILD_PLUGIN_SOURCE=published`），不跑本地预检 |
| `pnpm run host:pack` | 产出「可直接运行的宿主产物**目录**」（`scripts/package-host.mjs`；产物契约 = 应用仓 `.scratch/2026-10-21-host-runtime-distribution/CONTRACT.md` §1）。默认写 `dist-host/host-desktop/`（**不在 `dist/` 下**，避免被 `vite build` 清空）；`host-version.json` 的版本事实来自 `release-manifest.json` 的 `hostRuntime`。**不再产出 tar.gz / sha256**（2026-10-28 裁决：平台仓不发布任何压缩包，分发走安装包）。`--skip-build` 复用 `src-tauri/target/debug/<bin>` 重铺产物；`--out` 覆盖落点；`--via-cargo` 绕开 tauri CLI 版本一致性检查。应用侧以 env `WASMNEST_PLUGINS_DIR` 指定 plugins 目录 |
| `pnpm run plugins:build` | 全量应用构建（`scripts/plugin-build.js --all`，注册表 = 5 个应用名单单一真源，见 §5.1） |
| `pnpm run plugins:dev` | 单插件 dev 构建（`scripts/plugin-dev.js`，见 §5.2） |
| `pnpm run test:run` | vitest（宿主 `src/__tests__` + **桌面 SDK 契约测试** `packages/plugin-sdk-desktop/__tests__`） |
| `pnpm run test:e2e` | WDIO E2E（需 debug 二进制 + 已构建前端；`e2e/specs/{smoke,bench}.spec.ts`） |
| `pnpm run bench:zip` | 基准数据打包（宿主侧基准驱动已迁至 `../wasmnest-test/perf-tests`） |
| `cd src-tauri && cargo test` | 宿主 Rust 全量（含能力层 / CSP 锁、生命周期注册锁、e2e；**部分用例要求先构建随包插件产物** `resources/plugins/desktop`，见各测试头注释） |
| `pnpm run target:size` | target 治理（§6；显式运行，不挂 `prebuild`） |

### 3.1 通用宿主 runtime crate（L2，可选增强）

`src-tauri` 的 lib 角色同时是**唯一**可发布的通用 runtime crate（票据
`wasmnest-apps/.scratch/2026-10-21-host-runtime-distribution/` D4 / CONTRACT §5）：

| 项 | 值 / 命令 |
| --- | --- |
| crate 名 | `wasmnest-desktop-runtime`（`[package].name`；`[lib].name` 仍 `wasmnest_desktop_lib`） |
| 二进制名 | `wasmnest-desktop`（显式 `[[bin]]`，`host:pack` / E2E / 安装入口名不变） |
| 壳随包 | `src-tauri/shell-dist/`（**签入**），`tauri.conf.json` 的 `frontendDist` 指它 |
| 壳同步 / 漂移锁 | `node scripts/sync-shell-dist.mjs` / `node scripts/sync-shell-dist.mjs --check`（源 `dist/` 缺失时 fail-visible） |
| 发布门禁 | `node scripts/check-runtime-crate.mjs`（`cargo package --list` 必备条目 + crate 身份 + `cargo metadata --no-deps` + 壳漂移） |
| 本地安装 | `cargo install --path wasmnest-desktop/src-tauri --root <dir>` |
| 发布安装 | `cargo install wasmnest-desktop-runtime --version =0.0.3 --root <dir>`（SDK `wasmnest-plugin-api =0.0.3` 必须已上 crates.io） |

**安装通道偏离 CONTRACT §5.4（owner 裁决留档）**：CONTRACT 默认写「git tag 安装」，
但平台仓**刻意没有根 workspace**（30+ 独立 Cargo.toml / 8 个 target 落点，见根
`.cargo/config.toml` 头注），`cargo install --git <平台仓> wasmnest-desktop-runtime`
无法定位 crate。故 L2 的安装通道取 **crates.io**；能力仓依赖仍用 git tag
（`lib-v0.0.1`）固定编译期版本。**不要**为 cargo git 安装新增根 workspace（会改变
平台仓全部 target / lock 布局）。

依赖图与本地开发：11 条 `wasmnest-lib` 依赖 = git tag（tag 真源 =
`release-manifest.json` 的 `repos.lib.tag`）；桌面 SDK 已不是宿主直接依赖（批 2 /
issue #36），只作为能力仓 `wasmnest-wasm-core` 的 `desktop-assembly` 传递依赖走
crates.io 精确版本；同场开发由平台仓根 `.cargo/config.toml` 的
`[patch."https://github.com/7ZAI/wasmnest-lib"]`
与 `[patch.crates-io]` 指回兄弟目录 / 工作树 SDK（patch 不进发布包，`Cargo.toml`
内不得出现 `[patch]`——门禁脚本会转红）。

### 3.2 发布产物（唯一出口 = 终端用户安装包）

平台仓**不再发布任何 tar.gz**（2026-10-28 裁决）。发布链只有一条：

| 项 | 值 |
| --- | --- |
| 触发 | tag `v<product>`（平台仓 tag 规则 `vX.Y.Z`，**不带 host 前缀**） |
| workflow | `.github/workflows/product-release.yml`（`vendor` → `build` + `android` → `publish`） |
| 产物 | Windows `WasmNest-<ver>-release-x64-setup.exe`（NSIS perMachine）、Linux `WasmNest-<ver>-release-amd64.deb` + `WasmNest_<ver>_amd64.AppImage`、Android `WasmNest-<ver>-release-arm64.apk`、`latest.json`、各产物 `.sha256` |

- **桌面随包应用不本地构建**：`vendor` job 跑 `node scripts/vendor-apps.mjs`，下载应用仓成品包并按清单 sha256 / libRef / plugin.json 三道校验后铺进 `resources/plugins/desktop/`（`resources/plugins/**` 只入库 `.gitkeep`，漏了就发空壳安装包）。
- **移动端随包应用必须现场构建**：应用仓只发布 desktop zip（`apps.<id>.ends.mobile` 无 `package`），`android` job 按清单 `repos.apps.tag` 检出应用仓源码，由 APK 的 `beforeBuildCommand`（`pnpm run build:all` → `plugins:build`）构建移动插件（wasm32-unknown-unknown + componentize）后打进 APK assets；空壳判据 = APK 内至少一个 `assets/resources/plugins/**/plugin.json`。
- **Windows 安装包随带 VC++ 运行库**：宿主 release 走 `x86_64-pc-windows-msvc`（Rust 对 MSVC target 默认**动态链接** CRT），`stt` 的 whisper.cpp 是 C++（cmake 默认 `/MD`）再叠 `msvcp140.dll`。Windows 10/11 只自带 `ucrtbase.dll`，干净机器装完启动即报「找不到 MSVCP140.dll」。故 `build` job 在 Windows runner 上先把 `vc_redist.x64.exe` 下载到 `wasmnest-desktop/src-tauri/resources/vcredist/`（不入库，`.gitignore` 按 `*.exe` 排除；缺目录 Tauri 构建会直接失败，故 `.gitkeep` 必须留着），由 `src-tauri/nsis/installer-hooks.nsh` 的 `NSIS_HOOK_POSTINSTALL` 检测后静默安装。本机 Windows 构建同理：手动放一份 `vc_redist.x64.exe` 进该目录，否则安装器只在安装详情 / 弹窗里给出下载地址（不静默产出起不来的包）。
- 缺签名密钥（`TAURI_SIGNING_PRIVATE_KEY` / `WINDOWS_CERTIFICATE_*` / `ANDROID_KEYSTORE_*`）时构建**显性失败**，不产出未签名安装包；验证流水线用 `workflow_dispatch` 的 `unsigned=true`（Android 用一次性临时 keystore）。契约与密钥清单见 docs/contracts.md §7。

### 3.3 dev 专用 Windows exe（手动触发，非发布）

| 项 | 值 |
| --- | --- |
| workflow | `.github/workflows/dev-windows-exe.yml`（单 job `windows-exe`，`windows-latest`） |
| 触发 | **仅** `workflow_dispatch`；默认只允许在 `dev` 分支跑（`allow_non_dev=true` 才放行其他分支） |
| 产物 | Actions artifact `wasmnest-windows-dev-exe`：NSIS 安装包 `*.exe` + `.sha256`（保留 14 天） |
| 输入 | `lib_ref`（能力仓检出 ref；**默认留空** = 仓库变量 `WASMNEST_LIB_REF`，再兜底 `dev`）、`allow_non_dev` |

**只做 exe，不做发布**：不建 Release、不生成 `latest.json`、不校验 tag / 版本一致性、只读 `contents` 权限。
**不签名**：不注入 `TAURI_SIGNING_PRIVATE_KEY` ⇒ `wasmnest-desktop/scripts/tauri-build.js` 自动 `createUpdaterArtifacts=false`，产物无升级包（无 Windows 代码签名，SmartScreen 会提示未知发布者）。
**随包应用取清单钉版成品包**（`scripts/vendor-apps.mjs`），因此不检出应用仓、不装 wasip3 nightly；应用版本与应用仓 dev **不同步**，需要新应用时先重发应用仓并更新清单。

Windows 三个坑与发布链同口径，勿在本 workflow 里简化：短 `CARGO_TARGET_DIR=C:\tw`（CreateProcess 32767 上限）→ 现场构建 rustc 响应文件包装器并 `RUSTC_WRAPPER_INNER=none`（包装器必须在导出 `CARGO_TARGET_DIR` **之前**构建）→ 预置 `vcredist/vc_redist.x64.exe`。故产物落在 `C:/tw/.../bundle/nsis/`，`tauri-build.js` 的 `-release-` 重命名（只扫仓内 `src-tauri/target`）按设计不生效，文件名保持 Tauri 原生 `WasmNest_<ver>_x64-setup.exe`。
**unzip 依赖**：`vendor-apps.mjs` 用系统 `unzip` 解成品包；Windows 不自带，workflow 先探 MSYS2 / Git for Windows，缺失时用预装 Chocolatey 安装（不静默跳过解包）。
**首次启用**：`workflow_dispatch` 的「Run workflow」按钮要求该文件已存在于**默认分支**（`main`）；文件合到 `main` 后即可在界面选 `dev` 分支运行（或 `gh workflow run dev-windows-exe.yml --ref dev`）。

## 4. 移动端（`wasmnest-mobile/`）
| 命令 | 说明 |
| --- | --- |
| `pnpm install` | 本端依赖（独立工程 workspace） |
| `pnpm run tauri:android:dev` | Android dev（`scripts/dev-run.js`）：adb 定位 / **按内容指纹增量更新移动插件**（逐应用比对前端 / 后端输入，只重建有变化的应用 / 半面；2026-12-01 起为默认）→ `tauri android dev`；**插件前端 watch（热加载）默认关闭**，需要会话内热重建加 `--watch`；`--fresh` 强制全量，`--reuse` 退回 mtime 补建。**插件改动进应用后需手动重新激活生效**。启动前另跑 `android-precheck` 检查 Kotlin / Android 配置，变化时清理 Gradle 构建产物强制重编 |
| 裸 `tauri dev` / `tauri android dev` | `beforeDevCommand` 串入 `node scripts/android-precheck.mjs && node scripts/plugin-precheck.mjs`：先按内容指纹检查 Kotlin / Android 配置（变化时清理 Gradle 构建产物），再按内容指纹增量构建移动插件（dev-run 路径下经 env 跳过重复插件构建）；`node scripts/plugin-precheck.mjs --fresh` 强制全量；`WASMNEST_PLUGIN_PRECHECK_REUSE=1` 可跳过插件构建 |
| `pnpm run tauri:android:build` | Android 构建（`--target aarch64`；另有 `:build:emulator`（x86_64 debug）/ `:build:fast` / `:build:all`）。构建前经 `build:all` 先跑 `android-precheck` 检查 Kotlin / Android 配置，变化时清理 Gradle 构建产物 |
| `node scripts/android-precheck.mjs [--dry-run]` | Kotlin / Android 构建输入预检：按内容指纹检测 Kotlin / Manifest / Gradle / `tauri.conf.json` / `capabilities` 变化，变化时清理 `app/build`、`build`、`buildSrc/build` 并写缓存（`--dry-run` 只检查） |
| `pnpm run plugins:build` | 扫描 `../wasmnest-apps/apps/*/mobile` 全量构建（无宿主侧注册表） |
| `pnpm run test:run` | vitest（宿主 `src/__tests__`；不含 SDK） |
| `cd packages/plugin-sdk-mobile && pnpm run test:run` | 移动 SDK 契约测试（独立 vitest 配置） |
| `cd src-tauri && cargo test` | 移动宿主 Rust 全量（含纯净性 / 退役面 / 注册完整性等锁） |
| `pnpm run tauri:android:dev:log` | Android 日志流（`scripts/android-dev-log.js`） |
| `pnpm run target:size` | target 治理（§6；显式运行，不挂 `prebuild`） |

### 4.1 Android 真机无线调试（adb，联调 / 手工验收）

> 用途：不接 USB，在同一局域网内对真机做 dev 安装、日志抓取与 UI 操作（双端联调默认走这条）。
> adb 用移动端工程同一份 platform-tools（`ANDROID_HOME` / `ANDROID_SDK_ROOT` 下），不另装一套。

**首次配对（Android 11+）**

1. 设备与电脑接同一 Wi-Fi（关闭访客网络 / AP 隔离）；开发者选项 → 打开「无线调试」。
2. 设备「无线调试」页 → 「使用配对码配对设备」：记下屏幕上的 `IP:配对端口` 与 6 位配对码（配对端口与调试端口不同，每次开关都会变）。
3. 电脑执行（platform-tools ≥ 30）：
   ```bash
   adb pair <设备IP>:<配对端口>     # 按提示输入设备屏幕上的 6 位配对码
   adb connect <设备IP>:<调试端口>
   adb devices -l                   # 状态 device 即可用
   ```
4. 同网段且 mDNS 可用时，Android 11+ 常会**自动发现并连接**——`adb devices -l` 直接出现
   `adb-<id>-<code>._adb-tls-connect._tcp` 串口（本仓测试平板即此形态），可跳过手动 `pair/connect`；
   发现异常用 `adb mdns services` 排查。

**Android 10 及以下（USB 过渡）**：先用 USB 连上并授权，`adb tcpip 5555`，拔线后 `adb connect <设备IP>:5555`。

**多设备**：所有 adb 命令加 `-s <serial>`（serial 取 `adb devices -l` 第一列，mDNS 串口需整串引号）；
跑 `pnpm run tauri:android:dev` 前先 `adb disconnect` 掉多余设备，避免 Tauri CLI 选错设备。

**本仓联调闭环（命令在 `wasmnest-mobile/` 跑）**

| 目的 | 命令 |
| --- | --- |
| dev 启动（无线即可；自带插件 watch、adb fd0 shim 自愈、`adb reverse` 隧道预检） | `pnpm run tauri:android:dev` |
| dev 启动 + 日志落盘（推荐） | `pnpm run tauri:android:dev:log` → `.dev-logs/android-dev.YYYY-MM-DD.log`；`WASMNEST_DEV_VERBOSE=1` 含 Debug 级，`WASMNEST_LOG_NO_FILTER=1` 关过滤 |
| 只重装现成 debug 包（不重建） | `adb -s <serial> install -r src-tauri/gen/android/app/build/outputs/apk/arm64/debug/app-arm64-debug.apk`（arm64 真机；通用包 `.../universal/debug/app-universal-debug.apk`） |
| 实时看本方日志 | `adb -s <serial> logcat -v time \| grep WasmNest`（tag 族为 `WasmNest*`，含 Kotlin 侧 `WasmNest-*`；仓库脚本另有噪音过滤） |
| 重启应用 | `adb -s <serial> shell am force-stop com.wasmnest.mobile`，再从桌面/启动器打开（或 `adb -s <serial> shell monkey -p com.wasmnest.mobile -c android.intent.category.LAUNCHER 1`） |
| 截图（无界面验收 / 留证） | `adb -s <serial> exec-out screencap -p > /tmp/mobile.png` |
| 点按 / 输入 / 返回 | `adb -s <serial> shell input tap <x> <y>` · `adb shell input text <ascii>` · `adb shell input keyevent KEYCODE_BACK` |
| 热更失效时查反向隧道 | `adb -s <serial> reverse --list`；dev-run 启动日志会打印需要补建的 `adb reverse tcp:<port> tcp:<port>`（devUrl 与 HMR 两个端口），按它手工补即可 |

**坐标换算**：`input tap` 用设备物理像素（`adb shell wm size` 查看）。截图被查看器缩放时先按比例换算
（例：1600×2560 设备缩到 1200×1920 查看，展示坐标 ×4/3）；设备旋转后重新截图取点。

**断线与排障**

- 无线调试端口每次开关 / 重启都会变 → 重新 `pair` / `connect`；`adb devices` 出现 `offline` 先
  `adb disconnect <serial>` 再重连，仍不行就关开一次设备端「无线调试」。
- `adb kill-server` 会清掉 `adb reverse` 隧道（表现为改代码不热更、页面静默加载失败）——重跑
  `pnpm run tauri:android:dev` 会自动重建，或按上表手工补。
- 安装 / 调试被 MIUI 拦截：保持设备解锁并按屏幕提示允许安装；仍失败先用 USB 完成一次授权再切无线。
- 安全：无线调试只在可信局域网临时开启，用完关闭；配对码一次性，**禁止**把 adb 端口暴露到公网（见 `docs/security.md`）。

## 5. wasm 应用与插件

### 5.1 构建注册表与工具链

- **桌面**：应用名单单一真源 = `scripts/plugin-build.js` 的 `PLUGINS`（随包 9 个：bedcode / file-transfer / news / monitor / speech / auth-center / net-config / assistant / lanbitou；另含 `com.wasmnest.ai-chatbox`，标记 `bundled: false` 作为 apps 开发范例）；`pnpm run plugins:build`（= `--all`，CI/release 走这条）只遍历随包名单。显式 `node scripts/plugin-build.js --plugin com.wasmnest.ai-chatbox` 可构建范例，产物保留到下一次全量构建 / dev precheck 清理，不会默认进入安装包。
- **移动**：无宿主侧注册表，`scripts/plugin-build.js` 自动扫描 `apps/*/mobile` + `servers/*/mobile`；`EXCLUDED_PLUGINS` 让默认全量构建跳过 ai-chatbox，但显式 `--plugin` 仍可构建（产物保留供本地验证，下一次全量构建清理）。
- 桌面一般应用走 `wasm32-wasip3`（cdylib 直出 Component）；**file-transfer / news / assistant 例外**：双端单产物，走 `wasm32-unknown-unknown` + 桌面 SDK 的 `tools/componentize`（随 npm 包发布；产物落共享 target `target/wasm-apps/…`）。

### 5.2 单应用（单插件）调试命令

| 命令（在 `wasmnest-desktop/` 或 `wasmnest-mobile/` 跑） | 说明 |
| --- | --- |
| `pnpm run plugins:dev -- --plugin <id>` | 单插件 dev 构建（桌面 `scripts/plugin-dev.js`；可用 id 见 §5.1 PLUGINS 键，如 `com.wasmnest.assistant`） |
| `node scripts/plugin-build.js --plugin <id>` | 单插件全量（前端 + rust）构建 |
| `node scripts/plugin-build.js --plugin com.wasmnest.ai-chatbox` | 构建 apps 开发范例（桌面 / 移动均可；不随包，产物保留到下一次全量构建） |
| `node scripts/plugin-build.js` | 无参数默认构建 `com.wasmnest.bedcode`（bedcode） |
| `pnpm run plugins:build:frontend` / `plugins:build:rust` | 桌面便捷转发（assistant 单 app，走 `app-script.mjs`） |
| `node ../scripts/app-script.mjs <slug> <desktop\|mobile> <script>` | 转发应用仓单 app 脚本（见 §5.3） |

**bedcode 前端 dev 口径**：默认 `tauri:dev` 不做会话内热加载；`skipWatch` 只表示不注册运行期 watch，**启动前仍参与内容指纹增量预检**——前端源码或应用级 `shared/` 有变化时，宿主起来前会用 `--frontend-only` 重建一次（整包约 20s），无需手动命令。需要会话内热改其他应用前端时加 `--watch`（bedcode 仍不在 watch 名单）。

### 5.3 app-script 转发（`scripts/app-script.mjs`）

平台仓直接调应用仓脚本的唯一入口（源码读取同理只能经 `scripts/app-paths.mjs`）：`node scripts/app-script.mjs <slug> <end> <script>`，例如 `build:frontend` / `build:rust`。**宿主构建期禁止 import 任何 app 源码**（桌面 `hostAppBoundaryLock` 会测红）；宿主与 app 只有「运行时装载产物」一条关系。

### 5.4 产物落点与排查

- 产物目录：`<end>/src-tauri/resources/plugins/<end>/<id>/`（`resources/plugins/**` **不入库**，只由构建 / watch 脚本写入，勿手工拷）。
- **dev 产物保新闭环（默认内容指纹增量，2026-12-01）**：每次 dev 启动按应用工程的前端 / 后端构建输入指纹与 `.wasmnest-build-cache.json` 比对，只重建有变化的应用 / 半面；产物缺失或无缓存基线时保守重建一次。前端指纹覆盖应用工程根与应用级 `shared/`（如 assistant 的共享会话核）；桌面 `skipWatch` 只关闭运行期 watch，不跳过启动前预检（bedcode 前端有变化同样按需重建）。后端需构建且 `dist/` 缺失时回退一次全量（与旧 WASM 补建一致）。桌面 `scripts/plugin-precheck.mjs` → `ensurePluginBuilds`（按需 `--frontend-only` / `--rust-only` / 全量），移动 `scripts/plugin-build.js`（共用根 `scripts/build-fingerprint.mjs`）。`--fresh` 强制删旧产物 + 全量重建；`--reuse` / env `WASMNEST_PLUGIN_PRECHECK_REUSE=1` 退回旧的 mtime 陈旧补齐。重建一律 `--out` **直写 resources**：apps 仓 `build.js` 默认只写仓内 `.build/plugins`（G2 设计），不经 `--out` 时 resources 不更新。
- 桌面 dev 运行时的资源副本在 `target/debug/resources/plugins/desktop/`——源目录删除后副本**不会**自动同步（幽灵目录只在那里活着）；增量构建会删除被重建插件的旧运行时副本（`tauri dev` 启动时重新复制），预检收尾的 `ensureRuntimeCopies` 还会逐文件比对并整目录补齐缺失或陈旧的副本（Cargo 的资源复制在目录为空时不会留下变更判据，副本可能长期为空且不再自愈），`--fresh` 清场会连它一起删。排查「改了没生效」或「应用注册表为空」先查这条，再看 `scripts/{dev-run,plugin-build,plugin-precheck}.js`、根 `scripts/build-fingerprint.mjs`、`packages/plugin-sdk-desktop/bin/plugin-watch.js` 与根 `scripts/app-paths.mjs`。
- 会话内热加载（显式 `--watch`）闭环：改 app 源码 → vite rebuild → 复制进 resources → 宿主 `PluginDevWatcher` emit `plugin:dev-reload` → 前端 reloadPlugin 重载。默认关闭的理由见 `scripts/dev-run.js` 头注释「热加载开关」。

## 6. 构建资源与 target 治理

> **手工精确清理（磁盘吃紧时）→ `docs/target-governance.md`**：四仓落点全景（可清 / 禁清）、三级阶梯（测试产物 → `cargo clean -p` → incremental）、前置检查与完成验证。本节只保留显式治理与落点归属口径。

- 宿主 `src-tauri/target` 阈值 **15GB**：`pnpm run target:size` 显式触发 `cargo clean`（`scripts/check-target-size.js`）。**不再挂 `prebuild`**——普通前端构建不得顺手清掉 Rust 增量缓存；历史值与理由见脚本头注释，改阈值前先读它。
- **共享 target 目录只报告不自动删**：宿主 `target/fixtures`、`target/wasm-apps`（应用共享）等——删掉等于丢共享编译缓存；`cargo clean` 只对宿主自己的 target 目录用。
- 仓库根级历史共享落点 `target/server-libs`（server-lib 拆出后 6 crate 的共享落点）/ `target/host-kits`（wasm-core-lib-split 后机制内核 + 能力域同族）由桌面端治理脚本**报告**（不删）；跨端测试迁出后 `wasmnest-test` 的 target 不在本仓统计内。
- sccache 是编译缓存主力：`cargo clean` 后依赖不重编（命中缓存）。

## 7. 测试门禁与 husky

- **禁止跑 `pnpm run test`（vitest watch 不退出）**——一律 `test:run`。
- husky pre-commit 自动跑两道：① WIT 漂移锁（`compose-wit.mjs --all --check`）② 暂存前端文件 eslint（两端 `src` / `packages` 面，error 阻断）。钩子跳过（node 缺失等）**不等于门禁通过**——手工补跑。
- 跨端真实互连测试在 `../wasmnest-test/cross-end-tests`（同进程 path 依赖两端 `src-tauri`，零 mock）；改传输 / 认证 / 配对面必去跑（写法见该工程 README / 各测试头注释）。
- 完整测试矩阵（按改动类型）见 `docs/testing.md`。