#!/usr/bin/env node
/**
 * 移动端 Kotlin / Android 构建输入预检（本地 dev / build 前）
 *
 * 目标：保证本地 dev 与 build 使用的 Kotlin / Android 配置来自当前源码，而不是
 * Gradle 上次构建留下的旧中间产物。
 *
 * 做法：按文件内容计算指纹（不依赖 mtime），与上一次预检记录的基线比对：
 *   - 未变化：不清理，保留 Gradle 增量构建；
 *   - 有变化：删除 `app/build`、根 `build`、`buildSrc/build`，强制下一轮 Gradle
 *     按当前 Kotlin / Manifest / Gradle 配置重新编译；
 *   - 首次无缓存：保守清理一次并建立基线。
 *
 * 覆盖输入：
 *   - `src-tauri/gen/android` 下的 Kotlin / Java、Gradle 脚本、Manifest、res、wrapper；
 *   - `src-tauri/tauri.conf.json`、`src-tauri/tauri.android.conf.json`、`src-tauri/capabilities`。
 * 不覆盖：`app/src/main/assets`（插件构建输出）、`jniLibs`（构建生成）、`build` / `.gradle`
 * 产物、`local.properties`（本机路径）。
 *
 * 缓存：`<mobileRoot>/.wasmnest-android-build-cache.json`（已 gitignore）。
 *
 * 用法：
 *   node scripts/android-precheck.mjs             # 检查并按需清理 + 写缓存
 *   node scripts/android-precheck.mjs --dry-run   # 只检查，不清理
 */
import { createHash } from 'node:crypto'
import {
  existsSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const __filename = fileURLToPath(import.meta.url)
const __dirname = dirname(__filename)

export const MOBILE_ROOT = resolve(__dirname, '..')
const CACHE_VERSION = 1
const ANDROID_ROOT = 'src-tauri/gen/android'
const EXTRA_INPUTS = [
  'src-tauri/tauri.conf.json',
  'src-tauri/tauri.android.conf.json',
  'src-tauri/capabilities',
]
const SKIP_DIR_NAMES = new Set([
  'build',
  '.gradle',
  'assets',
  'jniLibs',
  '.cxx',
  '.externalNativeBuild',
])
const SKIP_FILE_NAMES = new Set([
  'local.properties',
  'tauri.properties',
  'tauri.build.gradle.kts',
  'tauri.settings.gradle',
])

function sha256File(file) {
  return createHash('sha256').update(readFileSync(file)).digest('hex')
}

function toPosix(path) {
  return path.split('\\').join('/')
}

function walk(absRoot, relRoot, files) {
  for (const entry of readdirSync(absRoot, { withFileTypes: true })) {
    if (entry.isSymbolicLink()) continue
    const rel = relRoot ? `${relRoot}/${entry.name}` : entry.name
    if (entry.isDirectory()) {
      if (SKIP_DIR_NAMES.has(entry.name)) continue
      walk(join(absRoot, entry.name), rel, files)
    } else if (entry.isFile()) {
      if (SKIP_FILE_NAMES.has(entry.name)) continue
      files[toPosix(rel)] = sha256File(join(absRoot, entry.name))
    }
  }
}

/**
 * 收集当前 Kotlin / Android 构建输入的内容哈希。
 *
 * @param {string} [mobileRoot]
 * @returns {Record<string, string>} 相对 mobileRoot 的路径 → sha256
 */
export function collectAndroidInputs(mobileRoot = MOBILE_ROOT) {
  const files = {}
  const androidRoot = join(mobileRoot, ANDROID_ROOT)
  if (existsSync(androidRoot)) walk(androidRoot, ANDROID_ROOT, files)

  for (const rel of EXTRA_INPUTS) {
    const abs = join(mobileRoot, rel)
    if (!existsSync(abs)) continue
    const stat = statSync(abs)
    if (stat.isDirectory()) walk(abs, rel, files)
    else if (stat.isFile()) files[toPosix(rel)] = sha256File(abs)
  }
  return files
}

/**
 * 返回两份输入哈希之间的差异文件（新增 / 删除 / 内容变化）。
 *
 * @param {Record<string, string>} [previous]
 * @param {Record<string, string>} [current]
 * @returns {string[]}
 */
export function diffAndroidInputs(previous = {}, current = {}) {
  const keys = new Set([...Object.keys(previous), ...Object.keys(current)])
  const changed = []
  for (const key of [...keys].sort()) {
    if (previous[key] !== current[key]) changed.push(key)
  }
  return changed
}

/**
 * 删除 Gradle 构建产物，保留源码 / 配置 / assets / jniLibs。
 *
 * @param {string} [mobileRoot]
 * @returns {string[]} 被删除的相对路径
 */
export function cleanAndroidBuildOutputs(mobileRoot = MOBILE_ROOT) {
  const targets = [
    'src-tauri/gen/android/app/build',
    'src-tauri/gen/android/build',
    'src-tauri/gen/android/buildSrc/build',
  ]
  const removed = []
  for (const rel of targets) {
    const abs = join(mobileRoot, rel)
    if (!existsSync(abs)) continue
    rmSync(abs, { recursive: true, force: true })
    removed.push(rel)
  }
  return removed
}

function readCache(file) {
  try {
    return JSON.parse(readFileSync(file, 'utf-8'))
  } catch {
    return null
  }
}

function writeCache(file, files) {
  mkdirSync(dirname(file), { recursive: true })
  writeFileSync(file, `${JSON.stringify({ version: CACHE_VERSION, files }, null, 2)}\n`)
}

/**
 * 执行 Kotlin / Android 构建输入预检。
 *
 * @param {{
 *   mobileRoot?: string,
 *   cacheFile?: string,
 *   dryRun?: boolean,
 *   logger?: Pick<Console, 'log'>,
 * }} [options]
 */
export function runAndroidPrecheck({
  mobileRoot = MOBILE_ROOT,
  cacheFile = join(mobileRoot, '.wasmnest-android-build-cache.json'),
  dryRun = false,
  logger = console,
} = {}) {
  const current = collectAndroidInputs(mobileRoot)
  const cache = readCache(cacheFile)
  const hasCache =
    cache?.version === CACHE_VERSION && cache.files && typeof cache.files === 'object'
  const changed = hasCache ? diffAndroidInputs(cache.files, current) : []

  if (hasCache && changed.length === 0) {
    logger.log('[android-precheck] Kotlin / Android 配置无变化，跳过 Gradle 清理')
    return { changed, cleaned: false, firstRun: false }
  }

  const items = hasCache ? changed : ['（首次构建，无指纹基线）']
  logger.log(`[android-precheck] 检测到 Kotlin / Android 配置变化（${items.length} 项）：`)
  for (const item of items.slice(0, 20)) logger.log(`  - ${item}`)
  if (items.length > 20) logger.log(`  ... 另 ${items.length - 20} 项`)

  if (dryRun) {
    logger.log('[android-precheck] --dry-run：仅检查，不清理')
    return { changed: items, cleaned: false, firstRun: !hasCache }
  }

  const removed = cleanAndroidBuildOutputs(mobileRoot)
  writeCache(cacheFile, current)
  logger.log(
    removed.length > 0
      ? `[android-precheck] 已清理 Gradle 构建产物：${removed.join('、')}`
      : '[android-precheck] 没有需要清理的 Gradle 构建产物',
  )
  logger.log('[android-precheck] 下一轮 Gradle 构建将按当前 Kotlin / Android 配置重新编译')
  return { changed: items, cleaned: removed.length > 0, firstRun: !hasCache }
}

if (process.argv[1] && resolve(process.argv[1]) === __filename) {
  if (process.env.WASMNEST_ANDROID_PRECHECK_DONE === '1') {
    console.log('[android-precheck] dev-run 已完成 Kotlin / Android 配置预检，这里跳过重复检查')
  } else {
    try {
      runAndroidPrecheck({ dryRun: process.argv.includes('--dry-run') })
    } catch (err) {
      console.error(`[android-precheck] ✗ ${err.message}`)
      process.exit(1)
    }
  }
}
