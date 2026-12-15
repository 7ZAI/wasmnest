# 架构硬约束：宿主机机制、业务归应用（+ 数据 / 协议）

> **本文件是 `AGENTS.md` 的拆分文档（架构）**：宿主薄壳红线（B1–B6 判据与三问）、桌面挂载形态、退役面纪律、双端差异与锁步、权限与安全闸门总览、数据库、跨端协议。
> 本文件与 `AGENTS.md` 的硬约束**同级别**。机制实现落点见 `docs/codemap.md`；权限声明面见 `docs/contracts.md`；安全红线见 `docs/security.md`。

**一句话**：宿主只含「应用无关的通用引擎 + 安全闸门 + 装配机制」，一切产品概念（会话、终端、设备连接、文件传输、AI、Agent……）都是 wasm 应用。

## 1. 宿主侧无业务代码（强制红线）

**判定：宿主只回答「机制怎么做」，不回答「这件事是什么、给谁用、怎么组织」。**

### 1.1 口径：六条判据（命中任一即业务代码）

这是裁决词汇，报错信息与代码注释里直接用编号：

- **B1** 产品类型 / 字段：宿主以业务名词定义数据结构、枚举、状态、常量
- **B2** 业务编排 / 状态机：按产品语义推进的流程、队列、重试、封顶、状态迁移
- **B3** 业务真源：宿主持有产品事实的权威存储并对外读写
- **B4** 业务投影：把原语结果翻译成产品 wire 形状再对外消费
- **B5** 业务默认值 / 策略：宿主替插件决定「业务上该怎样」
- **B6** 业务生命周期挂钩：宿主解释产品事件并主动回调插件

### 1.2 归属裁决（三问，顺序不可颠倒）

1. **离宿主能实现吗？** 能（插件已有 `host-*` 存储 / 总线 / 事件 / 任务原语自建）→ **放插件**。
2. **携带产品语义吗？** 命中 B1–B6 → **放插件**。
3. 都不命中 → **放宿主**，且必须满足：WIT 纯增量（或走 ABI bump 流程，docs/contracts.md §3）、权限位有门禁落点、停用可回收。

「宿主已经能拿到这些数据」**不是**留在宿主的理由；判不准时从严判并停下问用户（AGENTS.md §0 优先级 2）。

### 1.3 宿主允许存在的四类薄壳

① **引擎实现** · ② **安全闸门**（权限判定、fail-safe 默认如「无应答 / 超时即拒」、配额仲裁）· ③ **通用注册表与寻址** · ④ **零解析窄转发**。四类之外的任何「顺手加的」业务逻辑都是越线。

### 1.4 强制执行机制

- **防回接锁**：越线回接会直接测红（锁清单见 docs/codemap.md §8）；新增退役面时同步补锁。
- **真源搬迁必配 fail-visible 三形态，缺一不可**：① 旧读路径删除或显性报错，**禁止**改成「查不到就返回空」② 旧 ABI 产物在实例化期点名缺失 interface 与重建版本 ③ 退役权限位 / 命令字眼加载即抛。
- **提交前自检**（改动落在宿主侧时逐条回答，答不出就停下问用户）：① 在宿主有第二个消费者吗？② 删掉它，第三方插件能用同一形状的既有原语自建吗？③ 是否新增了对产品事件的解释或回调（= B6）？
- **越线处理**：确需越线时停下向用户确认并记决策，禁止自行放松红线。
- **落地顺序**：ABI bump + 双端 WIT 副本同步 + 移动端影响评估（docs/contracts.md §3）。

## 2. 桌面端宿主形态（壳 + 挂载槽，机制 B / ADR 0057）

- **宿主壳**（`wasmnest-desktop/src/`）：主屏 + 系统页（`/sys/:pageId`：设置 / 应用管理 / 服务管理 / 权限与授权）+ 挂载槽。**宿主零业务状态**——不持有任何 app 内部状态；实例生命周期跟**应用运行态**走、不跟路由：**首次打开创建、切走只藏、停用 / 卸载才销毁**（见下条表面保活）。
- **表面保活（双端同一口径，2026-10-23 用户裁决）**：应用只要没被停用，切走就只是「藏起来」——前端 DOM / 组件实例保留（滚动 / 表单 / 列表 / 内存路由原样），脱文档或 `display:none` 后**不渲染**但 JS 定时器继续；后台持续渲染 / 动画**不做**（纯成本，对「切回来原样」无贡献，且桌面所有应用共享一个 webview）；唯一例外是多任务层打开期间——实例被搬进卡片展示真实页面，层收起即回后台（见下条）。桌面 = `appSurfaceRegistry` 记账（`attach` / `detach` / `dispose`）+ `AppMountSlot` 常驻（`v-show`）+ `ShellHost` 运行态 disposer（唯一销毁点）；移动 = 同口径的**每应用一个独立 Vue 应用**（2026-10-24 Level 1）：`surfaceAppRegistry` 容器注册表（模块级单例，与桌面同组生命周期判据）+ `ShellAppSurface` 适配器（ensure / attach 到运行屏插槽，状态面是容器兄弟节点）+ `ShellHost` 对账（「打开过 ∩ 运行中 ∩ 有运行面」都建实例，后台保持 detached；壳卸载只 detach）+ `useShellApps.stop` / `removeApp` 显式销毁（先 dispose UI 再拆插件上下文，refresh 兜底对账不依赖壳挂载）。宿主环境（平台信息 / `SURFACE_ACTIVE_KEY` 前后台信号等）经 `hostSurfaceEnv` 壳根收集一次、创建时逐应用注入（注入清单是契约）；共享运行时（vue / i18n / router 同一份，Pinia 走 `app-run-scope` 运行期作用域）。Vue 多实例解决应用上下文与错误边界（每实例独立 `errorHandler` 带 appId），不是 CSS / DOM / window / IPC 隔离（同 webview 同信任域，ADR 0058）。可选契约：桌面 `AppMountHandle.setActive?(active)`；移动运行面内 `inject(SURFACE_ACTIVE_KEY)`——应用可据此在后台暂停轮询 / 动画，不实现零影响（新增可选成员不 bump `MOUNT_CONTRACT`）。容量 = 打开过且仍在运行的应用数，**不做 LRU 淘汰**（运行中实例是用户显式状态，不得静默回收）。spec：`.scratch/2026-10-24-mobile-app-surface-vue-instances/spec.md`（承接 2026-10-23 表面保活语义）。
- **返回消费序（2026-11-21 用户裁决）**：平台「返回」（工具栏 / 悬浮导航）与移动端系统返回同一分工——**应用层先、平台兜底**。桌面顺序：壳覆层按 z 序收 → 应用内部返回（`AppMountHandle.back?(): boolean`，`true` = 应用已退一页 / 收一层应用内浮层，平台不再退面）→ 系统页二级页回父页（`sysParentRouteOf`，与页头返回按钮同一判据）→ 服务面回进入前的面 → 主屏。应用返回到自己根页面后（`back` 返回 `false` / 未实现）再返回才由平台退面，即「退到应用根页面后再退一次」= 回平台主页面。移动端对应 `context.ui.onBackPressed`（应用注册处理器 + `true` 消费契约，应用不消费的返回落到壳兜底）。平台只做「问一次 + 兜底」，不解释应用内部页面层级（B1–B6 均不命中）；新增可选成员不 bump `MOUNT_CONTRACT`。
- **应用卸载（2026-11-06 用户裁决，2026-11-07 补全闭环）**：只对 L3 业务应用开放（`isServiceKind` 拒绝）；随包内置应用同样可卸，**桌面端卸载 = 完全卸载**（2026-11-19 用户裁决）：删安装目录 + 按 `keepData` 处理数据，不写任何持久「已卸载」记录（文件系统即状态，不占主库）；重启不会自动恢复，`keepData=true` 只保留数据，重新安装应用包时由 fresh install 的 `restoreData` 恢复。随包资源目录在系统级安装（deb / AppImage / Program Files）下只读——删除失败即卸载失败（fail-visible，不静默记一笔或重启复活）；用户安装应用位于 `app_data/plugins`，卸载直接删目录。移动端仍用 `plugins/.uninstalled/<id>` 标记阻止重启后重解压（见下文），本次未同步。卸载默认删除应用数据，可勾选保留：保留 `plugin.db` 家族 + `plugin_storage` 行。**保留不等于自动恢复**：重装时**桌面壳层**若检测到该 id 的旧数据（宿主 `has_retained_data`），必须提示「是否恢复旧应用数据」，**默认不恢复**——不恢复 = 丢弃私有库 + KV，恢复才把两者带进新装（避免「卸载时没删」变成「重装静默继承」）。**安装 ↔ 卸载闭环**：fresh install 时注册表没有该 id 的运行时记录，磁盘同 id 残留目录（keep-data 残留 / 装载期重复裁决拒绝的休眠副本 / 卸载后重新安装）由安装侧按策略替换（`install_from_file_replacing_residue`），不得被「already installed」磁盘查重卡死。审批 / 授权记录始终撤销，不随数据恢复继承。移动端内置应用另写 `plugins/.uninstalled/<id>` 标记，阻止下次启动从 APK assets / dev 资源重新解压（**仅 release 生效**：debug 以构建产物为准，产物在就解压并加载，同时清掉残留标记——否则 dev 里卸载一次后重建产物也永远看不到该应用，2026-11-11 用户裁决）。**双端锁步（2026-11-07 移动端补齐）**：移动本地包入口先 `plugin_peek_app_package` 预读（id / `installed` / `hasRetainedData`），仅**新装且留有旧数据**时弹「是否恢复旧应用数据」（默认不恢复；取消 = 不安装），选择经 `plugin_install_from_file` 的 `restoreData` 落成 `InstallMode::FreshInstall { restore_data }`——不恢复 = 丢弃 `plugin.db` 家族并清主库 KV 行，恢复才带进新装；已装同 id 不询问（那是它自己的数据，不是旧数据）。移动远程安装拆成两相：`plugin_download_package` 只下载并返回同一预读结构（出站仍过 egress 闸门），壳层询问后再走安装命令（路径落在 `plugins/_download_tmp/` 时保留 `remote-download` 来源标记）；**远程安装 UI 入口尚未建**（命令面已闭环，无入口不假装有）。移动 fresh install 对**含 `plugin.json` 的同 id 目录仍 fail-visible 拒绝**（只有无 manifest 的 keep-data 残留可替换；移动端没有桌面那套「就地升级确认」分支，壳层升级走应用更新链路 `upgrade = true`）。
- **服务型应用不进多任务（双端同一口径，2026-10-23 用户裁决）**：装配角色 `basic-service` / `internal-business`（`isServiceKind`）的应用**不产多任务卡**——桌面 `openApp` / `syncFromRoute` 走 `enterServiceFace`（进全屏面但不入 `cards`），右键菜单隐藏「停用」；切换器与「全部关闭」只消费 `cards`，服务型应用天然不出现、不被误杀。移动 `ShellSwitcherScreen` 的运行中与最近使用两个来源都过滤。**2026-11-20 裁决**：主屏「服务」宫格撤除、服务从应用管理全量迁出，入口统一收敛到「服务管理」系统页（桌面 `SysServicesView` / 移动 `ShellServicesScreen`），点服务卡片进入对应运行入口；回主屏后按表面保活继续运行。关闭入口 = 服务管理页（桌面「停止服务」）/ 应用详情页（移动）的「停用」。
- **应用是独立构建的挂载包**：宿主经 `plugin_get_asset_dir` 拿到产物根目录，`useAppMount` 动态 import `<id>/index.js`，入口契约 `mountApp(root, env): Promise<AppMountHandle>`（`AppMountEnv`：`appId` / `invoke` / `appInvoke` / `appStorage*` / `locale` / `theme` / `initialRoute` / `onEvent`；`onEvent` 当前两事件：`'navigate'` 请求壳路由跳转、`'route'` 应用自报内部当前页）。**前端不拼产物路径**（resource 层级差一层就是 404 静默断裂，有锁）。
- **多任务卡片 = 真实实例（2026-10-30 用户裁决，替换 2026-10-20 的应用自绘预览面）**：多任务层打开时，宿主把每个运行中应用的**保活实例容器**搬进自己的卡片缩略区（桌面 `AppSurfaceTile` → `appSurfaceRegistry.attachPreview`；移动 `ShellSurfaceTile` → `surfaceAppRegistry.attachPreview`），按最近一次实测的整幅尺寸 `transform: scale()` 等比缩放：布局尺寸不变（终端不 resize、不重排）、滚动 / 输入 / 打开的弹层原样——**不是截图、不是 DOM 克隆、不是应用自绘**。卡片里的实例 `inert` + 不可交互，且不算前台（不通知 `setActive(true)` / 前台信号推 false）；普通收起把前台实例送回挂载槽（桌面）或屏栈卸载后回后台（移动），切到别的应用由挂载槽 / 运行屏接管，卡片卸载 `detachPreview` 回后台。**槽 ↔ 卡之间是缩放飞行（2026-12-13）**：前台实例在层入场时从挂载槽飞进自己的卡，收起 / 点卡切换时该回槽的实例从卡片飞回槽（`appSurfaceFlight`，只动 `transform`、布局尺寸不变；动效关闭时瞬时到位），层淡出期间卡片保持挂载到淡出结束——不再有「品牌占位卡 → 空底 → 真实页面」的闪现；目标应用首次装载时由原前台页先飞回槽顶位，新实例暂存就绪后同帧换位。**飞行与层的淡入淡出都逐帧写 `transform` / `opacity`，不挂 CSS 过渡 / 动画**：WebKitGTK 2.54 在合成器驱动的动画结束那一帧会把画面回放成动画第一帧（最小页实测 CSS transition 2/3、WAAPI 3/3、@keyframes 2/3 复现；逐帧写 0/3），机制见 `mount/appSurfaceFlight.ts` / `mount/layerFade.ts`，时长 / 曲线由 `mount/motion.ts` 读壳 token。三个边界：前台卡首帧即 `deferred`（`originKey` 在 sync watcher 里先于首帧设置，卡片不搬槽里的实例）；**飞行层里有停靠实例时不拆层**（拆层会把待接手实例连同层从文档摘掉）；**卡片不抢飞行中的实例**（`canPresent()` = 非 deferred 且不在飞行）。**代价与边界**：多任务层打开期间所有运行中应用都会重新渲染（短时成本）；应用 Teleport 到 body 的弹层不在缩放容器内（可能盖在卡片之上）。桌面卡片形状 = **顶部信息条 + 缩略区**，缩略区宽高比取**应用区整幅宽高比**（`appViewportAspect` 按实例实测，量不到才回默认 16:10；见 `RecentsCardMetrics`）。**卡片尺寸（2026-11-06 用户裁决，取代 2026-11-01「单卡不得比 2 张大」；2026-11-07 收口为「铺满优先」）**：高度优先 + 铺满带高——卡高 = 行高 × 0.94 夹进 `[300, 620]`（`RECENTS_CARD_MIN/MAX_HEIGHT`）；**卡宽** = 缩略区宽 + 描边（缩略区宽由卡高按应用区比例反解）。2026-11-07 撤除外框收缩系数（曾按 ×0.88 实现「宽度稍微减少」）：收缩后缩略区比例变成 `0.88 × aspect`，contain 必然上下留边（1 张卡实测 800/569 = 1.41），与「内容铺满」互斥，用户裁决保铺满。横向放不下（每行 3 张）时按列宽**等比**收窄（缩略区比例不变）。缩略区尺寸由 `recentsThumbSize` 解算后直接交给 `AppSurfaceTile`（不靠 DOM 量，首帧即准）。缩略区按 **contain 等比缩小到整幅可见**（`Math.min` + 居中，不裁切）——缩略区比例恒等于应用区比例，所以整页**正好铺满**、零留边；2026-11-04 用户裁决取代 2026-11-01「竖版 3:4 + cover 裁切」（竖卡配横版页面必然剩大片空白）。卡片圆角单独一档（桌面 `.ts-card` 10px / 移动 `--shell-radius-recents` 12px，不复用 `--radius-sheet` / `--shell-radius-lg`）。移动卡片为 3:4 竖版（运行中卡展示实例，最近使用但未运行 / 实例缺失回退图标 + 元信息；同为 contain 留边——竖版卡配横版应用页的比例差是「看得全」的代价）。应用自绘预览契约（`mountPreview` / `AppPreviewEnv` / `AppPreviewHandle` / `AppPreviewTile`）随本裁决**退役**，不得回接。
- **路由真源**：`src/shell/composables/useShellApps.ts` 的 `SURFACE_ROUTES` + `src/router/index.ts` 逐条路由（应用路由全部指向 `AppMountSlot`；未匹配落显性 not-found，不白屏）。新增桌面应用必须同步（docs/codemap.md §6 任务路由行）。
- **传输面租约两种作用域**（`net.transport`，service-leases）：普通应用跟**表面实例**（首次创建 acquire / `dispose` release，`plugin_surface_open/close`；切走 / 切回不反复 acquire / release——打开过一次且仍在运行的应用回主屏后继续持有租约）；服务端型应用（manifest `backgroundTransport: true`）跟**运行期**（启动成功 acquire、停用 / 启动失败 / Error 由内核 `release_all_for` 回收），界面开关在宿主命令层 no-op——服务端属性不随界面槽消失。声明必须与 `ws:server` / `network:http` 同声明（构建期 + 加载期双侧校验），且端点注册仍是预登记（注册本身不启动监听器）。spec：`.scratch/2026-10-22-app-scoped-service-leases/spec.md` §14。
- **热更新闭环**：默认 **内容指纹增量构建（热加载关闭）**——`tauri:dev` / `tauri android dev` 启动时按应用工程的前端 / 后端输入指纹与 `.wasmnest-build-cache.json` 比对，只重建有变化的应用 / 半面（`--fresh` 强制删旧产物 + 全量重建，`--reuse` 退回 mtime 陈旧补齐），启动后产物不再变动；显式 `--watch` 才起 watch 闭环（改 app 源码 → vite rebuild → 复制进资源目录 → 宿主 watcher `plugin:dev-reload` 重载前端）。别在宿主冷构建期间手工往 `src-tauri/` 拷产物，会触发重启风暴（机制见 `scripts/dev-run.js` 头注释）。
- **壳标题栏常驻**：所有 app 页面共用壳标题栏，应用只占其下区域（`appChromeLock` 钉住）。

## 3. 退役面纪律（fail-visible 与防回接）

- 已退役的宿主面（如 `host-session` / `host-terminal` 词汇、旧贡献面 `registerSidebarPanel`、旧 UI 路由 / 按钮）**连同权限位整体退役**，不得回接；回接由锁与 Rust 测试双重拦截（如 `capability_crates_no_product_ids.rs`、移动 `retiredHostUIRetirementLocks`）。
- 退役路径上的异常必须**显性**：旧插件调用退役扩展点 → 桩函数当场点名报错（如移动 `src/plugin/context.ts` 的四点抛错桩），不得 undefined 崩溃或静默忽略。
- 调试点名与「墓碑」注释是团队惯例：注释里保留的退役说明是**设计资产**，不要顺手删除。

## 4. 双端差异与锁步（勿把桌面结论套到移动端）

- **单形态运行时（单一 crate · 一份壳）**：机制内核 = 能力仓 `../wasmnest-lib/wasmnest-wasm-core`（**无 common/bare 形态之分**）。桌面开 `desktop-assembly` 装配面；移动 `default-features = false` 拿统一机制 + 运行时壳。**WIT 绑定、端事实与端 SDK 依赖全部在各端宿主**（`src-tauri/src/plugin/**`）：宿主各域实现经统一注册汇入 Linker，`AbiPolicy` 由宿主装配时注入（桌面要求组件形态 `abi-form`，移动不约束）。
- **双端契约各自演进（compose 组合，不做 union）**：核心 WIT + 能力域分片可被任意端组合；端独有功能的声明与实现都住端宿主（桌面端 / 移动端各一目录的 `wit-src/cap-*.wit`，ADR 0061 一域一文件）。**移动不跟演**桌面部分 ABI 破坏性变更；但**跨端协议（HTTP / WS / QR / 认证）改动必须两端同步部署**（§6）。
- **入站服务器端口（2026-12-09：桌面双端口 / 移动无入站面）**：桌面把入站面拆成**两个独立实例、两个端口**——HTTP 面 `network.port`、WS 面 `network.ws_port`（`config.properties` 同名键；各自绑定 / 各自优雅停机，任一面起不来回滚另一面，端口冲突按各自槽位回写）。移动是**客户端形态，没有入站服务器**：`HostFactsPort::inbound_server_port` 与 `inbound_ws_port` 都显式返回 Err，不静默复用任何端口。插件经 `host-config` 取**运行态**端口：`network.port` 与 `network.ws-port`——**桌面拼 WS 地址必须用 `network.ws-port`，不得假设与 HTTP 同端口**；移动端 `HostFactsPort::inbound_ws_port` 缺省实现显式返回 Err（没有入站 WS 面），不静默复用 HTTP 端口。内网穿透 `kind=http` 的 loopback 入口仍是**单入口双面**（一个逻辑端口同时承载 HTTP 与 WS），隧道内客户端按该入口拼接。
- **WASI 面是共享机制**：双端默认全开，开 / 关走运行期配置，不要把它当形态差异轴。
- **双端单产物（file-transfer / news）**：移动宿主为共享产物实际引用到的桌面专属 interface 提供 **fail-visible 桩**（`desktop-compat`，`Err("unsupported on mobile: …")`）——桩只为 import 闭合，**不是「移动端实现桌面能力」**；真实调用 = 平台探测失效，错误当场点名。桩成员按产物逐个登记（file-transfer：`api-call` / `platform-desktop`；news：`clipboard` / `timer`），真源在桌面 `plugin-face.wit` 的 binding-only `world desktop-compat`。
- **共享模块形态不同**：桌面挂载包**自带全部依赖**（无 externals；宿主锁禁止 `__WASMNEST_SHARED__`）；移动共享 vue / vue-i18n / pinia 于宿主全局 `__WASMNEST_SHARED__`（经 SDK 代理访问，插件不直接操作全局）。
- wasmtime 双端同版本（docs/commands.md §1）；升级先做双端影响评估。

## 5. 权限与安全闸门总览（宿主侧的唯一入口）

> 权限的**声明面**（plugin.json / 权限词汇真源 / egress 三层判定细节）在 docs/contracts.md §4；此处是机制总览与闸门清单。

- **权限**：无默认授予；生效权限 = manifest 声明 ∩ 用户批准（移动审批 = 内容 **SHA-256 钉扎**，批准后目录被替换 → 批准自动撤销，必须重新人工审批）；词汇真源 = 本端 SDK `permission.rs`。
- **egress（出站）**：三层判定（目标白名单 → 声明 `preauthUrls` → 记忆）+ 未命中一次授权弹窗；无 app_handle 的无头 / 测试上下文 **fail-closed**（收紧为「判定失败」而非放行）。
- **文件系统**：三层授权链（预授权目录 → 已授权前缀 → 弹窗授权，「记住」按目录落账）；`fs:pick` 与 `fs:read/write` 分域。
- **能力层（Tauri ACL）与 CSP**：引擎级封禁前端直连（docs/frontend.md §1），ACL 未写即运行期拒。
- **错误信封（ADR 0030）**：跨进程失败一律 `{ code, request_id, params? }`；`code` 即前端 i18n key，技术细节（错误原文 / 堆栈）不出产生方、只进宿主日志。

### 5.1 应用调用桥与全局入口（Nest M1 通用机制，2026-11-12）

> 系统级个人助手 Nest（`com.wasmnest.assistant`，应用仓 `servers/assistant`）所需的两个**通用机制**。宿主只做机制，不写任何 AI 语义（B1–B6 逐条过审，见 §1.1）。

- **应用调用桥 `AppControlAPI`（`apps:control` 门控）**：宿主向持有权限的应用注入 `{ list, invoke, open }` 三方法桥，插件前端经它调度其他应用。
  - `list()`：合并 `plugin_list_loaded` 与各应用 manifest 的 `contributes.assistantTools`，返回应用描述符（id / name / version / kind / state / 声明工具）；不含任何 AI 字段。
  - `invoke(appId, command, args)`：宿主侧依次做——调用方权限二次校验（运行期权限可收回，不依赖注入快照）→ 目标运行态检查（未运行抛 `app.not_running`）→ **白名单**（目标 manifest 必须声明该 command 对应的工具，未声明抛 `tool.not_declared`，**不**回退任意命令）→ 基础 schema 校验（type / required / additionalProperties / 枚举；目标命令仍自行完整校验）→ 经 loader 会话 `plugin_invoke` 调目标 → 审计（caller / target / command / risk / decision 进宿主 tracing，**不**记参数与结果原文）。
  - `open(appId)`：复用壳的 `openApp`；激活失败抛 `app.open_failed`（fail-visible，不假装成功）。
  - 移动端桥走前端 `plugin_invoke`（`#[plugin_api]` 不可用），目标必须是运行中的应用——双端同构成立。
  - 注入点：桌面 `AppMountEnv.apps?`（可选字段，不 bump `MOUNT_CONTRACT`）；移动 `PluginContext.apps?`。未声明权限 = 不注入，应用必须显性提示。
- **全局入口（`ui:globalEntry` 门控）**：应用在 `contributes.globalEntries` 声明入口（id / title / icon / order），壳渲染到工具栏 / 状态栏（桌面）与胶囊菜单（移动）；点击经 `openApp` 打开应用。隐藏条件：未安装 / 已停用 / 激活失败（state=error）/ 未声明 / 未持权。入口不产生多任务卡（internal-business 服务型口径）。
- **安全边界（诚实说明）**：`apps:control` 是强权限，M1 信任模型 = 第一方随包应用 + 用户批准；确认 UI 在助手侧（风险四档：read 自动 / ui 可见 / write 批准 / danger 二次），宿主侧只做白名单与审计。M2 如需宿主强制危险确认，再加通用确认弹层（不引入 AI 语义）。目标应用的权限仍按其自身执行，桥不代裁、不代授。

## 6. 跨端协议

- HTTP / WS / QR / 认证 / 文件传输协议的改动**必须两端同步部署**，遵循「老端忽略未知字段」的增量原则，禁止破坏性替换。
- 真实互连门禁在 `../wasmnest-test/cross-end-tests`（同进程 path 依赖两端 `src-tauri`，零 mock）——改传输 / 认证 / 配对面必去跑。
- wasmtime 升级必须两端同步（ADR 0019，docs/commands.md §1）。

## 7. 数据库

- 主库 schema 单一事实源在能力仓 `../wasmnest-lib/wasmnest-wasm-core`（`db.rs` + `db/schema.sql`）；迁移**必须幂等**；禁止手改生产库；改 schema 必须补幂等测试。
- 插件存储隔离：插件 KV 走 `plugin_storage` 表（属主分区 / 前缀纵深 / 护栏）；系统空间 `__system__` 只用于宿主机制（如审批记录），不占插件命名空间。

### 7.1 认证记录真源与 BedCode 残留双写（2026-10-28 核实）

- **单中心注册表（ADR 0031）**：`com.wasmnest.auth-center` 在 boot 激活时自注册为唯一认证中心，其他插件的注册请求被拒（`already registered by ...`）。宿主 `/api/auth/*` 七端点与连接裁决（`auth-policy`）都归它；认证记录真源 = **auth-center 私有库**（`auth_pairings` / `auth_biometric_keys` / `auth_connection_history`），撤销走 `auth-center.trust.revoke`。
- **已知残留**：BedCode（`com.wasmnest.bedcode`）仍自带整套认证实现（应用仓 `apps/bedcode/desktop/rust/src/{auth_records,auth_http}`）——`activate` 里仍给自己私有库建 `auth_pairings` 等表，旧互调 api 仍提供 biometric / jwt 签发验签。产品面已切到 auth-center（HTTP 路由只由 auth-center 登记；`session.trust.*` 命令经 `auth_center_client` 互调中心），**但这份残留仍写第二份私有库**：两侧数据不合并、互不可见。
- **改动判据**：碰 trust / 配对 / 生物认证前先确认落在哪一侧（产品面 = auth-center 私有库；BedCode 残留 = 其旧互调 api + 自己的库）。合并两侧数据面 / 退役 BedCode 残留属产品裁决（未排期），退役时按 §3 退役面纪律 fail-visible 处理，不得静默让一侧查不到就返回空。

## 8. 运行监控（host-metrics）

- **机制**：能力仓 WIT `host-metrics` 只暴露一个只读原语 `snapshot: func() -> result<string, string>`（JSON 字符串），world core 的 import 数 8 → 9。快照内容 = 内核 `MetricsRegistry::snapshot()`：每插件 Store 线性内存当前 / 峰值、导出调用次数 / 在飞 / 耗时直方图、燃料、生命周期计数与最近时间、trap 原因分布、grow 被拒、激活耗时、授权决策、总线背压、配额上限；另含注册制系统段（当前 `task`）。
- **不是业务**：指标是宿主机制对自身运行时的观测（B1–B6 均不命中）；宿主只做原子记账与快照拼装，不解释「监控应用要展示什么」。
- **权限**：单一 `metrics:read`（`PERMISSION_METRICS_READ`），一个授权位可读**所有已加载插件**的聚合指标——这是监控用途的必要面，也意味着可据此推断其他应用活跃度（侧信道），权限描述已写明。门禁落点 = 内核 `core_binding.rs` 的 `host-metrics` Host impl 首行 `check_permission`；未声明 / 未批准即 `Err`。monitor 是随包应用（`PluginSource::Wasm`），宿主审批门对非 `UserInstalled` 来源跳过 ⇒ 该权限由 manifest 自动授予，没有用户可见审批窗；若产品要求随包应用也弹同意，需新增授权形态。
- **装配**：快照源由装配面注入 `WasmHostContext::set_metrics_snapshot_source(runtime.monitor())`（桌面 `manager/host.rs`、移动 `plugin/manager.rs`）。未装配（无头 / 测试上下文）返回 `Err`，**不返回 `{}`**——否则监控应用会把断链显示成「没有插件」。
- **卸载语义**：卸载插件时同步 `MetricsRegistry::remove(plugin_id)`，快照与已加载插件集合保持一致；停机重载 / 重装不清空（累计计数延续）。
- **应用**：`wasmnest-apps/servers/monitor`（id `com.wasmnest.monitor`）是 **L2 系统服务**（`type: internal-business`），随包分发、不可卸载、默认自启（用户可关）；桌面路由 `/monitor`，移动 `ui.registerSurface`。前端 1s 轮询 `monitor.snapshot`，指标快照覆盖**所有** wasm 应用（目标应用不能拒绝）；`plugin_meta` 段附带 name / kind 供移动端做服务 / 应用分类。自定义监控面板由其他应用在 `contributes.monitorPanels` 注册、宿主中介装载。`task` 段按端裁剪。
- **诚实边界**：`quota.*` 是配额**上限**不是实时占用（wasmtime 不暴露每 Store 的 memories / tables 实时数量）；当前运行态不在快照里，桌面经既有 `plugin_list_loaded` 合并，不为监控新增宿主业务状态。
- **fail-visible**：指标命令失败 / 未授权 / 快照源缺失时监控页显示明确错误与重试，保留旧数据时标记「已过期」，不使用空表冒充正常。
- 规格与决策记录：`.scratch/2026-10-21-monitor-app/spec.md`。