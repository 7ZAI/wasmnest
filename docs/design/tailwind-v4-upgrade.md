# Tailwind CSS 3 → 4 升级 Spec

> **目的**：把平台仓（双端宿主 + 端内 SDK）与应用仓（11 个使用 Tailwind 的桌面应用）的 Tailwind CSS 从 3.4.x 升到 4.3.x，消除 v3 进入 LTS 后的维护风险，并拿到 v4 的构建性能收益。
>
> **性质**：跨仓提案（平台仓为主体，应用仓联动，SDK 需发版）。本文定义升级策略、行为兼容口径、执行顺序与验收矩阵，不替代实施时的代码核对。
>
> **依据（2026-12-12）**：平台仓与应用仓的代码盘点；Tailwind 3.4.19 与 4.3.5 同输入编译对照；Tailwind 官方升级指南 / 兼容性页面；Ubuntu 22.04 `jammy-updates` 的 WebKitGTK 版本；Tauri WebView 版本说明。
>
> **范围**：平台仓 5 个 Tailwind 安装点、4 套配置、5 个 PostCSS 配置、4 个全局 CSS 入口；应用仓 11 个桌面应用；两端 dev-shell；SDK 发布面。移动应用不自带 Tailwind，由移动宿主统一编译，不单独升级。
>
> **状态**：草案（待评审）。评审通过后再按项目 `docs/public/issues.md` §6 建 GitHub Issue（不自动创建）。

---

## 0. 一句话总结

**升级有必要，但不紧急。** 目标版本 `tailwindcss@4.3.5`；保留现有 JS 配置并用 `@config` 加载，首次不转 CSS-first；用「spike → 平台仓 → 应用仓 → SDK 发版 + 实机回归」四阶段推进；先修 `border` 默认色、`text-*` 行高、`outline-none`、裸 `ring`、移动端 `hover` 五类行为差异，再谈构建性能收益。

---

## 1. Problem Statement（问题陈述）

### 1.1 现状

- 平台仓 5 个 Tailwind 安装点（桌面宿主、桌面 dev-shell、移动宿主、移动 dev-shell、移动 SDK），4 套 `tailwind.config.js`、5 个 PostCSS 配置、4 个带 `@tailwind` 指令的全局 CSS。
- 应用仓 11 个桌面应用各自安装 Tailwind 3.4.x 并独立编译；11 套配置全部通过 `hostTailwindTheme()` 共享宿主主题快照，另有 4 个锁文件钉住「宿主 ↔ 应用 ↔ dev-shell」的视觉同源。
- 移动应用不自带 Tailwind，由移动宿主统一编译（宿主 content 扫描应用仓的移动应用源码）。
- 当前安装版本为 **3.4.19**；npm 上 v3 已被标记为 `v3-lts`，最新主线为 **4.3.5**。
- SDK 0.0.4 已发布，dev-shell 会随 npm 包发给插件作者；Tailwind 版本是插件开发体验的一部分。

### 1.2 为什么现在考虑

- v3 进入 LTS：只修缺陷，不再有新特性；v4 是当前主线，未来插件、模板、工具默认按 v4 写。
- 项目处于研发起步期、无真实用户、无对外 ABI 兼容义务：现在做破坏性变更的成本最低；拖到有用户后再升，成本更高。
- 11 个应用 + 双端宿主的全量构建频繁，v4 的 Oxide 引擎有实际构建性能收益。
- 项目现有 CSS 已大量使用 `color-mix()`（702 处），浏览器基线本来就不低；v4 的基线不是新增的硬门槛。

### 1.3 不升级的代价

- 双仓 16 个构建单元长期停在 v3，配置与主题快照继续双份维护；未来升级窗口更贵。
- 插件作者用 v4 工具链、宿主仍用 v3 时，示例、模板与生态文档会出现版本分叉。
- 构建性能停留在 v3 水平；11 个应用的全量构建时间无法随主线优化。

---

## 2. Solution（解决方案）

### 2.1 目标

- 平台仓与应用仓统一升级到 `tailwindcss@4.3.5`（及配套 `@tailwindcss/postcss@4.3.5`）。
- 升级后双端宿主、11 个桌面应用、两端 dev-shell 的**现有视觉与交互保持不变**（除明确记录的兼容修正）。
- 保留现有 JS 配置与主题共享机制，最小化跨仓改造。
- SDK 发布 `sdk-v0.0.5`，给插件作者明确的迁移说明。
- 用现有锁 + 双端构建 + 实机视觉完成验收，不新增测试缝隙。

### 2.2 非目标

- 不首次迁移到 CSS-first `@theme` 配置。
- 不替换为 `@tailwindcss/vite` 插件（Vite 8 兼容，但会扩大改动面；作为后续独立性能优化评估）。
- 不采用 v4 新特性（容器查询、3D 变换、`@starting-style` 等）。
- 不做视觉重设计、主题调整或其他前端依赖升级。

### 2.3 版本决策

| 项 | 决策 |
| --- | --- |
| 目标版本 | `tailwindcss@^4.3.5`、`@tailwindcss/postcss@^4.3.5` |
| 回滚版本 | `3.4.19`（当前 lock 版本，npm `v3-lts`） |
| Node 基线 | 现有 CI 为 Node 22，满足 v4 的 Node 20+ 要求 |
| Vite 基线 | 现有 Vite 8；`@tailwindcss/vite@4.3.5` 的 peer 已声明支持 `^8`，但首次仍走 PostCSS |
| 浏览器基线 | Safari 16.4+ / Chrome 111+ / Firefox 128+；发布面为 Windows / Linux / Android |

### 2.4 迁移策略

**保留 JS 配置 + `@config` 渐进迁移。** 已实测 4.3.5 的兼容层支持：

- `darkMode: 'class'`；
- 项目根之外的外部 content（绝对路径与相对路径）；
- `node_modules` 内的 SDK 源码 content（桌面应用吃发布物时的关键路径）。

因此 4 套宿主 / dev-shell 配置与 11 套应用配置可以基本原样保留；改动集中在 PostCSS 插件、CSS 入口的导入方式、行为兼容修正与 SDK 发版。CSS-first 重构留作后续独立任务。

---

## 3. User Stories

1. 作为平台维护者，我希望双端宿主与 SDK 使用同一个 Tailwind 主版本，以便不再为两套版本差异维护两套构建说明。
2. 作为平台维护者，我希望升级后 4 个视觉同源锁仍然通过，以便「宿主 ↔ 应用 ↔ dev-shell」不会悄悄漂移。
3. 作为桌面用户，我希望升级后主屏、应用详情、弹窗、表单和列表的边框、字号、行距、圆角、阴影与升级前一致，以便升级不影响日常使用。
4. 作为桌面用户，我希望按钮、输入框、下拉框和右键菜单的键盘焦点环仍然清晰可见，以便键盘操作不退化。
5. 作为移动用户，我希望底部导航、抽屉、快捷操作和表单的触摸反馈仍然明确，以便不依赖鼠标悬停也能感知可点击状态。
6. 作为移动用户，我希望升级后的界面在 Android 系统 WebView 上不出现样式缺失或布局错乱，以便老设备也能正常使用。
7. 作为应用开发者，我希望 11 个桌面应用仍然通过同一份宿主主题快照生成工具类，以便新增应用时不需要重新定义颜色、字号、圆角和阴影。
8. 作为应用开发者，我希望升级只改构建配置和少量类名，不需要重写页面结构，以便升级 diff 可审查、可回滚。
9. 作为应用开发者，我希望移动应用继续由移动宿主统一编译 Tailwind，以便移动应用不必各自安装和配置 Tailwind。
10. 作为插件作者，我希望 dev-shell 的 Tailwind 版本与宿主一致，以便本地预览与真机观感一致。
11. 作为插件作者，我希望 SDK 发版说明明确写出 Tailwind 升级带来的配置变化，以便我按步骤迁移自己的应用工程。
12. 作为插件作者，我希望插件模板与 README 在发版时同步更新，以便新插件从第一天就用对版本。
13. 作为 CI 维护者，我希望升级后双端 `build`、`test:run`、`plugins:build` 和锁检查仍然全部通过，以便 PR 门禁不因升级失效。
14. 作为 CI 维护者，我希望锁文件只在必要时更新，并且不删锁、不缩窄 glob、不掏空断言，以便锁继续证明真实约束。
15. 作为发布负责人，我希望平台 SDK 先发版、应用仓再升级、最后重钉 release-manifest，以便跨仓顺序符合项目的四阶段发布规范。
16. 作为发布负责人，我希望每个阶段都能独立回滚，以便升级出问题时不需要整仓回退。
17. 作为发布负责人，我希望 SDK 的回滚以新版本发布，而不是覆盖已发布版本，以便 npm / crates.io 的不可变版本规则不被破坏。
18. 作为主题维护者，我希望 `border` 的默认颜色、`text-*` 的默认行高在升级后被显式钉住，以便主题切换和 `--ui-scale` 缩放不会产生新的视觉偏差。
19. 作为主题维护者，我希望 `ring`、`outline`、`shadow` 的默认值变化被逐项记录，以便未来新增组件时知道哪些默认值已经偏离 v3。
20. 作为可访问性关注者，我希望 `outline-none` 的替换保留 forced-colors 模式下的可见焦点，以便高对比度用户不丢失焦点指示。
21. 作为性能关注者，我希望升级前后记录全量构建耗时与 CSS 产物体积，以便用数据判断 v4 的收益，而不是凭感觉。
22. 作为新贡献者，我希望文档里只有一套 Tailwind 版本与配置约定，以便不需要先判断「这个仓用 v3 还是 v4」。
23. 作为新贡献者，我希望 spec 明确写出哪些行为差异需要修、哪些不需要修，以便实施时不做无谓的全仓替换。
24. 作为未来维护者，我希望这次升级不引入 CSS-first 配置重构的额外变量，以便升级与重构可以分开评审、分开回滚。
25. 作为未来维护者，我希望升级完成后留下「触发条件 + 回滚点 + 未验证项」的记录，以便下一次 Tailwind 大版本升级有可复用的路径。

---

## 4. Implementation Decisions

### D1. 目标版本与依赖范围

- 平台仓 5 个安装点、应用仓 11 个桌面应用统一升到 `tailwindcss@^4.3.5`，新增 `@tailwindcss/postcss@^4.3.5`。
- 回滚基线固定为 `3.4.19`；升级前记录各端 lock 的解析版本。
- 不在 dev 分支提前 bump 包的发布版本；SDK 版本只在发版时按 `docs/public/versioning.md` 处理。

### D2. 迁移方式：`@config` 而非 CSS-first

- 所有现有 `tailwind.config.js` 保留；CSS 入口用 `@import "tailwindcss"` + `@config` 加载。
- 理由：4 + 11 套配置、`hostTailwindTheme()` 快照、4 个锁都依赖 JS 配置对象；CSS-first 会把这些机制全部重做，超出本次升级范围。
- 取舍：短期内保留两份配置语法（JS config + CSS 入口），但换来最小 diff 与可回滚性；CSS-first 作为后续独立任务。

### D3. PostCSS 方案

- 5 个 PostCSS 配置把 `tailwindcss` 插件替换为 `@tailwindcss/postcss`。
- 移除 `autoprefixer`（v4 内置 Lightning CSS 处理前缀）；如项目还有其他 PostCSS 插件，保留并确认顺序。
- 首次不引入 `@tailwindcss/vite`：它需要改 16 个 Vite 配置，且与 PostCSS 配置并存会产生两条处理链；作为后续性能优化单独评估。

### D4. 配置与主题共享

- 4 套宿主 / dev-shell 配置的 `theme.extend` 保持不变；11 套应用配置继续通过 `hostTailwindTheme()` 取宿主主题快照。
- 主题深比对锁的期望值不改；如果 `@config` 下 v4 对 `fontSize` 的默认行高处理影响了生成结果，应在锁中显式钉住「字号 + 行高」而不是放宽比对。
- 不在本次升级中合并两端的主题定义；双端主题仍是各自真源。

### D5. content 扫描范围

- 保持现状：桌面宿主扫宿主源码 + SDK 组件；移动宿主扫宿主源码 + SDK 组件 + 应用仓的移动应用源码；dev-shell 扫自身源码 + SDK 组件 + 动态注入的被调试应用；桌面应用扫自身源码 + `node_modules` 内的 SDK 源码。
- 依据：4.3.5 的 `@config` 兼容层已实测支持外部绝对路径、相对路径与 `node_modules` 显式路径；移动宿主与 dev-shell 现有实现使用 `resolve` 后的绝对路径，可直接沿用。
- 如果后续转 CSS-first，再用 `@source` 表达同一范围；本次不改。

### D6. 行为兼容修正（按影响排序）

1. **`border` 默认色**：v4 的 preflight 不再给 `*` 设置 gray-200，裸 `border` 会继承 `currentColor`。在全局 base 层恢复默认边框色；spike 以 v3 现状（`#e5e7eb`）为基线，若产品选择改用 `--border` token，作为独立视觉变更评审。
2. **`text-*` 行高**：v4 会保留默认相对行高（`text-xs` ≈ 1.333），而 v3 下项目只设字号、行高继承（桌面 `:root` 为 1.5）。为每个自定义字号显式设置 `--text-*--line-height`：桌面 1.5，移动端按现状（spike 确认 normal 或既有继承值）。
3. **`outline-none` → `outline-hidden`**：保留 forced-colors 下的可见焦点回退；全仓约 60 处，机械替换。
4. **裸 `ring` 补色**：v4 默认 1px + `currentColor`（v3 为 3px + blue-500/50）；约 29 处无颜色 `ring` / `ring-2`，逐项补现有 token 色，不设全局隐式默认。
5. **移动端 `hover:`**：v4 默认包在 `@media (hover: hover)` 内，触摸设备不触发；约 27 处移动端 hover 逐项改为 `active` / `focus-visible`。如果产品明确要求保留旧粘滞行为，才用 `@custom-variant` 恢复（不推荐）。
6. **`flex-shrink-*` → `shrink-*`**：4.3.5 仍兼容（实测），但属 deprecated；约 267 处，建议同批机械替换。
7. **`shadow-sm`**：2 处目验；v4 的 `shadow-sm` 相当于 v3 的 `shadow`，略大。
8. **`!` 前缀与 `theme()`**：4.3.5 仍支持（实测），本次不强制替换；新代码使用后缀 `!` 与 CSS 变量。

### D7. 类名清理策略

- 使用「按 class token 精确匹配」的脚本或 codemod，不用全仓 `sed` 直接替换字符串，避免误改模板文本、日志文案和测试快照。
- 每个端一个提交：平台仓、应用仓分开；每类替换（outline / ring / flex-shrink）单独可审查。
- 替换后跑对应端的 build / test / 锁；视觉类改动以实机目验为准。

### D8. SDK 发版与插件作者

- 发布 `sdk-v0.0.5`（0.x 阶段，按破例变更处理）：双端 npm 包 + 三个 Rust crate 按现有 `sdk-publish` 流程。
- dev-shell 的 Tailwind 依赖、PostCSS 配置、CSS 入口同步升级；插件模板、README、CHANGELOG 写明「Tailwind 3 → 4」的迁移步骤与回滚方式。
- 插件作者如果自建应用工程并自编译 Tailwind，需要按同一份说明升级；如果只用宿主统一编译（移动端），无需单独安装 Tailwind。

### D9. 跨仓顺序与 release-manifest

- 顺序：平台仓完成并发布 `sdk-v0.0.5` → 应用仓 11 个桌面应用升级并依赖新 SDK → 平台仓重钉 `release-manifest.json` 的 apps tag → 产品发布。
- 符合 `docs/release-spec.md` 的四阶段顺序（lib 无变化，从平台 SDK/API 阶段开始）。
- 如果应用仓需要先本地验证，可用 workspace / file 依赖临时联调，但提交时按发布 tag 钉住。

### D10. 锁策略

- 4 个锁文件：两端 `visualParity`、应用仓 `style-layering`、桌面 `tailwindContentCoverage`。
- `@config` 方案下 content 与 theme 对象不变，锁预计直接通过；若失败，先判断是「升级导致的真实漂移」还是「锁的期望过时」，只更新后者。
- 禁止删锁、缩窄 glob、掏空断言；锁清单过期在同一提交内更新。
- 不新增测试缝隙；如果现有锁覆盖不到某类行为（例如 border 默认色、行高），优先扩展现有锁的断言，而不是新建测试文件。

### D11. 文档与版本说明

- 更新前端规范中的 Tailwind 版本与迁移约定；更新 SDK README / 插件模板 / CHANGELOG。
- 在系统要求或发布说明中记录浏览器基线：Windows WebView2（自动更新）、Linux WebKitGTK ≥ 2.40、Android WebView ≥ 111。
- 在 `docs/codemap.md` 的锁说明变化时同步更新（如果锁的断言范围变化）。

### D12. 回滚与灰度

- 阶段 1（平台仓）与阶段 2（应用仓）各自独立提交、独立可 revert；升级前保留可回滚的 tag / commit。
- SDK 已发布版本不可覆盖；回滚以发新版本实现（例如 `sdk-v0.0.6`）。
- 应用仓与平台仓必须在同一发布窗口内匹配版本；不允许「平台已升、应用仍按旧 SDK」的长期混合状态。

### D13. 浏览器基线

- Tailwind 4 依赖 `@property` 与 `color-mix()`，目标 Safari 16.4+ / Chrome 111+ / Firefox 128+；不为旧浏览器提供 polyfill 或降级构建。
- Linux：Ubuntu 22.04 `jammy-updates` 的 WebKitGTK 已到 2.50.4，满足；更老的未更新系统在发布说明中标注不支持。
- Android：系统 WebView 可更新；目标机型需实测 WebView ≥ 111。低于基线的设备在发布说明中显式标注，不静默降级。
- Windows：WebView2 自动更新，满足。

### D14. 版本与发布纪律

- 遵循 `docs/public/versioning.md`：只有发布时 bump，dev 日常不改版本。
- SDK 发版时同步 bump 双端 `package.json` 与三个 `Cargo.toml` 的版本；发布前跑 `sdk-publish` 的 dry-run。
- 产品发布前跑 `check:manifest` / WIT 锁（如涉及），确保 release-manifest 与 SDK / apps tag 一致。

### D15. 失败可见

- 如果目标环境不满足浏览器基线，问题必须在发布说明、安装要求或启动日志中显式可见，不允许「样式悄悄缺失」。
- 启动日志记录 WebView / WebKitGTK 版本（仅日志，不新增 UI 门禁），便于用户反馈时定位。
- 升级过程中发现无法在本次范围修复的视觉差异，记录到 issue 并在验收报告中点名，不带病宣称完成。

---

## 5. Testing Decisions

### 5.1 什么算好测试

- 只测外部行为与契约：配置对象是否同源、编译产物是否包含预期规则、构建是否通过、实机观感是否与升级前一致。
- 不测 Tailwind 内部实现，不写「v4 应该生成某个内部变量」这类脆弱断言。
- 优先复用现有锁与命令；新增断言只在现有锁确实覆盖不到时添加，且加在现有锁内。

### 5.2 Seams（测试缝隙）

**复用现有 4 个锁，不新增 seam：**

| Seam | 覆盖 | 升级后的期望 |
| --- | --- | --- |
| 两端 `visualParity` | dev-shell ↔ 宿主主题 / token 同源 | 通过；若 CSS 入口首行改动被比对，更新锁的期望 |
| 应用仓 `style-layering` | 应用主题 ↔ 宿主主题快照 | 通过；`HOST_TAILWIND_THEME` 不变 |
| 桌面 `tailwindContentCoverage` | 宿主 content 不残留应用路径 | 通过；content 范围不变 |

**构建与命令 seam：**

- 双端 `build`、`test:run`；
- 桌面 `plugins:build`（11 个应用全量）；
- 移动 `plugins:build`；
- SDK `package-sdks` / `sdk-publish` dry-run；
- 根 `check:wit` / `check:manifest`（如发布流程涉及）。

**实机视觉 seam：**

- 宿主 + 11 个应用 + 两端 dev-shell；
- Windows（WebView2）、Linux（WebKitGTK）、Android（系统 WebView）；
- 重点表面：主屏、应用详情、弹窗 / 抽屉、表单、列表、终端、新闻卡片、底部导航、右键菜单。

### 5.3 验收矩阵

| 阶段 | 必须通过 |
| --- | --- |
| Spike | 桌面宿主 + news + 移动宿主的 build；border / 行高 / hover / ring / outline 修复方案可目验；构建耗时与 CSS 体积有记录 |
| 平台仓 | 双端 `build` / `test:run`；4 个锁；桌面 + 移动 `plugins:build`（依赖本仓 SDK 的部分） |
| 应用仓 | 11 个应用 `plugins:build`；`style-layering` 锁；与平台仓同版本联调 |
| SDK | `sdk-publish` dry-run 通过；npm pack 内容断言通过；模板 / README / CHANGELOG 更新 |
| 产品回归 | 双端实机视觉矩阵通过；浏览器基线记录；回滚演练通过 |

### 5.4 性能与兼容性测量

- 记录升级前后：11 个应用全量 `plugins:build` 耗时、宿主 CSS 产物大小、典型应用 `index.js` 大小（含内联 CSS）。
- 不设硬性性能阈值；收益数据写入验收报告，作为后续是否采用 `@tailwindcss/vite` 的依据。
- 记录目标 Android 机型的 WebView 版本、目标 Linux 发行版的 WebKitGTK 版本；不满足基线的环境写入发布说明。

### 5.5 回滚演练

- 阶段 1 / 阶段 2 各做一次 revert 演练：revert 后 build / test / 锁恢复通过。
- SDK 回滚演练：不发覆盖版本，按「发新 patch 版本」流程走一遍 dry-run。
- 应用仓与平台仓的版本匹配检查：确认 release-manifest 重钉前后一致。

---

## 6. Out of Scope

- 迁移到 CSS-first `@theme` 配置。
- 替换为 `@tailwindcss/vite` 插件。
- 采用 v4 新特性（容器查询、3D 变换、`@starting-style`、`text-wrap: balance` 等）。
- 视觉重设计、主题调整、配色 / 字号 / 圆角 / 阴影的主动变更。
- 其他前端依赖升级（Vite、Vue、vue-tsc、stylelint 等）。
- macOS / iOS（当前未纳入发布验证）。
- 旧浏览器 polyfill 或降级构建。
- 第三方插件作者的自动化 codemod / 迁移工具。
- 未使用 Tailwind 的工程（website、lib、test 仓、应用仓中未使用 Tailwind 的工程）。

---

## 7. Further Notes

### 7.1 盘点数据（2026-12-12）

- 平台仓：5 个 `tailwindcss` 安装点、4 套配置、5 个 PostCSS 配置、4 个带 `@tailwind` 指令的全局 CSS。
- 应用仓：11 个使用 Tailwind 的桌面应用（apps 5 + servers 6），11 套配置全部通过 `hostTailwindTheme()` 共享宿主主题；11 个 PostCSS 配置。
- 移动应用：不自带 Tailwind，由移动宿主统一编译；移动宿主 content 扫描应用仓的移动应用源码。
- 锁：两端 `visualParity`、应用仓 `style-layering`、桌面 `tailwindContentCoverage`，共 4 个文件。
- SDK：0.0.4 已发布；dev-shell 随 npm 包分发。
- 未使用 Tailwind：website、lib、test 仓。

### 7.2 代码面数据（升级时要处理的量级）

| 项 | 数量 | 处理方式 |
| --- | --- | --- |
| 裸 `border`（无颜色） | 约 315 处 | 全局 base 兜底，或逐类补色 |
| `outline-none` | 60 处 | 机械替换为 `outline-hidden` |
| 裸 `ring` / `ring-2`（无颜色） | 29 处 | 补现有 token 色 |
| 移动端 `hover:` | 27 处 | 改 `active` / `focus-visible` |
| `flex-shrink-*` | 267 处 | 机械替换为 `shrink-*`（可选但建议） |
| `shadow-sm` | 2 处 | 目验 |
| `!` 前缀 | 26 处 | 4.3.5 仍支持，暂不强制替换 |
| `theme()` | 7 处 | 4.3.5 仍支持，暂不强制替换 |
| `@apply` | 0 处 | 无需处理 |
| `[--var]` 简写 / `@screen` | 0 处 | 无需处理 |
| `color-mix()` | 702 处 | 说明现有基线已要求现代 CSS |

### 7.3 实测证据（3.4.19 vs 4.3.5）

- `@config` 兼容层支持 `darkMode: 'class'`、外部绝对 / 相对 content、`node_modules` 显式 content（桌面应用吃发布物场景）。
- 裸 `border`：v3 preflight 默认 `#e5e7eb`；v4 preflight 为 `border: 0 solid`，颜色为 `currentColor`。
- `text-xs`：v4 即使覆盖字号，仍保留默认相对行高 `calc(1 / 0.75)`；v3 下项目只设字号。
- `hover:`：v4 默认包在 `@media (hover: hover)` 内。
- `ring`：v4 默认 1px + `currentColor`；v3 为 3px + blue-500/50。
- `outline-none`：v4 为真正的 `outline-style: none`；v3 为透明 outline + offset。
- `flex-shrink-*` / `!` 前缀：4.3.5 仍生成（不破坏）。
- 同输入 CSS 体积：v4 10.8KB（gzip 2.66KB）vs v3 13.2KB（gzip 3.45KB）。
- 小样本编译耗时：v4 约 122ms vs v3 约 272ms（约 2.2x）；真实项目收益需全量构建实测。

### 7.4 未验证项

- 16 个真实构建单元的全量构建耗时与 CSS 产物体积（未跑全量）。
- Android 目标机型的实际 WebView 版本（需真机 / 模拟器）。
- v4 在 WebKitGTK 2.50 / Android WebView 上的运行时性能。
- 11 个应用的实际视觉回归（未跑全量构建）。
- 插件作者按新 SDK 迁移的实际成本（需发版说明与模板验证）。

### 7.5 排期建议

| 阶段 | 估时 | 产出 |
| --- | --- | --- |
| Spike | 0.5–1 天 | go/no-go；border / 行高 / hover / ring / outline 修复参数；构建与体积数据 |
| 平台仓 | 1 天 | 5 个安装点、4 套配置、5 个 PostCSS、4 个 CSS 入口；双端 build/test；4 个锁 |
| 应用仓 | 1 天 | 11 个应用升级；`plugins:build`；`style-layering` 锁 |
| SDK + 回归 | 1 天 | `sdk-v0.0.5`；模板 / README / CHANGELOG；双端实机视觉矩阵 |
| 回归缓冲 | 1–2 天 | 问题修复、发布说明、回滚演练 |

总计约 4–5 个工作日（含回归），不含发版审批与跨仓排期等待。

### 7.6 触发条件与优先级

**建议在以下任一条件出现时启动：**

- SDK 下一次破坏性版本窗口（推荐；与 `sdk-v0.0.5` 合并）；
- Tailwind v3 停止安全维护（关注 npm `v3-lts` 标签与官方公告）；
- 11 个应用的全量构建时间成为日常瓶颈；
- 需要 v4 特性或生态开始默认 v4。

**当前优先级**：中（技术债 + 维护主线），不阻塞当前研发；不建议在功能迭代中夹带。

### 7.7 Issue 与标签（项目规则）

- 按 `docs/public/issues.md`，这是跨会话存续 + 跨仓联动事项，应建 GitHub Issue。
- 标签用 `kind:chore` + `cross-repo`；项目标签词表**不新增** `ready-for-agent`（to-spec 的默认标签与项目「标签不新增」规则冲突，以项目为准）。
- `docs/public/issues.md` §6 要求「主动提议建 issue，不擅自批量建，先问用户」；本文档完成后先请用户确认，再创建 issue。
- 建议标题：`[chore] Tailwind CSS 3 → 4 升级（平台仓 + 应用仓 + SDK）`。

### 7.8 如果延期：前置清理（可选，低风险）

如果评审决定暂不启动升级，可以先做以下清理，缩小未来升级 diff；这些改动在 v3.4.19 下也安全：

- 把 `tailwindcss` 依赖固定到 `~3.4.19`，避免未来 minor 被动漂移。
- 把 `flex-shrink-*` 机械替换为 `shrink-*`（v3.3+ 已支持，v4 也更推荐）。
- 给裸 `border` 补显式 token 色，同时提升主题一致性。
- 移动端 `hover:` 逐步改 `active` / `focus-visible`（触摸设备行为更正确）。
- 在项目文档中记录本 spec 的触发条件与回滚点，避免升级窗口被遗忘。

### 7.9 参考

- Tailwind CSS 官方升级指南（v3 → v4）与兼容性页面：浏览器基线、`@tailwind` 指令移除、废弃工具类、`@config` / `@source` 行为。
- UbuntuUpdates：Ubuntu 22.04 `libwebkit2gtk-4.1-0` 当前 `jammy-updates` 版本 2.50.4。
- Tauri WebView 版本说明：Windows 使用 WebView2（自动更新）、Android 使用系统 WebView（可更新，不随包固定）、Linux 使用 WebKitGTK。
- 项目内规范：`docs/frontend.md`（前端与样式约束）、`docs/contracts.md`（SDK / 生成物）、`docs/release-spec.md`（四阶段发布顺序）、`docs/public/versioning.md`（版本纪律）、`docs/public/issues.md`（backlog 真源与标签）。
