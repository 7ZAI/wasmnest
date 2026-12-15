# resources/vcredist —— Windows VC++ 运行库随带目录

本目录只为**一个**文件存在：`vc_redist.x64.exe`（Microsoft Visual C++ 2015-2022
Redistributable x64，约 25 MB）。它由 CI 在构建前下载进来，再由 NSIS 安装钩子
（`src-tauri/nsis/installer-hooks.nsh` §1）在装完主程序后静默安装。

## 为什么必须有

宿主 release 构建走 `x86_64-pc-windows-msvc`，Rust 对 MSVC target **默认动态链接**
CRT；历史 `stt` 能力域的 whisper.cpp 是 C++（cmake 默认 `/MD`），再叠一层 C++ 标准库
依赖（该能力域已整体退役；安装器仍保留运行库兜底，防止其他 native 依赖回归时踩坑）。
于是 exe 依赖 `VCRUNTIME140.dll` / `MSVCP140.dll`，而 Windows 10/11 只自带
`ucrtbase.dll`——干净机器装完直接报「找不到 MSVCP140.dll」，应用起不来
（2026-12-07 Windows 实机测试）。

## 谁负责放进来

| 场景 | 做法 |
| --- | --- |
| 发布构建（`.github/workflows/product-release.yml`） | `build` job 在 `windows-latest` 上先从 `https://aka.ms/vs/17/release/vc_redist.x64.exe` 下载到本目录，再打安装包 |
| 本机构建（Windows） | 手动下载后放到本目录；**缺失不会失败**——安装器会跳过运行库安装并在安装详情里留一行说明，非静默安装还会弹窗给出下载地址（fail-visible，不静默产出一个起不来的安装包） |
| 非 Windows 构建 / Linux | 本目录只有本文件与 `.gitkeep`，不参与打包（`deb` / `AppImage` 与 VC++ 运行库无关） |

## 不入库

`vc_redist.x64.exe` 是微软再分发件（~25 MB 二进制），**不入库**：根 `.gitignore`
按 `**/src-tauri/resources/vcredist/*.exe` 排除；本目录的 `.gitkeep` 必须保留——
`tauri.conf.json` 的 `bundle.resources` 声明了 `resources/vcredist/`，目录不存在时
Tauri 构建直接失败。
