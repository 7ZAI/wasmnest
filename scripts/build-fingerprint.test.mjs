/**
 * build-fingerprint 行为契约测试（node --test，零依赖）
 *
 * 覆盖：
 * - C-001：同内容 + 不同 mtime → 指纹一致（touch 不算修改）
 * - C-002：内容变化 → 指纹变化（即使 mtime 未变）
 * - C-003：node_modules / dist / target / .build 不计入指纹
 * - C-004：前端与后端指纹分离：改前端不影响后端，改 rust 不影响前端
 * - C-005：共享 rust 声明（应用级 ../rust）计入后端指纹
 * - C-006：缓存读写原子、损坏缓存回退空缓存、cacheMatches 命中/未命中
 * - C-007：WASMNEST_PLUGIN_DEBUG 只改变后端指纹
 * - C-008：应用级 ../shared 前端改动计入前端指纹、不计入后端
 */
import { describe, it, beforeEach, afterEach } from 'node:test'
import assert from 'node:assert/strict'
import { mkdirSync, mkdtempSync, rmSync, utimesSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import {
  cacheMatches,
  computePluginFingerprint,
  emptyBuildCache,
  hashBuildInputs,
  loadBuildCache,
  recordBuildCache,
  saveBuildCache,
} from './build-fingerprint.mjs'

let root
let appRoot
let sdkRoot

beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), 'wasmnest-fp-'))
  appRoot = join(root, 'apps', 'demo', 'desktop')
  sdkRoot = join(root, 'sdk')
  mkdirSync(join(appRoot, 'src'), { recursive: true })
  mkdirSync(join(appRoot, 'rust', 'src'), { recursive: true })
  mkdirSync(join(sdkRoot, 'src'), { recursive: true })
  mkdirSync(join(sdkRoot, 'rust', 'src'), { recursive: true })
  writeFileSync(join(appRoot, 'package.json'), JSON.stringify({ name: 'demo' }))
  writeFileSync(join(appRoot, 'plugin.json'), '{"id":"com.example.demo"}\n')
  writeFileSync(join(appRoot, 'src', 'main.ts'), 'console.log(1)\n')
  writeFileSync(join(appRoot, 'rust', 'src', 'lib.rs'), 'pub fn a() {}\n')
  writeFileSync(join(sdkRoot, 'src', 'index.ts'), 'export {}\n')
  writeFileSync(join(sdkRoot, 'rust', 'src', 'lib.rs'), 'pub fn sdk() {}\n')
})

afterEach(() => {
  rmSync(root, { recursive: true, force: true })
})

function fp(extra = {}) {
  return computePluginFingerprint({
    appRoot,
    end: 'desktop',
    sdkRoot,
    desktopSdkRoot: sdkRoot,
    debug: false,
    ...extra,
  })
}

describe('hashBuildInputs', () => {
  it('C-001 内容相同、mtime 不同 → 指纹一致', () => {
    const a = hashBuildInputs([{ label: 'app', path: appRoot }])
    const newTime = new Date('2099-01-01T00:00:00Z')
    utimesSync(join(appRoot, 'src', 'main.ts'), newTime, newTime)
    const b = hashBuildInputs([{ label: 'app', path: appRoot }])
    assert.equal(a, b)
  })

  it('C-002 内容变化（mtime 不变）→ 指纹变化', () => {
    const a = hashBuildInputs([{ label: 'app', path: appRoot }])
    writeFileSync(join(appRoot, 'src', 'main.ts'), 'console.log(2)\n')
    const b = hashBuildInputs([{ label: 'app', path: appRoot }])
    assert.notEqual(a, b)
  })

  it('C-003 node_modules / dist / target / .build 不计入指纹', () => {
    const before = hashBuildInputs([{ label: 'app', path: appRoot }])
    for (const dir of ['node_modules', 'dist', 'target', '.build']) {
      mkdirSync(join(appRoot, dir), { recursive: true })
      writeFileSync(join(appRoot, dir, 'generated.js'), 'generated\n')
    }
    const after = hashBuildInputs([{ label: 'app', path: appRoot }])
    assert.equal(before, after)
  })
})

describe('computePluginFingerprint', () => {
  it('C-004 前端 / 后端指纹分离', () => {
    const base = fp()
    writeFileSync(join(appRoot, 'src', 'main.ts'), 'console.log(2)\n')
    const frontendChanged = fp()
    assert.notEqual(base.frontend, frontendChanged.frontend)
    assert.equal(base.backend, frontendChanged.backend)

    writeFileSync(join(appRoot, 'rust', 'src', 'lib.rs'), 'pub fn b() {}\n')
    const backendChanged = fp()
    assert.notEqual(frontendChanged.backend, backendChanged.backend)
    assert.equal(frontendChanged.frontend, backendChanged.frontend)
  })

  it('C-005 共享 rust 声明：应用级 ../rust 计入后端指纹', () => {
    mkdirSync(join(appRoot, '..', 'rust', 'plugin'), { recursive: true })
    writeFileSync(join(appRoot, '..', 'rust', 'plugin', 'Cargo.toml'), '[package]\nname="shared"\n')
    writeFileSync(
      join(appRoot, 'package.json'),
      JSON.stringify({
        name: 'demo',
        wasmnest: { sharedRustManifest: '../rust/plugin/Cargo.toml' },
      }),
    )
    const base = fp()
    writeFileSync(
      join(appRoot, '..', 'rust', 'plugin', 'Cargo.toml'),
      '[package]\nname="shared2"\n',
    )
    const changed = fp()
    assert.notEqual(base.backend, changed.backend)
    assert.equal(base.frontend, changed.frontend)
  })

  it('C-007 WASMNEST_PLUGIN_DEBUG 只改变后端指纹', () => {
    const release = fp({ debug: false })
    const debug = fp({ debug: true })
    assert.notEqual(release.backend, debug.backend)
    assert.equal(release.frontend, debug.frontend)
  })

  it('C-008 应用级 shared/ 改动计入前端指纹、不计入后端', () => {
    const base = fp()
    mkdirSync(join(appRoot, '..', 'shared', 'chat'), { recursive: true })
    writeFileSync(join(appRoot, '..', 'shared', 'chat', 'session.ts'), 'export const a = 1\n')
    const withShared = fp()
    assert.notEqual(base.frontend, withShared.frontend)
    assert.equal(base.backend, withShared.backend)

    writeFileSync(join(appRoot, '..', 'shared', 'chat', 'session.ts'), 'export const a = 2\n')
    const changedShared = fp()
    assert.notEqual(withShared.frontend, changedShared.frontend)
    assert.equal(withShared.backend, changedShared.backend)
  })
})

describe('构建缓存', () => {
  it('C-006 读写往返 / 损坏回退 / 命中判定', () => {
    const cacheFile = join(root, 'cache', 'build.json')
    const cache = emptyBuildCache()
    const fingerprint = fp()
    recordBuildCache(cache, 'com.example.demo', fingerprint)
    saveBuildCache(cacheFile, cache)

    const loaded = loadBuildCache(cacheFile)
    assert.equal(loaded.version, 1)
    assert.equal(loaded.plugins['com.example.demo'].frontend, fingerprint.frontend)
    assert.equal(cacheMatches(loaded, 'com.example.demo', fingerprint), true)

    writeFileSync(cacheFile, '{not json')
    const broken = loadBuildCache(cacheFile)
    assert.deepEqual(broken, emptyBuildCache())
    assert.equal(cacheMatches(broken, 'com.example.demo', fingerprint), false)
  })
})
