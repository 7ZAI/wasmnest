import { describe, it, expect, beforeEach, afterEach } from 'vitest'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { planPluginBuilds } from '../../../scripts/lib/incremental-build.mjs'
import {
  computePluginFingerprint,
  emptyBuildCache,
  recordBuildCache,
  saveBuildCache,
} from '../../../../scripts/build-fingerprint.mjs'

/**
 * 移动端增量构建规划行为锁：
 * - 无缓存 / 产物缺失 → 对应半面需要构建
 * - 指纹一致且产物在场 → skip
 * - 仅前端 / 仅后端变化 → 对应半面单独重建
 * - force（--fresh）→ 两边都重建；rustOnly → 只重建后端
 * - 仅后端变化但 dist 缺失 → 升级为全量
 */
let root: string
let appRoot: string
let sdkRoot: string
let desktopSdkRoot: string
let resourcesDir: string
let cacheFile: string

beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), 'wasmnest-mobile-plan-'))
  appRoot = join(root, 'apps', 'demo', 'mobile')
  sdkRoot = join(root, 'sdk-mobile')
  desktopSdkRoot = join(root, 'sdk-desktop')
  resourcesDir = join(root, 'resources')
  cacheFile = join(root, '.wasmnest-build-cache.json')
  mkdirSync(join(appRoot, 'src'), { recursive: true })
  mkdirSync(join(appRoot, 'rust', 'src'), { recursive: true })
  mkdirSync(join(appRoot, 'dist'), { recursive: true })
  mkdirSync(join(sdkRoot, 'src'), { recursive: true })
  mkdirSync(join(sdkRoot, 'rust', 'src'), { recursive: true })
  mkdirSync(join(desktopSdkRoot, 'rust', 'src'), { recursive: true })
  writeFileSync(join(appRoot, 'package.json'), '{"name":"demo"}\n')
  writeFileSync(
    join(appRoot, 'plugin.json'),
    '{"id":"com.example.demo","pluginType":"full","rustLibrary":"demo_plugin"}\n',
  )
  writeFileSync(join(appRoot, 'src', 'main.ts'), 'console.log(1)\n')
  writeFileSync(join(appRoot, 'rust', 'src', 'lib.rs'), 'pub fn a() {}\n')
  writeFileSync(join(appRoot, 'dist', 'index.js'), 'dist\n')
  writeFileSync(join(sdkRoot, 'src', 'index.ts'), 'export {}\n')
  writeFileSync(join(sdkRoot, 'rust', 'src', 'lib.rs'), 'pub fn sdk() {}\n')
  writeFileSync(join(desktopSdkRoot, 'rust', 'src', 'lib.rs'), 'pub fn desktop_sdk() {}\n')
})

afterEach(() => {
  rmSync(root, { recursive: true, force: true })
})

function candidate() {
  return {
    group: 'apps',
    name: 'demo',
    pluginRoot: appRoot,
    manifest: {
      id: 'com.example.demo',
      pluginType: 'full',
      rustLibrary: 'demo_plugin',
    },
  }
}

function plan(options: Record<string, unknown> = {}) {
  return planPluginBuilds({
    candidates: [candidate()],
    resourcesDir,
    cacheFile,
    sdkRoot,
    desktopSdkRoot,
    ...options,
  })
}

function fingerprint() {
  return computePluginFingerprint({
    appRoot,
    end: 'mobile',
    sdkRoot,
    desktopSdkRoot,
    debug: false,
  })
}

function writeArtifacts() {
  const dir = join(resourcesDir, 'com.example.demo')
  mkdirSync(dir, { recursive: true })
  writeFileSync(join(dir, 'index.js'), 'bundle')
  writeFileSync(join(dir, 'demo_plugin.wasm'), 'wasm')
}

function seedCache() {
  const cache = emptyBuildCache()
  recordBuildCache(cache, 'com.example.demo', fingerprint())
  saveBuildCache(cacheFile, cache)
  writeArtifacts()
}

describe('planPluginBuilds', () => {
  it('无缓存 → 前端 + 后端都构建', () => {
    const { plans } = plan()
    expect(plans[0]).toMatchObject({ needsFrontend: true, needsBackend: true, skip: false })
  })

  it('指纹一致且产物在场 → skip', () => {
    seedCache()
    const { plans } = plan()
    expect(plans[0]).toMatchObject({ needsFrontend: false, needsBackend: false, skip: true })
  })

  it('仅前端变化 → 只重建前端', () => {
    seedCache()
    writeFileSync(join(appRoot, 'src', 'main.ts'), 'console.log(2)\n')
    const { plans } = plan()
    expect(plans[0]).toMatchObject({ needsFrontend: true, needsBackend: false, skip: false })
  })

  it('仅后端变化 → 只重建后端', () => {
    seedCache()
    writeFileSync(join(appRoot, 'rust', 'src', 'lib.rs'), 'pub fn b() {}\n')
    const { plans } = plan()
    expect(plans[0]).toMatchObject({ needsFrontend: false, needsBackend: true, skip: false })
  })

  it('后端变化但 dist 缺失 → 升级为全量', () => {
    seedCache()
    rmSync(join(appRoot, 'dist'), { recursive: true, force: true })
    writeFileSync(join(appRoot, 'rust', 'src', 'lib.rs'), 'pub fn b() {}\n')
    const { plans } = plan()
    expect(plans[0]).toMatchObject({ needsFrontend: true, needsBackend: true })
  })

  it('force（--fresh）→ 两边都重建；rustOnly → 只重建后端；force 不丢既有缓存条目', () => {
    seedCache()
    const forced = plan({ force: true })
    expect(forced.plans[0]).toMatchObject({
      needsFrontend: true,
      needsBackend: true,
    })
    expect(forced.cache.plugins['com.example.demo']).toBeDefined()
    expect(plan({ rustOnly: true }).plans[0]).toMatchObject({
      needsFrontend: false,
      needsBackend: true,
    })
  })
})
