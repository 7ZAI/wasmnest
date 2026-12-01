#!/usr/bin/env node

/**
 * Plugin Build Script (Mobile) — 薄包装
 *
 * 扫描应用仓 `apps/<slug>/mobile` + `servers/<slug>/mobile`（三仓拆分后 app 源码住
 * wasmnest-apps，spec §5-E7；servers = 服务型 wasm），
 * 调用 SDK CLI（wasmnest-plugin build）构建，
 * 并将产物复制到 src-tauri/resources/plugins/mobile/{id}/（进 APK 资源）。
 *
 * 共享 rust 插件（package.json 声明 `wasmnest.sharedRustManifest`，如
 * file-transfer 单产物）：先构建**共享 crate**（桌面 wasm-app 的 manifest，
 * unknown-unknown + 平台仓级组件化工具）到移动端共享 target（`target/wasm-apps`），
 * 再以 --frontend-only 走 CLI（前端 + 清单 + 图标），wasm 由本脚本复制——
 * 双端同一份 crate 源、同一编码路径，产物随各自构建产出。
 *
 * 用法：node scripts/plugin-build.js [--plugin <plugin-id>] [--rust-only] [--incremental] [--fresh]
 *
 * 默认（`pnpm run plugins:build` / 发布链）：全量构建选中插件。
 * `--incremental`（dev 启动路径，2026-12-01 用户裁决）：按构建输入内容指纹增量构建——
 * 逐插件比对上一次成功构建的前端 / 后端指纹，只重建有变化的应用 / 半面；
 * 未变化且产物在场时跳过。缓存落 `wasmnest-mobile/.wasmnest-build-cache.json`。
 *
 * `--rust-only`（dev-run 旧 mtime 补建快速路径）：只（重）建 wasm——共享 rust 插件
 * 走共享 crate 构建 + wasm 复制；自有 rust/ 插件委派给 SDK CLI 的 --rust-only。
 * 前端 / 清单 / 图标不动（目录全新时调用方应先走全量构建）。
 *
 * `--fresh`（显式全量重建）：先删旧产物再全量构建——`src-tauri/resources/plugins/mobile/*`
 * 与 gen/android 生成资源里的插件目录全部清掉（含同 id 目录里的陈旧文件），然后
 * 逐插件走完整构建；编译缓存（target/、.build/）不受影响。发布前 / 缓存异常时用。
 *
 * 不随宿主安装包分发的开发范例（当前 ai-chatbox；产品默认 AI 助手由 Nest 助手承担）
 * 登记在 `EXCLUDED_PLUGINS`：默认全量构建跳过，且每轮非显式构建后清理其历史产物
 * （非 --fresh 路径同样清理），避免 Tauri 增量复制把旧目录继续打进 APK。显式
 * `--plugin com.wasmnest.ai-chatbox` 仍可构建（产物保留供本地验证，直到下一次
 * 全量构建）。范围与 `release-manifest.json` 的 `unbundledApps` 一致。
 */

import { execSync } from 'child_process'
import { readdirSync, existsSync, readFileSync, rmSync, copyFileSync, mkdirSync } from 'fs'
import { resolve, dirname, join } from 'path'
import { fileURLToPath } from 'url'
import { platform, homedir } from 'os'

import { readSharedRustManifest } from './lib/shared-rust.js'
import { pruneStaleAndroidPluginAssets } from './lib/android-resources.js'
import { appsRoot } from '../../scripts/app-paths.mjs'
import {
  computePluginFingerprint,
  recordBuildCache,
  saveBuildCache,
} from '../../scripts/build-fingerprint.mjs'
import { planPluginBuilds } from './lib/incremental-build.mjs'

const __dirname = dirname(fileURLToPath(import.meta.url))
const ROOT = resolve(__dirname, '..')
const REPO_ROOT = resolve(__dirname, '../..')
const IS_WIN = platform() === 'win32'
const SDK_ROOT = resolve(ROOT, 'packages/plugin-sdk-mobile')
const DESKTOP_SDK_ROOT = resolve(REPO_ROOT, 'wasmnest-desktop/packages/plugin-sdk-desktop')
const BUILD_CACHE_FILE = resolve(ROOT, '.wasmnest-build-cache.json')
// 组件化工具真源（随桌面 SDK 发布）：平台侧构建直接按仓内路径注入给移动 SDK CLI，
// 不依赖应用仓根 node_modules（CI 只装单应用工程，那里没有桌面 SDK）
const COMPONENTIZE_MANIFEST = resolve(
  REPO_ROOT,
  'wasmnest-desktop/packages/plugin-sdk-desktop/tools/componentize/Cargo.toml',
)

const args = process.argv.slice(2)
let targetPlugin = null
let rustOnly = false
let fresh = false
let incremental = false
for (let i = 0; i < args.length; i++) {
  if (args[i] === '--plugin' && args[i + 1]) { targetPlugin = args[i + 1]; i++ }
  else if (args[i] === '--rust-only') rustOnly = true
  else if (args[i] === '--incremental') incremental = true
  else if (args[i] === '--fresh') fresh = true
}

// 应用仓布局：<appsRoot>/<group>/<slug>/mobile（group = apps 产品应用 / servers 服务型 wasm）
const appsRootDir = appsRoot()
const PROJECT_GROUPS = ['apps', 'servers']
const resourcesDir = resolve(ROOT, 'src-tauri/resources/plugins/mobile')

// 不随宿主安装包分发的开发范例：默认全量构建跳过；历史产物由
// pruneExcludedPluginArtifacts 每轮清理。ai-chatbox 是多语言 wasm 后端 / worker
// 测试的参考实现；显式 `--plugin com.wasmnest.ai-chatbox` 仍可构建。范围与
// release-manifest.json 的 `unbundledApps` 一致。
const EXCLUDED_PLUGINS = [
  { slug: 'ai-chatbox', id: 'com.wasmnest.ai-chatbox' },
]

// 扫描全部插件目录（两个分组、跳过模板/隐藏目录，需含 plugin.json）。
// 默认全量构建只取随包名单；显式 --plugin 可在全部工程中查找（含开发范例）。
const allCandidates = PROJECT_GROUPS.flatMap((group) => {
  const dir = join(appsRootDir, group)
  if (!existsSync(dir)) return []
  return readdirSync(dir, { withFileTypes: true })
    .filter((d) => d.isDirectory() && !d.name.startsWith('_') && !d.name.startsWith('.'))
    .map((d) => ({ group, name: d.name }))
    .filter(({ group, name }) => existsSync(join(appsRootDir, group, name, 'mobile', 'plugin.json')))
})

const bundledCandidates = allCandidates.filter(
  ({ name }) => !EXCLUDED_PLUGINS.some((excluded) => excluded.slug === name),
)

const selected = targetPlugin
  ? allCandidates.filter((candidate) => readManifest(candidate).id === targetPlugin)
  : bundledCandidates

if (selected.length === 0) {
  console.error(
    targetPlugin
      ? `Unknown plugin: ${targetPlugin}`
      : `No plugins found in ${PROJECT_GROUPS.map((g) => `${g}/*/mobile`).join(' / ')}（检查应用仓与 WASMNEST_APPS_ROOT）`,
  )
  process.exit(1)
}

const candidates = selected.map(({ group, name }) => {
  const pluginRoot = join(appsRootDir, group, name, 'mobile')
  return { group, name, pluginRoot, manifest: readManifest({ group, name }) }
})
const effectiveRustOnly = rustOnly && !fresh
// --incremental 才按指纹跳过；默认全量（plugins:build / 发布链），--fresh 额外清场
const forceBuildAll = fresh || !incremental
if (!fresh && !incremental) {
  console.log('[plugin-build] 全量构建（plugins:build 路径）；dev 增量请加 --incremental')
}
const { plans, cache } = planPluginBuilds({
  candidates,
  resourcesDir,
  cacheFile: BUILD_CACHE_FILE,
  sdkRoot: SDK_ROOT,
  desktopSdkRoot: DESKTOP_SDK_ROOT,
  force: forceBuildAll,
  rustOnly: effectiveRustOnly,
})
for (const plan of plans) {
  if (plan.skip) {
    console.log(`[plugin-build] ↷ 跳过 ${plan.manifest.id}（前端 / 后端输入均未变化）`)
  }
}
const toBuild = plans.filter((plan) => !plan.skip)

// 构建前先确认依赖齐备：CLI 用 npx --no-install 从插件工程解析，vite 由 SDK CLI
// 在该目录查找；缺失时 npx 会退回 registry 拉 wasmnest-plugin@* 报 404，且 --fresh
// 已删光旧产物（fail-visible：点名缺什么、去哪装）。
// 只检查本轮真要构建的插件；全部为仅后端时才跳过 vite 检查。
checkPluginDeps(toBuild, { skipVite: toBuild.every((plan) => !plan.needsFrontend) })

const builtIds = []
// fresh：删旧产物后再建（构建前清场，确保产物目录里不存在任何旧文件）
if (fresh) cleanPluginArtifacts()
for (const plan of toBuild) {
  const { group, name, pluginRoot: cwd, manifest, needsFrontend, needsBackend } = plan
  const scope = needsFrontend && needsBackend ? '前端 + 后端' : needsFrontend ? '仅前端' : '仅后端'
  console.log(`\n=== Plugin Build (Mobile): ${manifest.id}（${scope}） ===\n`)
  const npxCmd = IS_WIN ? 'npx.cmd' : 'npx'
  const resourcesArg = ['--resources-dir', `"${resourcesDir}"`]

  // 前后端都要重建时先清掉同 id 旧目录：SDK CLI 的复制只覆盖不删除，旧构建删掉的
  // 文件会残留。仅前端重建不得清目录——CLI 的 --frontend-only 不复制 wasm，清了
  // 会把上一份 wasm 一起删掉。
  if (needsFrontend && needsBackend) {
    const artifactDir = join(resourcesDir, manifest.id)
    if (existsSync(artifactDir)) {
      rmSync(artifactDir, { recursive: true, force: true })
      console.log(`[plugin-build] 已清理旧产物目录：${artifactDir}`)
    }
  }

  // 共享 rust（file-transfer 单产物）：后端变化才编共享 crate；非共享插件的
  // rust 构建由 SDK CLI 在本脚本内统一发起
  const sharedRust = readSharedRustManifest(cwd)
  if (sharedRust) {
    const sharedWasmPath = needsBackend ? buildSharedRust(cwd, manifest, sharedRust) : null
    // CLI 只做前端 / 清单 / 图标（--frontend-only），wasm 由 copySharedWasm 复制
    if (needsFrontend) {
      runCli(npxCmd, cwd, manifest.id, ['--frontend-only', ...resourcesArg])
    }
    if (sharedWasmPath) copySharedWasm(manifest, sharedWasmPath)
  } else if (needsFrontend && needsBackend) {
    runCli(npxCmd, cwd, manifest.id, resourcesArg)
  } else if (needsFrontend) {
    runCli(npxCmd, cwd, manifest.id, ['--frontend-only', ...resourcesArg])
  } else {
    runCli(npxCmd, cwd, manifest.id, ['--rust-only', ...resourcesArg])
  }

  recordBuildCache(
    cache,
    manifest.id,
    computePluginFingerprint({
      appRoot: cwd,
      end: 'mobile',
      sdkRoot: SDK_ROOT,
      desktopSdkRoot: DESKTOP_SDK_ROOT,
    }),
  )
  saveBuildCache(BUILD_CACHE_FILE, cache)
  builtIds.push(manifest.id)
  console.log(`\n=== Plugin build complete (Mobile): ${manifest.id} ===\n`)
}
if (toBuild.length === 0) {
  console.log('[plugin-build] 全部选中插件均未变化，跳过构建')
}

/**
 * fresh 清场：删掉宿主资源目录与 Android 生成资源里的全部插件目录
 *
 * 两处都必须清：
 *   - `src-tauri/resources/plugins/mobile/*`：构建产物真源，不清就会残留旧版本里
 *     已删除的文件（同 id 目录只被增量覆盖），且 `ensurePluginWasm` 的 mtime 判据
 *     会被旧产物误导；
 *   - `gen/android/app/src/main/assets/...` + Gradle 中间产物：Tauri CLI 是增量复制，
 *     源目录删掉的文件不会从生成资源里消失，不清会跟着 APK 进去。
 * 删除失败不阻断（可能被正在运行的 Gradle 占用），仅告警——随后全量构建会覆盖同 id。
 */
function cleanPluginArtifacts() {
  if (existsSync(resourcesDir)) {
    let removed = 0
    for (const entry of readdirSync(resourcesDir, { withFileTypes: true })) {
      if (!entry.isDirectory() || entry.name.startsWith('.')) continue
      const target = join(resourcesDir, entry.name)
      try {
        rmSync(target, { recursive: true, force: true })
        removed++
        console.log(`[plugin-build] fresh：已删除旧产物 ${target}`)
      } catch (e) {
        console.warn(`[plugin-build] fresh：删除旧产物失败（可能被占用）: ${target} — ${e.message}`)
      }
    }
    console.log(`[plugin-build] fresh：已清空宿主资源目录（${removed} 个旧插件产物）`)
  }
  // 传空 active 集 = 生成资源里的插件目录全删（含 Gradle 中间产物）
  pruneStaleAndroidPluginAssets(ROOT, { active: new Set() })
}

/**
 * 插件工程本地依赖预检（SDK CLI shim + vite）
 *
 * 与 CI「安装应用仓 mobile 工程依赖」步骤同一前提：每个 app 工程各自 pnpm install。
 * 缺依赖时在 fresh 清场前终止，避免旧产物被删后才暴露 npm 404 的误导性报错。
 * 仅后端构建不需要 vite（skipVite / plan.needsFrontend=false 都跳过该项）。
 */
function checkPluginDeps(plugins, { skipVite = false } = {}) {
  const missing = []
  for (const plugin of plugins) {
    const { group, name } = plugin
    const cwd = join(appsRootDir, group, name, 'mobile')
    const binNames = IS_WIN ? ['wasmnest-plugin.cmd', 'wasmnest-plugin.ps1'] : ['wasmnest-plugin']
    if (!binNames.some((bin) => existsSync(join(cwd, 'node_modules', '.bin', bin)))) {
      missing.push({ cwd, dep: 'SDK CLI（@binblink/wasmnest-plugin-sdk-mobile）' })
    }
    const needsVite = plugin.needsFrontend !== false
    if (!skipVite && needsVite && !existsSync(join(cwd, 'node_modules', 'vite', 'bin', 'vite.js'))) {
      missing.push({ cwd, dep: 'vite' })
    }
  }
  if (missing.length === 0) return
  console.error('[plugin-build] 插件工程本地依赖缺失，构建前终止（旧产物未清理）：')
  for (const { cwd, dep } of missing) console.error(`  ✗ ${dep}: ${cwd}`)
  console.error('[plugin-build] 请逐工程安装依赖后重试：')
  for (const cwd of [...new Set(missing.map((m) => m.cwd))]) {
    console.error(`  cd ${cwd} && pnpm install --frozen-lockfile`)
  }
  process.exit(1)
}

/**
 * 调 SDK CLI 构建（自有 rust 插件）
 *
 * execSync 默认只透传底层错误（无 cwd / 插件名上下文），这里补上插件定位信息，
 * 便于用户在多插件批量构建失败时定位是哪一支构建挂了。
 */
function runCli(npxCmd, cwd, pluginId, extraArgs) {
  try {
    execSync(`${npxCmd} --no-install wasmnest-plugin build ${extraArgs.join(' ')}`, {
      cwd,
      stdio: 'inherit',
      env: {
        ...process.env,
        WASMNEST_COMPONENTIZE_MANIFEST:
          process.env.WASMNEST_COMPONENTIZE_MANIFEST ?? COMPONENTIZE_MANIFEST,
      },
    })
  } catch (e) {
    throw new Error(`[plugin-build] 插件 ${pluginId}（${cwd}）构建失败: ${e.message}`)
  }
}

/**
 * 复制共享 crate 编出的 wasm 到宿主资源目录（按插件 id 建子目录）
 *
 * wasmHash 不注入：内置 APK 资源不走分发完整性校验，与既有移动构建一致。
 */
function copySharedWasm(manifest, wasmPath) {
  const destDir = join(resourcesDir, manifest.id)
  mkdirSync(destDir, { recursive: true })
  const dest = join(destDir, `${manifest.rustLibrary}.wasm`)
  copyFileSync(wasmPath, dest)
  console.log(`[plugin-build] 共享 wasm 已复制: ${dest}`)
}

/**
 * 构建共享 rust crate（file-transfer 单产物）并组件化
 *
 * - manifest 路径相对**插件目录**解析（package.json 声明值）；
 * - target-dir 落**移动端共享 target**（`wasmnest-mobile/target/wasm-apps`，与桌面
 *   `wasmnest-desktop/target/wasm-apps` 同构）——**不得**用插件目录下的
 *   `rust/target/`：那会重建已退役的 `apps/file-transfer/mobile/rust/` 目录，
 *   触发 wiring_lock 的「移动端产物源不得重建」判据；
 * - 组件化工具 = 桌面 SDK 自带 `packages/plugin-sdk-desktop/tools/componentize`
 *   （随 npm 包发布，应用侧无需平台仓源码；三仓拆分后从能力仓原
 *   `wasmnest-componentize` crate 迁来，P1 再收进 SDK 的 `tools/`）。
 * 返回组件化后的 wasm 路径。
 */
function buildSharedRust(cwd, manifest, sharedRustManifest) {
  if (!manifest.rustLibrary) {
    throw new Error(`[plugin-build] ${manifest.id} 声明了 sharedRustManifest 但缺 rustLibrary`)
  }
  const manifestPath = resolve(cwd, sharedRustManifest)
  if (!existsSync(manifestPath)) {
    throw new Error(`[plugin-build] 共享 rust manifest 不存在: ${manifestPath}`)
  }
  const targetDir = resolve(ROOT, 'target/wasm-apps')
  const wasmPath = join(targetDir, 'wasm32-unknown-unknown/release', `${manifest.rustLibrary}.wasm`)

  console.log(`[plugin-build] 构建共享 rust: ${manifestPath}`)
  execSync(
    'cargo build --target wasm32-unknown-unknown --no-default-features --features wasm ' +
      `--manifest-path "${manifestPath}" --release --target-dir "${targetDir}"`,
    { cwd, stdio: 'inherit' },
  )
  if (!existsSync(wasmPath)) {
    throw new Error(`[plugin-build] 共享 rust 构建未产出 ${wasmPath}`)
  }

  // 组件化（core module → Component；工具幂等，已是组件时直通）
  console.log('[plugin-build] 组件化共享 wasm (Component Model)')
  execSync(
    `cargo run --release --manifest-path "${COMPONENTIZE_MANIFEST}" -- "${wasmPath}" -o "${wasmPath}"`,
    { cwd, stdio: 'inherit' },
  )
  return wasmPath
}

// Tauri 的 gen/android 资源复制不清理已删除条目：插件改名 / 下架后旧目录会残留并
// 进入 APK。每轮构建后先删不随包插件的历史产物（显式构建该范例时除外，保留供本地
// 验证；非 --fresh 路径也必须清），再按当前资源目录对齐 Android 生成资源。
pruneExcludedPluginArtifacts(targetPlugin)
pruneStaleAndroidPluginAssets(ROOT)

// 构建产物已写入 src-tauri/resources/plugins/mobile（APK 资源源），
// 但宿主 dev（tauri:dev 桌面窗口 / tauri:android:dev）启动时按
// `.wasmnest-source` 标记 `apk-asset:{appVersion}` 跳过已复制/已解压目录：
// 插件重构建而应用版本未变时，dev 环境会一直加载旧产物。
// 此处刷新本地宿主 dev 运行副本，使下次启动即复制最新产物。
// 不随包插件的历史 dev 副本也一并清（显式构建该范例时由 builtIds 走正常刷新；
// 只清 apk-asset 来源，用户安装的保留）。
const excludedToRefresh = EXCLUDED_PLUGINS.map((plugin) => plugin.id).filter(
  (id) => id !== targetPlugin,
)
refreshMobileDevCopies([...builtIds, ...excludedToRefresh])

/**
 * 清理不随包插件的历史产物
 *
 * EXCLUDED_PLUGINS 默认不参与构建，但非 --fresh 构建不会清空源目录；Tauri 的增量
 * 资源复制会把旧目录继续打进 APK。按 plugin id 删除并打印（fail-visible），
 * 删除失败仅告警（可能被 Gradle / 宿主占用），随后 Android 生成资源对齐仍会兜底。
 * `keepId` = 本轮显式构建的范例 id：保留产物供本地验证，下一次全量构建再清理。
 */
function pruneExcludedPluginArtifacts(keepId) {
  for (const { id } of EXCLUDED_PLUGINS) {
    if (id === keepId) continue
    const target = join(resourcesDir, id)
    if (!existsSync(target)) continue
    try {
      rmSync(target, { recursive: true, force: true })
      console.log(`[plugin-build] 已清理不随包插件产物：${target}`)
    } catch (e) {
      console.warn(`[plugin-build] 清理不随包插件产物失败（可能被占用）：${target} — ${e.message}`)
    }
  }
}

// ==================== 宿主 dev 运行副本刷新 ====================

/**
 * 删除宿主本地 dev 运行副本中的 apk-asset 来源内置插件目录
 *
 * 目标目录为宿主 app_data_dir/plugins/{id}（桌面 dev 窗口经 dev_copy_plugins
 * 从 src-tauri/resources/plugins/mobile 复制而来）。仅删除 `.wasmnest-source`
 * 标记以 `apk-asset:` 开头（内置来源）的目录，保留 file-install /
 * remote-download 来源的用户安装/下载插件；目录不存在（从未以桌面 dev 运行）时静默跳过。
 * Android 设备上的副本无法从构建脚本触及，见 PluginAssetExtractor.kt（debug 始终重解压）。
 */
function refreshMobileDevCopies(builtIds) {
  const appDataDir = resolveAppDataDir()
  if (!appDataDir) {
    console.warn('[plugin-build] 无法定位宿主 app_data_dir，跳过 dev 副本刷新')
    return
  }
  const pluginsRoot = join(appDataDir, 'plugins')
  if (!existsSync(pluginsRoot)) {
    console.log('[plugin-build] 宿主本地 dev 运行副本不存在，跳过刷新')
    return
  }
  let removed = 0
  for (const id of builtIds) {
    const dir = join(pluginsRoot, id)
    if (!existsSync(dir)) continue
    let source = ''
    try {
      source = readFileSync(join(dir, '.wasmnest-source'), 'utf-8').trim()
    } catch {
      // 无标记（历史产物）按内置处理，同样需要刷新
    }
    if (source && !source.startsWith('apk-asset:')) continue
    try {
      rmSync(dir, { recursive: true, force: true })
      removed++
      console.log(`[plugin-build] 已清除宿主 dev 旧副本: ${id}（下次启动重新复制最新产物）`)
    } catch (e) {
      console.warn(`[plugin-build] 清除 ${id} dev 副本失败（宿主 dev 可能正在运行）: ${e.message}`)
    }
  }
  console.log(
    removed === 0
      ? '[plugin-build] 宿主 dev 无待刷新副本'
      : `[plugin-build] 宿主 dev 副本刷新完成，共清除 ${removed} 个`,
  )
}

/**
 * 宿主 app_data_dir（与 tauri app_data_dir() 一致）
 *
 * Windows: %APPDATA%/{identifier}；macOS: ~/Library/Application Support/{identifier}；
 * Linux: $XDG_DATA_HOME 或 ~/.local/share/{identifier}。identifier 读自 tauri.conf.json。
 */
function resolveAppDataDir() {
  let base
  if (platform() === 'win32') base = process.env.APPDATA
  else if (platform() === 'darwin') base = join(homedir(), 'Library', 'Application Support')
  else base = process.env.XDG_DATA_HOME || join(homedir(), '.local', 'share')
  if (!base) return null
  try {
    const conf = JSON.parse(readFileSync(join(ROOT, 'src-tauri', 'tauri.conf.json'), 'utf-8'))
    return conf.identifier ? join(base, conf.identifier) : null
  } catch {
    return null
  }
}

/**
 * 读取插件 manifest（含错误上下文：什么插件的 plugin.json 解析失败）。
 * 无效 JSON 让 process 直接退出（脚本语义上等同于缺 manifest，不应继续构建）。
 */
function readManifest({ group, name }) {
  const path = join(appsRootDir, group, name, 'mobile', 'plugin.json')
  try {
    return JSON.parse(readFileSync(path, 'utf-8'))
  } catch (e) {
    console.error(
      `[plugin-build] 解析插件 manifest 失败（${group}/${name} @ ${path}）: ${e.message}`,
    )
    process.exit(1)
  }
}
