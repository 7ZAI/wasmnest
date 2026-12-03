#!/usr/bin/env node
/**
 * 构建输入指纹与增量构建缓存（桌面 / 移动 dev 共用）
 *
 * 目的：dev 启动时以「内容指纹」判断某个 wasm 应用的构建输入是否真的变化——
 * 前端与后端分开算：前端指纹覆盖应用前端源码 / 打包配置 / SDK 前端源码；后端
 * 指纹覆盖应用 Rust/Go 源码与 SDK Rust/Go/组件化工具。两者一致且产物在场时
 * 跳过对应构建；任一变化才重建对应半面。
 *
 * 缓存落端目录 `.wasmnest-build-cache.json`（gitignore）：记录每个插件上一次
 * **成功构建后**的输入指纹。首次没有缓存时会保守重建一次，建立基线后才进入跳过
 * 路径。
 *
 * 判据只读文件内容，不依赖 mtime：`touch` 不会触发重建，改完又改回原文也不会。
 */
import { createHash } from 'node:crypto'
import {
  existsSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  renameSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs'
import { dirname, join, resolve } from 'node:path'

export const BUILD_CACHE_VERSION = 1

/** 构建产物 / 依赖目录：任何一层出现都不得计入源码指纹 */
const DEFAULT_SKIP_DIRS = new Set([
  'node_modules',
  'dist',
  'target',
  '.build',
  '.git',
  '.dev-host',
  '.vite',
  'coverage',
  '.turbo',
  'gen',
])


function readJsonIfExists(path) {
  try {
    return JSON.parse(readFileSync(path, 'utf-8'))
  } catch {
    return null
  }
}

function updateFileHash(hash, label, path) {
  let stat
  try {
    stat = statSync(path)
  } catch {
    return
  }
  if (!stat.isFile()) return
  hash.update(`${label}\0${stat.size}\0`)
  hash.update(readFileSync(path))
  hash.update('\0')
}

function walkIntoHash(hash, label, root, { skipDirs, skipTop, depth = 0 }) {
  let entries
  try {
    entries = readdirSync(root, { withFileTypes: true })
  } catch {
    return
  }
  entries.sort((a, b) => a.name.localeCompare(b.name))
  for (const entry of entries) {
    if (entry.isDirectory()) {
      if (skipDirs.has(entry.name)) continue
      if (depth === 0 && skipTop?.includes(entry.name)) continue
      walkIntoHash(hash, `${label}/${entry.name}`, join(root, entry.name), {
        skipDirs,
        skipTop,
        depth: depth + 1,
      })
    } else if (entry.isFile()) {
      updateFileHash(hash, `${label}/${entry.name}`, join(root, entry.name))
    }
  }
}

/**
 * 对一组路径计算确定性 sha256。
 *
 * @param {Array<{label: string, path: string, skipTop?: string[]}>} inputs
 * @param {{salt?: string, skipDirs?: Set<string>}} [options]
 * @returns {string}
 */
export function hashBuildInputs(inputs, { salt = '', skipDirs = DEFAULT_SKIP_DIRS } = {}) {
  const hash = createHash('sha256')
  hash.update(`salt:${salt}\0`)
  const sorted = [...inputs].sort((a, b) => a.label.localeCompare(b.label))
  for (const input of sorted) {
    const abs = resolve(input.path)
    if (!existsSync(abs)) continue
    let stat
    try {
      stat = statSync(abs)
    } catch {
      continue
    }
    if (stat.isFile()) {
      updateFileHash(hash, input.label, abs)
    } else if (stat.isDirectory()) {
      walkIntoHash(hash, input.label, abs, {
        skipDirs,
        skipTop: input.skipTop,
      })
    }
  }
  return hash.digest('hex')
}

/**
 * 计算单个插件工程的前端 / 后端构建输入指纹。
 *
 * 前端：应用工程根（排除 rust / go / 产物目录）+ 应用级 `shared/`（若存在，
 *      如 servers/assistant/shared 经 vite alias 参与构建）+ SDK 前端源码 / dist / bin；
 * 后端：应用自有 rust、应用级 ../rust、Go、构建脚本 + 对应端 SDK rust/go/组件化工具。
 * `WASMNEST_PLUGIN_DEBUG` 只影响 Rust wasm profile，参与后端指纹。
 *
 * @param {{appRoot: string, end: 'desktop'|'mobile', sdkRoot: string, desktopSdkRoot?: string, debug?: boolean}} options
 */
export function computePluginFingerprint({
  appRoot,
  end,
  sdkRoot,
  desktopSdkRoot = sdkRoot,
  debug = Boolean(process.env.WASMNEST_PLUGIN_DEBUG),
}) {
  const parentRoot = resolve(appRoot, '..')
  const pkg = readJsonIfExists(join(appRoot, 'package.json'))
  const sharedRustManifest = pkg?.wasmnest?.sharedRustManifest ?? null

  const frontendInputs = [
    { label: 'app', path: appRoot, skipTop: ['rust', 'go'] },
  ]
  // 应用级共享前端（如 servers/assistant/shared）在本端 vite root 之外、经 alias
  // 参与构建。不纳入指纹会让改共享组件 / 会话核后，启动预检误判「前端未变化」并
  // 继续加载旧挂载包。
  const sharedRoot = join(parentRoot, 'shared')
  if (existsSync(sharedRoot)) frontendInputs.push({ label: 'shared', path: sharedRoot })
  frontendInputs.push(
    { label: 'sdk-src', path: join(sdkRoot, 'src') },
    { label: 'sdk-dist', path: join(sdkRoot, 'dist') },
    { label: 'sdk-bin', path: join(sdkRoot, 'bin') },
    { label: 'sdk-package', path: join(sdkRoot, 'package.json') },
  )
  const frontend = hashBuildInputs(frontendInputs)

  const backendInputs = [
    { label: 'app-rust', path: join(appRoot, 'rust') },
    { label: 'parent-rust', path: join(parentRoot, 'rust') },
    { label: 'app-go', path: join(appRoot, 'go') },
    { label: 'parent-go', path: join(parentRoot, 'go') },
    { label: 'app-scripts', path: join(appRoot, 'scripts') },
    { label: 'sdk-bin', path: join(sdkRoot, 'bin') },
  ]
  if (end === 'desktop') {
    backendInputs.push(
      { label: 'sdk-rust', path: join(sdkRoot, 'rust') },
      { label: 'sdk-rust-macros', path: join(sdkRoot, 'rust-macros') },
      { label: 'sdk-go', path: join(sdkRoot, 'go') },
      { label: 'sdk-componentize', path: join(sdkRoot, 'tools', 'componentize') },
    )
  } else {
    backendInputs.push(
      { label: 'sdk-rust', path: join(sdkRoot, 'rust') },
      { label: 'desktop-sdk-rust', path: join(desktopSdkRoot, 'rust') },
      { label: 'desktop-sdk-rust-macros', path: join(desktopSdkRoot, 'rust-macros') },
      { label: 'desktop-sdk-componentize', path: join(desktopSdkRoot, 'tools', 'componentize') },
    )
  }
  const backend = hashBuildInputs(backendInputs, {
    salt: `mode:${debug ? 'debug' : 'release'}\nshared:${sharedRustManifest ?? ''}`,
  })

  return { frontend, backend }
}

export function emptyBuildCache() {
  return { version: BUILD_CACHE_VERSION, plugins: {} }
}

/** 读取缓存；缺失 / 损坏 / 版本不符时返回空缓存（等价于首次构建） */
export function loadBuildCache(filePath) {
  const data = readJsonIfExists(filePath)
  if (
    !data ||
    data.version !== BUILD_CACHE_VERSION ||
    typeof data.plugins !== 'object' ||
    !data.plugins
  ) {
    return emptyBuildCache()
  }
  return { version: BUILD_CACHE_VERSION, plugins: { ...data.plugins } }
}

/** 原子写缓存（临时文件 + rename），避免构建中断留下半份 JSON */
export function saveBuildCache(filePath, cache) {
  mkdirSync(dirname(filePath), { recursive: true })
  const plugins = Object.fromEntries(
    Object.entries(cache.plugins ?? {}).sort(([a], [b]) => a.localeCompare(b)),
  )
  const payload = JSON.stringify({ version: BUILD_CACHE_VERSION, plugins }, null, 2) + '\n'
  const tmp = `${filePath}.${process.pid}.tmp`
  writeFileSync(tmp, payload)
  try {
    renameSync(tmp, filePath)
  } catch {
    // Windows 上目标已存在时 rename 可能失败：先删再换
    rmSync(filePath, { force: true })
    renameSync(tmp, filePath)
  }
}

/** 记录一次成功构建后的输入指纹 */
export function recordBuildCache(cache, pluginId, fingerprint, now = new Date()) {
  cache.plugins[pluginId] = {
    frontend: fingerprint.frontend,
    backend: fingerprint.backend,
    builtAt: now.toISOString(),
  }
  return cache
}

/** 判断缓存条目是否与当前指纹一致（缓存缺失即不一致） */
export function cacheMatches(cache, pluginId, fingerprint) {
  const entry = cache.plugins?.[pluginId]
  return Boolean(
    entry && entry.frontend === fingerprint.frontend && entry.backend === fingerprint.backend,
  )
}
