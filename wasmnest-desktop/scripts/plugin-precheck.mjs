#!/usr/bin/env node
/**
 * 插件产物预检（wasmnest-app 与 servers 的最新构建保证）
 *
 * 单一入口保证「宿主起来前，全部随包插件（apps 产品应用 + servers 系统服务）的产物
 * 一定是最新代码构建的」——无论走哪条 dev 路径：
 *   - `pnpm run tauri:dev`（dev-run.js）：spawn 宿主前内联调用本模块；
 *   - 裸 `tauri dev`（`pnpm run tauri -- dev` / `cargo tauri dev`）：tauri.conf.json
 *     `beforeDevCommand` 串入本脚本，宿主 cargo build 前先跑。
 *
 * **默认增量（2026-12-01 用户裁决）**：每个插件按构建输入内容指纹判断前端 / 后端
 * 是否变化，只重建变化的半面；未变化且产物在场时跳过（见 `ensurePluginBuilds`）。
 * 缓存落 `wasmnest-desktop/.wasmnest-build-cache.json`，记录上一次成功构建后的指纹。
 * 显式 `--fresh` 才「先删旧产物、再全量重建」；`--reuse` / env
 * `WASMNEST_PLUGIN_PRECHECK_REUSE=1` 退回旧的 mtime 陈旧补齐（快，但不读内容指纹）。
 *
 * 两条路径相遇时（dev-run.js 内联 + beforeDevCommand）不重复构建：dev-run 给宿主
 * 子进程注入 `WASMNEST_PLUGIN_PRECHECK_DONE=1`，beforeDevCommand 内那只做增量复核。
 *
 * 增量模式步骤（顺序与旧内联实现一致）：
 *   1. ensurePluginBuilds  逐插件比对前端 / 后端输入指纹与产物存在性：
 *                          - 两边都变 → 全量构建；
 *                          - 仅前端变 → `--frontend-only`；
 *                          - 仅后端变 → `--rust-only`；
 *                          - 未变且产物在场 → 跳过。
 * `skipWatch` 只表示「不注册运行时前端 watch」，不跳过启动前预检：无 watch 的插件
 * （bedcode）同样在宿主启动前按前端指纹补建，避免运行期写产物触发宿主重启。
 *   2. ensurePluginManifests 产物 plugin.json 的 wasmHash 基线对齐（幂等）
 *   3. pruneStalePluginDirs 剪掉不在当前注册表里的产物目录（ADR 0056 改名后的
 *                          幽灵应用清理，fail-visible 打印被删路径）
 *   4. ensureRuntimeCopies 校验并补齐 tauri dev 运行时资源副本（宿主实际扫描
 *                          `target/debug/resources/plugins/desktop`；Cargo 的资源复制
 *                          在目录为空时不会留下变更判据，副本可能长期为空）
 *
 * 补建失败 fail-fast（exit 非 0）：宿主起来也只会报加载失败，早停给手动指引更可排查。
 *
 * 用法：
 *   node scripts/plugin-precheck.mjs        # 直接执行（tauri beforeDevCommand 用）
 *   node scripts/plugin-precheck.mjs --fresh   # 强制删旧产物 + 全量重建
 *   node scripts/plugin-precheck.mjs --reuse   # 退回 mtime 陈旧补齐
 *   import { runPluginPrecheck } from './plugin-precheck.js'   # dev-run.js 复用
 *
 * 可测性（src/__tests__/scripts/pluginPrecheck.test.ts）：增量判定 / 构建编排 / 缓存
 * 读写全部导出并接受可选 `deps` 注入（插件表 / 产物根 / 应用目录解析 / SDK 根 /
 * 构建执行器 / 退出）。不注入 = 生产默认（真实注册表 + 真实 spawn 构建 + process.exit）；
 * 测试注入记录器在真实临时目录上跑行为断言，绝不触发真实构建。
 */
import { spawnSync } from 'node:child_process'
import { readFileSync, existsSync, readdirSync, statSync, mkdirSync, rmSync, cpSync } from 'node:fs'
import { resolve, basename, dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { appDir, hasAppDir } from '../../scripts/app-paths.mjs'
import {
  computePluginFingerprint,
  loadBuildCache,
  recordBuildCache,
  saveBuildCache,
} from '../../scripts/build-fingerprint.mjs'
// plugin-watch 随桌面 SDK 发布（应用侧从包名导入）；宿主 dev 反向引 SDK 内同一份实现
import { syncArtifactManifest } from '../packages/plugin-sdk-desktop/bin/plugin-watch.js'
import { generateManifest } from '../packages/plugin-sdk-desktop/bin/manifest-gen.js'
import { validateManifest } from '../packages/plugin-sdk-desktop/bin/manifest-validate.js'

const __filename = fileURLToPath(import.meta.url)
const __dirname = dirname(__filename)
/** 桌面端工程根（tauri.conf.json / src / packages 所在层） */
const ROOT = resolve(__dirname, '..')

// ==================== 注册表（单一真源） ====================

/**
 * 随包插件注册表（apps + servers 全量，单一真源）。
 *
 * 插件 watch 启动项（args 在应用工程目录内执行；wasmFile 为应用内 WASM 产物相对路径）。
 *
 * 应用源码自三仓拆分起住独立应用仓：`<WASMNEST_APPS_ROOT 或兄弟目录>/apps/<slug>/desktop`
 * 或 `servers/<slug>/desktop`（系统服务分组），路径统一经 `scripts/app-paths.mjs` 解析。
 */
export const PLUGIN_WATCH_CMDS = [
  {

    // bedcode：`skipWatch` 只表示 dev 期**不注册运行时前端 watch**（不随保存热更，
    // 避免每次写 resources 都触发宿主重启）；启动前的指纹增量预检仍覆盖前端，
    // 前端有改动会在宿主起来前用 `--frontend-only` 重建一次。整包构建最重
    // （实测 ~20s），只在前端指纹变化时支付。
    slug: 'bedcode',
    id: 'com.wasmnest.bedcode',
    args: [],
    skipWatch: true,
    // 票 03 起本插件走仓库共享 wasip3 构建链（cdylib 直出 Component）
    wasmFile: 'rust/target/wasm32-wasip3/release/bedcode_plugin_terminal_session.wasm',
  },
  {
    slug: 'file-transfer',
    id: 'com.wasmnest.file-transfer',
    args: ['scripts/build.js', '--watch'],
    // 单产物口径（2026-10-13）：file-transfer 与移动端共用一份 wasm，本端也走
    // wasm32-unknown-unknown + componentize（桌面 SDK 的 `tools/componentize`，随 npm 包发布），
    // 产物落应用仓的 wasm 应用共享 target（`<appsRoot>/target/wasm-apps/…`）。
    // 注意本字段只被 `ensurePluginWasm` 取 `basename()` 定位 resources 下的目标产物
    // （陈旧判定比的是「resources 产物 vs Rust 源码 mtime」，不据此路径找源产物），
    // 故这里写的是**产物文件名口径**；补建一律走 `scripts/build.js`。
    wasmFile: 'target/wasm-apps/wasm32-unknown-unknown/release/wasmnest_plugin_file_transfer.wasm',
  },
  {
    // news：双端单产物（与 file-transfer 同形态，Rust 全在应用级 `apps/news/rust`），
    // 本端同样走 wasm32-unknown-unknown + componentize。
    slug: 'news',
    id: 'com.wasmnest.news',
    args: ['scripts/build.js', '--watch'],
    wasmFile: 'target/wasm-apps/wasm32-unknown-unknown/release/wasmnest_plugin_news.wasm',
  },
  {
    // Monitor：系统服务（L2），工程住应用仓 `servers/` 分组；只读指标看板，
    // 前端与 Rust 都轻，走与其他应用同一条 watch 闭环。
    group: 'servers',
    slug: 'monitor',
    id: 'com.wasmnest.monitor',
    args: ['scripts/build.js', '--watch'],
    wasmFile: 'rust/target/wasm32-wasip3/release/wasmnest_plugin_monitor.wasm',
  },
  {
    // Speech（服务型 wasm，L2）：工程住应用仓 `servers/` 分组。设置 / 记录 / 诊断页
    // 与其它应用同一条 watch 闭环；识别全部走远端供应商，不走前端构建。
    group: 'servers',
    slug: 'speech',
    id: 'com.wasmnest.speech',
    args: ['scripts/build.js', '--watch'],
    wasmFile: 'rust/target/wasm32-wasip3/release/wasmnest_plugin_speech.wasm',
  },
  {
    // Vision（服务型 wasm，L2）：工程住应用仓 `servers/` 分组。设置 / 记录 / 诊断页
    // 与其它应用同一条 watch 闭环；本地推理在宿主外的本机 Ollama，不走前端构建。
    group: 'servers',
    slug: 'vision',
    id: 'com.wasmnest.vision',
    args: ['scripts/build.js', '--watch'],
    wasmFile: 'target/wasm-apps/wasm32-wasip3/release/wasmnest_plugin_vision.wasm',
  },
  {
    // Auth Center（服务型 wasm，L2）：工程住应用仓 `servers/` 分组。页面轻
    // （就位三态 + 声明面），与其它应用同一条 watch 闭环。
    group: 'servers',
    slug: 'auth-center',
    id: 'com.wasmnest.auth-center',
    args: ['scripts/build.js', '--watch'],
    wasmFile: 'rust/target/wasm32-wasip3/release/wasmnest_plugin_auth_center.wasm',
  },
  {
    // Network Config（服务型 wasm，L2，T18）：工程住应用仓 `servers/` 分组。
    // 配置中心是其它业务启动期就要读的服务，保持与其他应用同一条 watch 闭环。
    group: 'servers',
    slug: 'net-config',
    id: 'com.wasmnest.net-config',
    args: ['scripts/build.js', '--watch'],
    wasmFile: 'rust/target/wasm32-wasip3/release/wasmnest_plugin_net_config.wasm',
  },
  {
    // Nest 助手（系统级个人助手，L2 内部业务）：工程住应用仓 `servers/assistant`。
    // 双端单产物（共享 rust crate + 组件化），产物落应用仓的 wasm 应用共享 target
    // （与 file-transfer 同口径）；本字段只被 `ensurePluginWasm` 取 basename 定位。
    group: 'servers',
    slug: 'assistant',
    id: 'com.wasmnest.assistant',
    args: ['scripts/build.js', '--watch'],
    wasmFile: 'target/wasm-apps/wasm32-unknown-unknown/release/wasmnest_plugin_assistant.wasm',
  },
  {
    // Lanbitou（Markdown 记事本）：业务应用，工程住应用仓 `apps/lanbitou`。
    // 数据根在 `$HOME/.wasmnest/lanbitou`（host-fs），前端与 Rust 都轻。
    slug: 'lanbitou',
    id: 'com.wasmnest.lanbitou',
    args: ['scripts/build.js', '--watch'],
    wasmFile: 'target/wasm-apps/wasm32-wasip3/release/wasmnest_plugin_lanbitou.wasm',
  },
]

/** 宿主插件产物目录（各插件子目录名 = 插件 id，来自 plugin.json，与构建脚本复制目标一致） */
const RESOURCES_BASE = resolve(ROOT, 'src-tauri/resources/plugins/desktop')

/**
 * 宿主实际扫描的两个产物目录：源码资源目录（构建脚本的复制目标）+ tauri dev 的
 * 运行时副本（`target/debug/resources`，`tauri dev` 把 bundle resources 复制进去，
 * 源目录删除**不会**自动同步——幽灵目录只在这里活着）。
 */
const RUNTIME_RESOURCES_BASE = resolve(ROOT, 'src-tauri/target/debug/resources/plugins/desktop')

/**
 * 桌面 SDK 根（陈旧判据的共享源码面：`packages/plugin-sdk-desktop`）。
 * 作为可注入依赖的默认值存在：前端判据取其 `src/`，WASM 判据取其 `rust/`。
 */
const DEFAULT_SDK_ROOT = resolve(ROOT, 'packages/plugin-sdk-desktop')

/** 增量构建缓存：每个插件上一次成功构建后的前端 / 后端输入指纹 */
const BUILD_CACHE_FILE = resolve(ROOT, '.wasmnest-build-cache.json')

/**
 * 剪掉不属于当前注册表的插件产物目录。
 *
 * **为什么必须有**：插件 id 改名（ADR 0056 `com.bedcode.*` → `com.wasmnest.*`）后，
 * 构建/复制只写新目录、从不剪旧目录，于是扫描面同时存在两代产物——主屏、应用管理、
 * 权限页、命令面板都会把幽灵应用当真应用列出来（可点、必失败）。AGENTS §5.1.4 要求
 * 真源搬迁 fail-visible，静默注册成双份正是它要防的形态，所以这里在启动前强制对齐，
 * 并逐个打印被删的路径（不是偷偷清理）。
 *
 * 只删「不在注册表里的目录」：用户安装的插件在 app_data_dir/plugins（不在这里），
 * 内置资源目录里出现的未知 id 只可能是退役产物。
 */
/**
 * 只删「不在注册表里的目录」：用户安装的插件在 app_data_dir/plugins（不在这里），
 * 内置资源目录里出现的未知 id 只可能是退役产物。
 */
export function pruneStalePluginDirs(deps = {}) {
  const {
    plugins = PLUGIN_WATCH_CMDS,
    resourcesBase = RESOURCES_BASE,
    runtimeResourcesBase = RUNTIME_RESOURCES_BASE,
  } = deps
  const knownPluginIds = new Set(plugins.map((p) => p.id))
  for (const base of [resourcesBase, runtimeResourcesBase]) {
    if (!existsSync(base)) continue
    for (const entry of readdirSync(base, { withFileTypes: true })) {
      if (!entry.isDirectory() || knownPluginIds.has(entry.name)) continue
      const target = join(base, entry.name)
      try {
        rmSync(target, { recursive: true, force: true })
        console.warn(`[plugin-precheck] 已清理退役插件产物目录（不在当前注册表）：${target}`)
      } catch (e) {
        // 清理失败不阻断 dev 启动，但必须喊出来：幽灵应用会继续出现在面上
        console.error(`[plugin-precheck] ⚠ 退役插件产物清理失败：${target}（${e.message}）`)
      }
    }
  }
}

// ==================== 陈旧判定 ====================

/** 返回前端产物需要重建的原因（null = 产物最新，无需动作） */
export function frontendStaleReason(
  pluginRoot,
  bundleDest,
  { sdkSrcRoot = join(DEFAULT_SDK_ROOT, 'src') } = {},
) {
  let bundleStat
  try {
    bundleStat = statSync(bundleDest)
  } catch {
    return `产物缺失：${bundleDest}`
  }
  // 产物由 app 前端源码 + 共享 SDK 组件 + 打包配置共同决定：任一 newer 都要重建，
  // 否则冷启动后的首次 watch 构建会把差异写进 resources → 宿主重启（加载两次）
  const newestSrc = Math.max(
    latestSourceMtime(join(pluginRoot, 'src')),
    latestSourceMtime(sdkSrcRoot),
    fileMtime(join(pluginRoot, 'plugin.json')),
    fileMtime(join(pluginRoot, 'tailwind.config.js')),
    fileMtime(join(pluginRoot, 'vite.config.ts')),
  )
  if (newestSrc > bundleStat.mtimeMs) return '前端源码比产物新（需重建）'
  return null
}

/** 单文件 mtime（ms）；缺失返回 0 */
function fileMtime(path) {
  try {
    return statSync(path).mtimeMs
  } catch {
    return 0
  }
}

/** 返回 wasm 需要补建的原因（null = 产物最新，无需动作） */
export function wasmStaleReason(
  pluginRoot,
  wasmDest,
  { sdkRustRoot = join(DEFAULT_SDK_ROOT, 'rust'), sdkGoRoot = join(DEFAULT_SDK_ROOT, 'go') } = {},
) {
  let wasmStat
  try {
    wasmStat = statSync(wasmDest)
  } catch {
    return `产物缺失：${wasmDest}`
  }
  // 源码面含两处 rust：端目录内 `rust/`（一般插件 / servers 工程自持 rust）+ 应用级
  // `../rust/`（file-transfer 双端同构：crate 收在 `apps/file-transfer/rust/{core,plugin}`，
  // 端目录只剩前端——只扫端目录会让它的 wasm 陈旧判据静默失效）。
  // 无应用级 rust 层的插件该目录缺失，`latestSourceMtime` 返回 0，不干扰判据。
  // Go 后端（issue #21 试点，ai-chatbox desktop/go）同判：`go/` 目录缺失 = 非 Go 应用，
  // 返回 0 不干扰；SDK 侧 go/（绑定生成 + 壳模块）变更同样改变 Go 产物编译面。
  // SDK rust 面：WIT / 权限表 / HostApp trait 任一变更都会改变所有插件的编译面，
  // 必须全量补建（2026-10-23：app:path 加入后旧插件 wasm 缺 path_register 导出）。
  const newestSrc = Math.max(
    latestSourceMtime(join(pluginRoot, 'rust')),
    latestSourceMtime(join(pluginRoot, '..', 'rust')),
    latestSourceMtime(join(pluginRoot, 'go')),
    latestSourceMtime(sdkRustRoot),
    latestSourceMtime(sdkGoRoot),
  )
  if (newestSrc > wasmStat.mtimeMs) return 'Rust 源码比产物新（需重建）'
  return null
}

/**
 * 目录下所有文件的最新 mtime（ms）；跳过构建产物目录（target/dist/node_modules），
 * 避免 cargo 增量产物 / vite 输出的 mtime 干扰源码新鲜度判断。
 */
function latestSourceMtime(root) {
  let latest = 0
  const skip = new Set(['target', 'dist', 'node_modules'])
  const stack = [root]
  while (stack.length) {
    const dir = stack.pop()
    let entries
    try {
      entries = readdirSync(dir, { withFileTypes: true })
    } catch {
      continue // 目录缺失/不可读：无源码，视为 0
    }
    for (const e of entries) {
      if (e.isDirectory()) {
        if (skip.has(e.name)) continue
        stack.push(join(dir, e.name))
      } else {
        try {
          const m = statSync(join(dir, e.name)).mtimeMs
          if (m > latest) latest = m
        } catch {
          // 单文件 stat 失败忽略
        }
      }
    }
  }
  return latest
}

// ==================== 预检各步 ====================

// ---- 可注入依赖的默认实现（不注入 = 生产行为；测试注入替身见 pluginPrecheck.test.ts） ----

/** 应用工程目录解析（按注册表条目的 slug/group） */
function defaultAppDirOf(slug, group) {
  return appDir(slug, 'desktop', { group })
}

/** 真实构建执行器：spawn `node scripts/build.js …`（与注入前行为逐参数一致） */
function defaultRunBuild(script, cwd) {
  return spawnSync(process.execPath, script, { cwd, stdio: 'inherit' })
}

/** 补建失败 fail-fast（测试注入记录器 / 抛错替身，不真杀测试进程） */
function defaultExit(code) {
  process.exit(code)
}

/**
 * 构建前按源码自动填充 / 校验 plugin.json（与 plugin-build.js 同一口径）。
 *
 * 增量路径不能省这一步：fresh 全量构建会走 plugin-build.js，而只重建变化半面
 * 直接调 app build.js；若源码新增命令 / 权限但源清单未同步，产物会缺声明。
 */
function defaultPrepareManifest(pluginRoot) {
  const { changed, report } = generateManifest(pluginRoot)
  if (changed) {
    console.log('[plugin-precheck] plugin.json 已根据源码自动填充:')
    for (const line of report) console.log(`  ${line}`)
  }
  const validation = validateManifest(pluginRoot)
  for (const warning of validation.warnings) console.warn(`[plugin-precheck] manifest ⚠ ${warning}`)
  if (validation.errors.length) {
    throw new Error(`plugin.json 校验失败（${validation.errors.length} 个错误）：${validation.errors.join('；')}`)
  }
}

// ==================== fresh：删旧 → 全量重建 ====================

/**
 * 删除旧插件产物目录（fresh 第一步）。
 *
 * 删的是**产物根下所有插件子目录**（不只注册表内）：注册表外的幽灵目录同样属于
 * 「旧产物」，反正紧接着只重建注册表内的，幽灵不会复活。两个根都清：
 *   - 源资源目录 `src-tauri/resources/plugins/desktop`；
 *   - tauri dev 运行时副本 `src-tauri/target/debug/resources/plugins/desktop`
 *     （`tauri dev` 只做增量复制，源目录删掉后副本里的旧文件仍会活着）。
 * 删不掉（宿主还在跑、文件被占用）就 fail-fast——带着旧产物继续构建等于自欺。
 */
export function cleanPluginArtifacts(deps = {}) {
  const {
    resourcesBase = RESOURCES_BASE,
    runtimeResourcesBase = RUNTIME_RESOURCES_BASE,
    removeDir = (target) => rmSync(target, { recursive: true, force: true }),
    exit = defaultExit,
  } = deps
  for (const base of [resourcesBase, runtimeResourcesBase]) {
    if (!existsSync(base)) continue
    for (const entry of readdirSync(base, { withFileTypes: true })) {
      if (!entry.isDirectory() || entry.name.startsWith('.')) continue
      const target = join(base, entry.name)
      try {
        removeDir(target)
        console.log(`[plugin-precheck] 已删除旧插件产物：${target}`)
      } catch (e) {
        console.error(`[plugin-precheck] ✗ 旧插件产物删除失败：${target}（${e.message}）`)
        console.error('[plugin-precheck]   通常是上次 dev 会话的宿主仍在运行，请先关闭它再重试')
        exit(1)
        return
      }
    }
  }
}

/**
 * 全量重建注册表内全部插件产物（fresh 第二步），走 `scripts/plugin-build.js --all`。
 *
 * 复用生产构建链而不是逐个调 `scripts/build.js`：plugin-build.js 是插件名单单一真源，
 * 构建前做 plugin.json 自动填充 + 校验，构建后清理退役目录——fresh 的「构建新的」
 * 与 `pnpm run plugins:build`（CI / release）走完全同一条链，不产生第二套口径。
 * 失败 fail-fast：宿主起来只会报加载失败。
 */
export function rebuildAllPluginArtifacts(deps = {}) {
  const {
    plugins = PLUGIN_WATCH_CMDS,
    desktopRoot = ROOT,
    runBuild = defaultRunBuild,
    exit = defaultExit,
  } = deps
  console.log(`[plugin-precheck] 全量重建 ${plugins.length} 个插件（删旧 → 构建新，走 plugins:build 同一条链）`)
  const res = runBuild(['scripts/plugin-build.js', '--all'], desktopRoot)
  if (res.status !== 0) {
    console.error('[plugin-precheck] ✗ 插件全量重建失败。请手动执行后重试：')
    console.error(`[plugin-precheck]   cd ${desktopRoot} && pnpm run plugins:build`)
    exit(res.status ?? 1)
  }
}

/**
 * 各插件 WASM 产物缺失或过期时串行补建一次。
 *
 * dev watch 只构建前端（见 PLUGIN_WATCH_CMDS 注释），WASM 靠一次性全量构建
 * 产出——资源目录里的旧产物不会被自动重建，会造成「新前端 + 旧 WASM」静默
 * 错配（历史事故：file-transfer 暂停按钮报 unsupported: transfer lifecycle
 * is plugin-store managed，见 .scratch/file-transfer-pause-concurrency）。
 * 这里在启动 watch 前检测：
 *   - resources/{id}/ 下 .wasm 缺失 → 补建
 *   - Rust 源码（插件 rust/ + 应用级 ../rust/ + SDK rust/）最新 mtime 晚于产物 → 补建
 *   - dist/index.js 已存在 → node scripts/build.js --rust-only（跳过 vite，最快路径）
 *   - 全新目录（dist 也没有）→ node scripts/build.js 全量构建一次（含前端），
 *     其后 watch 接管前端增量
 * 补建失败 fail-fast：宿主起来也只会报加载失败，早停并给手动指引更可排查。
 */
export function ensurePluginWasm(deps = {}) {
  const {
    plugins = PLUGIN_WATCH_CMDS,
    resourcesBase = RESOURCES_BASE,
    appDirOf = defaultAppDirOf,
    sdkRoot = DEFAULT_SDK_ROOT,
    runBuild = defaultRunBuild,
    exit = defaultExit,
  } = deps
  for (const { group, slug, id, wasmFile } of plugins) {
    if (!wasmFile) continue
    const pluginRoot = appDirOf(slug, group)
    const wasmDest = resolve(resourcesBase, id, basename(wasmFile))
    const reason = wasmStaleReason(pluginRoot, wasmDest, {
      sdkRustRoot: join(sdkRoot, 'rust'),
      sdkGoRoot: join(sdkRoot, 'go'),
    })
    if (!reason) continue

    console.warn(`[plugin-precheck] ⚠ 插件 ${slug} WASM 需要补建：${reason}`)
    const hasFrontend = existsSync(resolve(pluginRoot, 'dist', 'index.js'))
    // 必须 `--out <resourcesBase>` 直写宿主产物目录：apps 仓 build.js 默认只写
    // 仓内 `.build/plugins`（G2 设计），不经 `--out` 时 resources 里的旧 wasm 不会被
    // 更新（watch 只复制前端、不碰 wasm），宿主启动仍加载旧产物——「保证最新」
    // 正落在这一步（2026-10-23 修复：dev-run 原内联实现同样未带 --out）。
    const outArgs = ['--out', resourcesBase]
    const script = hasFrontend
      ? ['scripts/build.js', '--rust-only', ...outArgs]
      : ['scripts/build.js', ...outArgs]
    console.log(`[plugin-precheck] 自动补建 WASM（${hasFrontend ? '--rust-only' : '全量'}）：node ${script.join(' ')}`)
    const res = runBuild(script, pluginRoot)
    if (res.status !== 0) {
      console.error(`[plugin-precheck] ✗ WASM 补建失败（${slug}）。请手动执行后重试：`)
      console.error(`[plugin-precheck]   cd ${pluginRoot} && node scripts/build.js --out <宿主 resources/plugins/desktop>`)
      exit(res.status ?? 1)
    }
  }
}

/**
 * 各插件前端挂载包（`resources/<id>/index.js`）陈旧时**在宿主启动前**补建一次。
 *
 * 为什么必须赶在宿主启动前：插件 watch 的首次 `vite build` 若产出与 resources 里的
 * 字节不同，就会命中 `tauri dev` 的 file watch → 「Rebuilding application...」重启
 * app，用户看到的就是**前端加载两次**。`plugin-watch.js` 的内容感知复制只保证
 * 「字节相同不写」；字节真的不同（改了 app 源码直接起 dev）仍会重启一次。把它挪到
 * 宿主启动前重建，冷启动就稳定只有一次加载（dev-run.js 2026-10-17 引入；本模块
 * 2026-10-23 抽取后对裸 `tauri dev` 同样生效）。
 *
 * 判据与 WASM 补建同款：产物缺失，或前端源码 / 产物清单比产物新。
 */
export function ensurePluginFrontends(deps = {}) {
  const {
    plugins = PLUGIN_WATCH_CMDS,
    resourcesBase = RESOURCES_BASE,
    appDirOf = defaultAppDirOf,
    sdkRoot = DEFAULT_SDK_ROOT,
    runBuild = defaultRunBuild,
    exit = defaultExit,
  } = deps
  for (const { group, slug, id, skipWatch } of plugins) {
    // 只处理注册了运行时前端 watch 的插件：启动后的二次加载正是它们的首次构建
    // 触发宿主重启。无 watch 的 bedcode 不在运行期写 resources；它的前端由启动前
    // `ensurePluginBuilds` 按指纹补齐，不走这里。
    if (skipWatch) continue
    const pluginRoot = appDirOf(slug, group)
    const bundleDest = resolve(resourcesBase, id, 'index.js')
    const reason = frontendStaleReason(pluginRoot, bundleDest, { sdkSrcRoot: join(sdkRoot, 'src') })
    if (!reason) continue

    console.warn(`[plugin-precheck] ⚠ 插件 ${slug} 前端产物需要重建：${reason}`)
    console.log(`[plugin-precheck] 预重建前端挂载包（宿主启动前完成，避免启动后重启）：node scripts/build.js --frontend-only --out <resources>`)
    // 同样必须 `--out` 直写 resources：否则 resources 的 index.js 仍旧，宿主启动后
    // watch 首次复制（dist 字节不同）才会落盘 → tauri file watch 重启 → 前端加载两次。
    const res = runBuild(
      ['scripts/build.js', '--frontend-only', '--out', resourcesBase],
      pluginRoot,
    )
    if (res.status !== 0) {
      console.error(`[plugin-precheck] ✗ 前端产物重建失败（${slug}）。请手动执行后重试：`)
      console.error(`[plugin-precheck]   cd ${pluginRoot} && node scripts/build.js --frontend-only --out <宿主 resources/plugins/desktop>`)
      exit(res.status ?? 1)
    }
  }
}

/**
 * 增量构建：按内容指纹逐插件判断前端 / 后端是否需要重建。
 *
 * 判定顺序：
 *   1. 产物缺失 → 对应半面必建；
 *   2. 无缓存条目（首次启用增量 / 缓存被删）→ 保守重建一次，建立基线；
 *   3. 指纹变化 → 只重建变化的半面；
 *   4. 前后端都未变且产物在场 → 跳过。
 *
 * `skipWatch` 只关闭运行期前端 watch，不跳过启动前预检：前端仍按指纹判定并可用
 * `--frontend-only` 重建；后端需构建且 `dist/` 缺失时例外回退全量（与旧
 * ensurePluginWasm 的 WASM 补建一致）。
 *
 * 仅后端变化但应用 `dist/` 不在场时升级为全量构建：桌面 `build.js --rust-only`
 * 会清空产物目录并从 `dist/` 复制前端产物，缺 dist 时前端产物会丢失（部分插件直接失败）。
 *
 * 每次成功构建后立即写缓存，并对该插件的 `target/debug/resources` 运行时副本
 * 做一次删除：`tauri dev` 的资源复制是增量的，旧副本里的已删文件不会自动消失。
 */
export function ensurePluginBuilds(deps = {}) {
  const {
    plugins = PLUGIN_WATCH_CMDS,
    resourcesBase = RESOURCES_BASE,
    runtimeResourcesBase = RUNTIME_RESOURCES_BASE,
    appDirOf = defaultAppDirOf,
    hasApp = (slug, group) => hasAppDir(slug, 'desktop', { group }),
    sdkRoot = DEFAULT_SDK_ROOT,
    cacheFile = BUILD_CACHE_FILE,
    runBuild = defaultRunBuild,
    exit = defaultExit,
    fingerprintsFor = computePluginFingerprint,
    prepareManifest = defaultPrepareManifest,
    removeRuntimeCopy = (target) => rmSync(target, { recursive: true, force: true }),
  } = deps
  const cache = loadBuildCache(cacheFile)
  let built = 0
  let skipped = 0

  for (const { group, slug, id } of plugins) {
    if (!hasApp(slug, group)) {
      console.warn(`[plugin-precheck] ⚠ 应用目录不存在，跳过增量判定：${slug}`)
      continue
    }
    const pluginRoot = appDirOf(slug, group)

    let manifest
    try {
      manifest = JSON.parse(readFileSync(resolve(pluginRoot, 'plugin.json'), 'utf-8'))
    } catch (e) {
      console.error(`[plugin-precheck] ✗ 读取插件清单失败（${slug}）：${e.message}`)
      exit(1)
      return { built, skipped }
    }
    const hasBackend =
      Boolean(manifest.rustLibrary) &&
      (manifest.pluginType === undefined || manifest.pluginType === 'full' || manifest.pluginType === 'backend')
    const fingerprint = fingerprintsFor({ appRoot: pluginRoot, end: 'desktop', sdkRoot })
    const cached = cache.plugins?.[id]
    const frontendArtifact = resolve(resourcesBase, id, manifest.main || 'index.js')
    const backendArtifact = hasBackend ? resolve(resourcesBase, id, `${manifest.rustLibrary}.wasm`) : null

    // 前端预检对所有条目生效（含无 watch 的 bedcode）：skipWatch 只关闭运行期 watch，
    // 启动前仍应补齐前端产物——否则源码变了宿主却继续加载旧挂载包。
    const frontendReasons = []
    if (!existsSync(frontendArtifact)) frontendReasons.push('前端产物缺失')
    else if (!cached) frontendReasons.push('前端无构建基线')
    else if (cached.frontend !== fingerprint.frontend) frontendReasons.push('前端输入变化')

    const backendReasons = []
    if (hasBackend) {
      if (!existsSync(backendArtifact)) backendReasons.push('后端产物缺失')
      else if (!cached) backendReasons.push('后端无构建基线')
      else if (cached.backend !== fingerprint.backend) backendReasons.push('后端输入变化')
    }

    let frontendStale = frontendReasons.length > 0
    let backendStale = backendReasons.length > 0
    // 后端构建会清空产物目录并复制 dist 前端产物，缺 dist 时只能全量
    // （与旧 ensurePluginWasm 的「全新目录 → 全量一次」一致）。
    if (
      backendStale &&
      !frontendStale &&
      !existsSync(resolve(pluginRoot, 'dist', manifest.main || 'index.js'))
    ) {
      frontendStale = true
      frontendReasons.push('dist 缺失（后端构建需全量）')
    }

    if (!frontendStale && !backendStale) {
      console.log(`[plugin-precheck] ↷ 跳过 ${slug}（前端 / 后端输入均未变化）`)
      skipped++
      continue
    }

    // 只在确实需要构建时做清单自动填充 / 校验（跳过路径不承担全量扫描成本）
    try {
      prepareManifest(pluginRoot)
    } catch (e) {
      console.error(`[plugin-precheck] ✗ 插件清单准备失败（${slug}）：${e.message}`)
      exit(1)
      return { built, skipped }
    }

    const reasons = [...frontendReasons, ...backendReasons].join('；')
    console.log(`[plugin-precheck] ⚙ 重建 ${slug}（${reasons}）`)
    let script
    if (frontendStale && backendStale) {
      console.log(`[plugin-precheck]   范围：前端 + 后端（全量）`)
      script = ['scripts/build.js', '--out', resourcesBase]
    } else if (frontendStale) {
      console.log('[plugin-precheck]   范围：仅前端')
      script = ['scripts/build.js', '--frontend-only', '--out', resourcesBase]
    } else {
      console.log('[plugin-precheck]   范围：仅后端')
      script = ['scripts/build.js', '--rust-only', '--out', resourcesBase]
    }

    const res = runBuild(script, pluginRoot)
    if (res.status !== 0) {
      console.error(`[plugin-precheck] ✗ 插件构建失败（${slug}）。请手动执行后重试：`)
      console.error(`[plugin-precheck]   cd ${pluginRoot} && node scripts/build.js ${script.slice(1).join(' ')}`)
      exit(res.status ?? 1)
      return { built, skipped }
    }

    recordBuildCache(
      cache,
      id,
      fingerprintsFor({ appRoot: pluginRoot, end: 'desktop', sdkRoot }),
    )
    saveBuildCache(cacheFile, cache)
    const runtimeCopy = resolve(runtimeResourcesBase, id)
    if (existsSync(runtimeCopy)) {
      try {
        removeRuntimeCopy(runtimeCopy)
        console.log(`[plugin-precheck]   已移除旧运行时副本：${runtimeCopy}`)
      } catch (e) {
        console.warn(`[plugin-precheck]   ⚠ 旧运行时副本删除失败（下次启动可能仍加载旧文件）：${e.message}`)
      }
    }
    built++
  }

  console.log(`[plugin-precheck] 增量构建完成：重建 ${built} 个，跳过 ${skipped} 个`)
  return { built, skipped }
}

/**
 * 全量重建后刷新所有插件的构建缓存基线（下一次 dev 启动即可直接跳过）。
 */
export function refreshBuildCache(deps = {}) {
  const {
    plugins = PLUGIN_WATCH_CMDS,
    appDirOf = defaultAppDirOf,
    hasApp = (slug, group) => hasAppDir(slug, 'desktop', { group }),
    sdkRoot = DEFAULT_SDK_ROOT,
    cacheFile = BUILD_CACHE_FILE,
    fingerprintsFor = computePluginFingerprint,
  } = deps
  const cache = loadBuildCache(cacheFile)
  for (const { group, slug, id } of plugins) {
    if (!hasApp(slug, group)) continue
    const pluginRoot = appDirOf(slug, group)
    recordBuildCache(cache, id, fingerprintsFor({ appRoot: pluginRoot, end: 'desktop', sdkRoot }))
  }
  saveBuildCache(cacheFile, cache)
}

/**
 * 启动前把产物 `plugin.json` 的 `wasmHash` 基线对齐（内容不变则不写）。
 *
 * 为什么需要这一步：源清单按设计不带 `wasmHash`，产物清单带。若只在 watch 的
 * 首次复制里做「源字节 vs 产物字节」比较，两者永远不相等 → 每次冷启动都重写
 * `src-tauri/resources/.../plugin.json` → `tauri dev` 重启 app → 窗口出现、消失、
 * 再出现。`plugin-watch.js` 的 `copyManifestIfChanged` 已按「源清单 + wasm 摘要」
 * 预计算最终内容；这里在**宿主启动前**再对齐一次，把「摘要确实过期」这类合法写入
 * 也挪到窗口出现之前，冷启动零重启。
 *
 * 缺 wasm / 清单非法时不动文件（not-ready），交给 watch 原有的 fail-visible 预检。
 */
export function ensurePluginManifests(deps = {}) {
  const {
    plugins = PLUGIN_WATCH_CMDS,
    resourcesBase = RESOURCES_BASE,
    appDirOf = defaultAppDirOf,
    hasApp = (slug, group) => hasAppDir(slug, 'desktop', { group }),
    sync = syncArtifactManifest,
  } = deps
  for (const { group, slug, id, skipWatch } of plugins) {
    if (skipWatch || !hasApp(slug, group)) continue
    const artifactDir = resolve(resourcesBase, id)
    if (!existsSync(artifactDir)) continue
    let result
    try {
      result = sync(resolve(appDirOf(slug, group), 'plugin.json'), artifactDir)
    } catch (e) {
      // 同步只是把潜在写入提前，失败不该阻断宿主启动；留痕后交给 watch 原有的复制链报错
      console.warn(`[plugin-precheck] ⚠ 插件清单摘要同步失败（${id}）：${e.message}`)
      continue
    }
    if (result.written) {
      console.warn(`[plugin-precheck] 启动前同步插件清单摘要（避免启动后重启）：${id}`)
    } else if (result.reason === 'not-ready') {
      console.warn(
        `[plugin-precheck] ⚠ 插件清单摘要暂不可同步（${id}）：产物 wasm 缺失或清单非法，交给 watch 预检报错`,
      )
    }
  }
}

/**
 * 判断运行时副本是否缺失或落后于源产物（逐个文件比对，不比较目录本身）。
 *
 * 目标缺失、文件大小不同、mtime 相差超过 1 秒（容差用于跨文件系统的时间精度）都算陈旧。
 * 源侧已删文件不在判定范围内（退役目录由 pruneStalePluginDirs 清理）。
 */
function runtimeCopyIsStale(source, target) {
  if (!existsSync(target)) return true
  let stale = false
  const walk = (srcDir, destDir) => {
    if (stale) return
    for (const entry of readdirSync(srcDir, { withFileTypes: true })) {
      if (stale) return
      const srcPath = join(srcDir, entry.name)
      const destPath = join(destDir, entry.name)
      if (entry.isDirectory()) {
        walk(srcPath, destPath)
        continue
      }
      if (!entry.isFile()) continue
      if (!existsSync(destPath)) {
        stale = true
        return
      }
      const srcStat = statSync(srcPath)
      const destStat = statSync(destPath)
      if (srcStat.size !== destStat.size || Math.abs(srcStat.mtimeMs - destStat.mtimeMs) > 1000) {
        stale = true
      }
    }
  }
  walk(source, target)
  return stale
}

/** 整目录重铺运行时副本：先移除旧目录，避免源侧已删文件在副本里继续存活。 */
function defaultCopyRuntimeCopy(source, target) {
  rmSync(target, { recursive: true, force: true })
  cpSync(source, target, { recursive: true, preserveTimestamps: true })
}

/**
 * 校验并补齐 `tauri dev` 的运行时资源副本。
 *
 * 宿主在 dev 模式扫描 `target/debug/resources/plugins/desktop`，这份副本由 Cargo build
 * script 从 `src-tauri/resources/plugins/desktop` 复制。build script 的变更判据是逐文件
 * 登记的：资源目录为空时不会留下任何判据，此后产物写回源目录也不会再触发复制，宿主
 * 启动就扫描到空目录（前端表现为应用注册表为空）。预检是宿主启动前的确定性时机，
 * 这里按文件树比对，缺失或陈旧的插件目录整目录重铺，让该路径自愈。
 *
 * 不满足前提时跳过：全新 checkout 的 `target/debug` 尚不存在（Tauri 首次构建会完成
 * 复制）；宿主经 `WASMNEST_PLUGINS_DIR` 显式指定插件目录时不读取运行时副本。
 */
export function ensureRuntimeCopies(deps = {}) {
  const {
    plugins = PLUGIN_WATCH_CMDS,
    resourcesBase = RESOURCES_BASE,
    runtimeResourcesBase = RUNTIME_RESOURCES_BASE,
    appDirOf = defaultAppDirOf,
    hasApp = (slug, group) => hasAppDir(slug, 'desktop', { group }),
    pluginsDirFromEnv = process.env.WASMNEST_PLUGINS_DIR,
    copyDir = defaultCopyRuntimeCopy,
    log = console,
    exit = defaultExit,
  } = deps
  if (pluginsDirFromEnv && pluginsDirFromEnv.trim() !== '') return { synced: 0 }
  if (!existsSync(runtimeResourcesBase)) return { synced: 0 }

  let synced = 0
  for (const { group, slug, id } of plugins) {
    if (!hasApp(slug, group)) continue
    const source = resolve(resourcesBase, id)
    // 源产物不存在表示本轮没有该插件（构建失败已在更早步骤 fail-fast）；不制造空副本
    if (!existsSync(source)) continue
    const target = resolve(runtimeResourcesBase, id)
    if (!runtimeCopyIsStale(source, target)) continue
    try {
      copyDir(source, target)
      synced++
      log.warn(`[plugin-precheck] 已补齐 tauri dev 运行时副本：${target}`)
    } catch (e) {
      log.error(`[plugin-precheck] ✗ 运行时副本补齐失败：${target}（${e.message}）`)
      log.error('[plugin-precheck]   宿主会扫描到空或过期的插件目录，请检查目录权限后重试')
      exit(1)
      return { synced }
    }
  }
  if (synced > 0) {
    log.log(`[plugin-precheck] 运行时副本补齐完成：${synced} 个插件`)
  }
  return { synced }
}

// ==================== 统一入口 ====================

/**
 * 跑完整插件产物预检。
 *
 * - 默认（`fingerprint !== false`）：内容指纹增量构建（只重建变化的前端 / 后端）；
 * - `fingerprint: false`：旧 mtime 陈旧补齐路径（`--reuse` 兼容）；
 * - `fresh: true`：删旧产物 + 全量重建，并刷新构建缓存基线。
 *
 * 收尾固定执行清单基线与退役产物清理。幂等：产物全部最新时无副作用，秒过。
 * `deps` 透传给各步（生产不注入 = 真实注册表 / 真实构建；测试注入替身后可在
 * 临时目录上断言各步行为与顺序，见 pluginPrecheck.test.ts）。
 */
export function runPluginPrecheck({ fresh = false, fingerprint = true, ...deps } = {}) {
  if (fresh) {
    cleanPluginArtifacts(deps)
    rebuildAllPluginArtifacts(deps)
    refreshBuildCache(deps)
  } else if (fingerprint) {
    ensurePluginBuilds(deps)
  } else {
    ensurePluginWasm(deps)
    ensurePluginFrontends(deps)
  }
  ensurePluginManifests(deps)
  pruneStalePluginDirs(deps)
  ensureRuntimeCopies(deps)
  return PLUGIN_WATCH_CMDS.map(({ group, slug, id }) => ({ group, slug, id }))
}

// ==================== CLI 直执行（tauri.conf.json beforeDevCommand） ====================

/** 跨进程「本次 dev 已做过插件产物更新」标记（dev-run.js 写进宿主子进程 env） */
export const PRECHECK_DONE_ENV = 'WASMNEST_PLUGIN_PRECHECK_DONE'
/** 显式退回陈旧补齐（不读内容指纹）的 env 开关 */
export const PRECHECK_REUSE_ENV = 'WASMNEST_PLUGIN_PRECHECK_REUSE'

if (process.argv[1] && resolve(process.argv[1]) === __filename) {
  // 默认增量：按构建输入内容指纹只重建变化的应用（2026-12-01 用户裁决）。
  // --fresh 强制删旧产物 + 全量重建；--reuse / REUSE_ENV 退回 mtime 陈旧补齐。
  // dev-run 已完成本轮构建时（DONE_ENV），这里仍做一次增量复核（幂等，命中缓存秒过）。
  const reuse = process.argv.includes('--reuse') || process.env[PRECHECK_REUSE_ENV] === '1'
  const done = process.env[PRECHECK_DONE_ENV] === '1'
  // --reuse / 上一阶段已完成（done）优先：与 dev-run.js 的 `--fresh && !--reuse`
  // 口径一致，避免日志说「跳过指纹」而实际又做一遍全量重建。
  const fresh = !reuse && !done && process.argv.includes('--fresh')
  if (done) {
    console.log('[plugin-precheck] dev-run 已完成插件产物更新，这里做增量复核')
  } else if (reuse) {
    console.log('[plugin-precheck] --reuse / WASMNEST_PLUGIN_PRECHECK_REUSE=1：跳过内容指纹判定，只补 mtime 陈旧产物')
  } else if (fresh) {
    console.log('[plugin-precheck] --fresh：删旧产物 + 全量重建')
  }
  runPluginPrecheck({ fresh, fingerprint: !reuse })
  console.log(
    fresh
      ? '[plugin-precheck] 插件产物已删旧重建（全部为当前源码构建产物）'
      : reuse
        ? '[plugin-precheck] 插件产物预检完成（mtime 陈旧补齐）'
        : '[plugin-precheck] 插件产物增量预检完成（仅重建有变更的应用）',
  )
}
