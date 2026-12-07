# 发布规范（四仓发布顺序与版本决策）

> **本文件是 `AGENTS.md` 的拆分文档（发布）**，与 `AGENTS.md` / `docs/` 其他拆分文档的硬约束（「必须 / 禁止」字样）**同级别**。
> 本文件只定**发布顺序、版本决策与各阶段门禁**；装配细则不复制——`release-manifest.json` 判据与 vendor / latest.json / 签名物料见 `docs/contracts.md` §1 / §7，版本号纪律见 `docs/public/versioning.md`，tag 规则与跨仓提交顺序见 `docs/public/git.md` §6 / §7。
> 机制描述与真源冲突时，以真源 + 平台仓锁为准。

## 0. 总原则

1. **发布是用户决策的动作**：是否发布、何时发布、发什么版本由用户决定；协作者（含 AI）不自行 bump、不自行打 tag（`docs/public/versioning.md` §1）。
2. **有变化才发**：每个仓库 / 每条版本线独立与**上一发布版**对比——对比范围非空且具发布语义才发新版本；无变化**不 bump、不发布**，沿用上一版本（用户 2026-12-07 裁决）。
3. **严格串行**：四阶段按 §1 顺序执行，禁止逆序、跳序、并序（下游阶段依赖上游已发布面）。
4. **fail-visible**：任一阶段门禁红即中断，不产出半成品发布；禁止静默降级。

## 1. 发布顺序（硬约束）

| 序 | 阶段 | 仓 / 线 | 产出 |
| --- | --- | --- | --- |
| ① | 能力仓发布 | `../wasmnest-lib` | crates.io crate + tag `lib-vX.Y.Z` |
| ② | 平台 SDK / API 发布 | 本仓 `packages/plugin-sdk-*` | npm 双端 SDK + crates（`wasmnest-plugin-api` / `-macros` / `-api-mobile`）+ tag `sdk-vX.Y.Z` |
| ③ | 应用仓发布 | `../wasmnest-apps` | 变化应用的 GitHub Release + 应用 tag + 聚合 tag `apps-vX.Y.Z` |
| ④ | 产品发布 | 本仓 | tag `vX.Y.Z` → `product-release.yml` 全链（vendor → build + android → publish） |

**顺序依据（依赖方向，不可换）**：② 的 SDK crate 依赖 ① 的能力 crate（path 消费，契约真源须先稳定）；③ 的应用构建消费 ② 的 SDK 与 ① 的 WIT；④ 的产品发布按 manifest 钉 ① 的 tag、③ 的 tag 与 ② 的 SDK 版本。反序 / 跳序会钉不到已发布面或钉到未发布面。

## 2. 版本决策：逐阶段对比上一发布版

**判断方法**：`git diff <上一发布 tag>..HEAD`（或该阶段真源清单对应范围），diff 非空且属发布语义 → 发；diff 为空或仅注释 / 格式 / 锁文件噪声 → **不发、不 bump**。

| 阶段 | 对比范围（真源） | 「有变化」判据 |
| --- | --- | --- |
| ① lib | 全部 crate `Cargo.toml`（**可发布者 = 未设 `publish = false` 的 crate**，真源即 Cargo.toml 自身）+ WIT 真源 | 代码 / 配置 / WIT / 契约版本变化。**契约版本（`PACKAGE_VERSION`）只在 ABI / WIT 变更流程动，与 crate 普通发版解耦**（`versioning.md` §2） |
| ② SDK | 两端 SDK TS 源码 + 三 crate（`packages/plugin-sdk-{desktop,mobile}`）+ 生成物（权限词汇 / WIT 拼装） | SDK 面变化；npm `package.json` 与 `Cargo.toml` 版本必须一致（`package-sdks.mjs` 校验） |
| ③ apps | 逐应用：`apps/<slug>/**` 源码 / 配置（**哪个应用变了发哪个**，未变化应用不重建不发布） | 该应用自身变化；应用版本按 semver 判据（`versioning.md` §2） |
| ④ 产品 | 宿主机制面（双端 `src-tauri` 机制 / 装配 / 注册表 / 清单结构） | 宿主自身变化才 bump `product`；纯应用内容变化经 ③ + manifest `apps` 段表达，不必然 bump `product` |

**禁止**：无变化却为「版本整齐」统一 bump；「改了很多 / 感觉该出版本了」作为发版理由；dev 期间打 tag / bump（tag 与版本号都是发布动作，`git.md` §6）。

## 3. 阶段 ①：能力仓（lib）

1. 在 `../wasmnest-lib` 确认对比范围（§2 表）有发布语义变化；无变化 → 跳过本阶段。
2. 有变化 → `cargo publish` 各可发布 crate（`publish = false` 的 crate **禁止**发布）→ 打 tag `lib-vX.Y.Z` → push。
3. 平台侧：改 `release-manifest.json` 的 `repos.lib.tag`（**精确 tag**）→ `pnpm run check:manifest` → 平台提交（`docs/git.md` §1）。

## 4. 阶段 ②：平台 SDK / API

1. 门禁：`node scripts/package-sdks.mjs --target all --no-zip` 全绿（tsup / vitest / cargo check / pack + 内容断言；重跑前清 `dist/sdk-packages/stage` 残留 tgz）。
2. 发版：npm `pnpm publish <tgz> --registry npmjs` ×2 + `cargo publish --registry crates-io` ×3（本地凭据手工路径，与 0.0.1–0.0.4 同路径）。
3. 版本 bump 提交（两端 `package.json` + 三 `Cargo.toml` + 锁）→ tag `sdk-vX.Y.Z` → push。
4. 平台提交 `release-manifest.json` 的 `hostRuntime.sdkVersion` → `check:manifest`。
5. **CI 现状**：`sdk-publish.yml` 根 install 不覆盖端内 SDK 依赖（tag 触发必挂，缺口待修）——修好前**以手工路径为准**，禁止依赖该 workflow。

## 5. 阶段 ③：应用仓（apps）

1. 逐应用判断（§2 表）；未变化应用**不构建、不发布**。
2. 变化应用：构建 → GitHub Release（`app-release.yml` / `app-build.yml` `workflow_dispatch` + publish）→ 应用 tag。
3. 平台侧：`release-manifest.json` 该 app 的 `version` + `ends.desktop.package` / `sha256` 同批更新（应用版本是清单字段，不是 latest；sha 不符 vendor 直接红）→ `check:manifest`。
4. 聚合 tag `apps-vX.Y.Z`（含本轮全部应用发布提交）→ 平台 `repos.apps.tag` 钉之。

## 6. 阶段 ④：产品（平台仓）

1. `CHANGELOG.md` 补 `## [<product>]` 中英双语段落（**段落缺失即发布失败**，发布工作流按 `product` 提取）。
2. 一致性：`manifest.product` == 根 `package.json` 版本 == tag 去 `v`（`product-release.yml` 逐项校验，不一致即红）。
3. tag `vX.Y.Z` → push → 触发 `product-release.yml`（vendor → build + android → publish）。
4. 发布后核对 GitHub Release 资产（deb / AppImage / NSIS exe / arm64 apk / `latest.json` / 各 `.sha256` / `.sig`）。

## 7. 跨仓联动与已知陷阱

- 每次 ① / ③ 之后平台必须同批更新 manifest 并跑 `check:manifest`（`docs/git.md` §1）；红时照交付说明点名，**禁止自行动手改 manifest**。
- **WIT 漂移锁真源陷阱**：pre-commit 钩子 / `compose-wit` 读**兄弟目录** lib 源——本地 dev lib 超前于 manifest 钉住的 tag 时钩子必红（属预期，非缺陷）。发布作业期间可临时换 lib clone，发布完成后换回。
- 发布期 amend 后重推 tag：必须 `git tag -f vX` 移到 HEAD 再删远端重推（推到旧 commit 会让下游再败一轮）。
- 应用 Release 重切 zip 后，manifest 中该 app 的 `sha256` 必须按 Release 实际摘要修正（曾发生四连过期）。

## 8. 失败与回滚

- 每阶段各自可回退（`docs/public/git.md` §7）：tag 未推前 amend 可行；tag 已推按 `git.md` 回滚规范。
- vendor 三道校验（sha256 / libRef / plugin.json）任一不过 → 中断，**禁止产出空壳 / 坏壳安装包**。
- 签名 / keystore 物料缺失 → `product-release.yml` 显性失败；只验证流水线用 `workflow_dispatch` 的 `unsigned=true`（强制不发布）。

## 9. 与现有文档的关系

| 主题 | 真源 |
| --- | --- |
| manifest 判据 / vendor / latest.json / 签名物料 | `docs/contracts.md` §1 / §7 |
| 版本号纪律（何时 bump / 各仓设置点） | `docs/public/versioning.md` |
| tag 规则 / 跨仓提交顺序 / 回滚 | `docs/public/git.md` §6 / §7 / §5 |
| 发布命令（check:manifest / vendor / tauri:build / host:pack） | `docs/commands.md` |
| 发布说明格式 | 根 `CHANGELOG.md` |
| CI 流水线真源 | `.github/workflows/{product-release,sdk-publish}.yml` |
