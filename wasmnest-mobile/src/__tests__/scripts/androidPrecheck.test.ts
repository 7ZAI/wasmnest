import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'

import {
  cleanAndroidBuildOutputs,
  collectAndroidInputs,
  diffAndroidInputs,
  runAndroidPrecheck,
} from '../../../scripts/android-precheck.mjs'

let root: string

function write(rel: string, content = 'x'): void {
  const file = join(root, rel)
  mkdirSync(dirname(file), { recursive: true })
  writeFileSync(file, content)
}

const KOTLIN = 'src-tauri/gen/android/app/src/main/java/com/wasmnest/mobile/MainActivity.kt'

beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), 'android-precheck-'))
  write(KOTLIN, 'class MainActivity')
  write('src-tauri/gen/android/app/src/main/AndroidManifest.xml', '<manifest/>')
  write('src-tauri/gen/android/app/build.gradle.kts', 'android {}')
  write('src-tauri/gen/android/settings.gradle', '')
  write('src-tauri/gen/android/gradle.properties', '')
  write('src-tauri/tauri.conf.json', '{}')
  write('src-tauri/capabilities/mobile.json', '[]')
  write('src-tauri/gen/android/app/build/stale.txt')
  write('src-tauri/gen/android/app/src/main/assets/plugin/index.js')
  write('src-tauri/gen/android/local.properties')
})

afterEach(() => {
  rmSync(root, { recursive: true, force: true })
})

describe('移动端 Kotlin / Android 配置预检', () => {
  it('收集 Kotlin 与 Android 配置，排除 build / assets / local.properties', () => {
    const keys = Object.keys(collectAndroidInputs(root))
    expect(keys).toContain(KOTLIN)
    expect(keys).toContain('src-tauri/gen/android/app/build.gradle.kts')
    expect(keys).toContain('src-tauri/gen/android/app/src/main/AndroidManifest.xml')
    expect(keys).toContain('src-tauri/tauri.conf.json')
    expect(keys).toContain('src-tauri/capabilities/mobile.json')
    expect(keys.some((key) => key.includes('/build/'))).toBe(false)
    expect(keys.some((key) => key.includes('/assets/'))).toBe(false)
    expect(keys.some((key) => key.endsWith('local.properties'))).toBe(false)
  })

  it('检测 Kotlin 内容变化与新增配置', () => {
    const before = collectAndroidInputs(root)
    write(KOTLIN, 'class ChangedActivity')
    write('src-tauri/gen/android/app/proguard-rules.pro', '')
    const changed = diffAndroidInputs(before, collectAndroidInputs(root))
    expect(changed).toContain(KOTLIN)
    expect(changed).toContain('src-tauri/gen/android/app/proguard-rules.pro')
  })

  it('清理 Gradle 构建产物并保留源码', () => {
    expect(existsSync(join(root, 'src-tauri/gen/android/app/build/stale.txt'))).toBe(true)
    const removed = cleanAndroidBuildOutputs(root)
    expect(removed).toContain('src-tauri/gen/android/app/build')
    expect(existsSync(join(root, 'src-tauri/gen/android/app/build'))).toBe(false)
    expect(existsSync(join(root, KOTLIN))).toBe(true)
  })

  it('首次清理建立基线，未变化跳过，Kotlin 改动后再次清理', () => {
    const cacheFile = join(root, '.wasmnest-android-build-cache.json')
    const logger = { log: () => {} }
    const options = { mobileRoot: root, cacheFile, logger }

    const first = runAndroidPrecheck(options)
    expect(first.firstRun).toBe(true)
    expect(existsSync(cacheFile)).toBe(true)
    expect(existsSync(join(root, 'src-tauri/gen/android/app/build'))).toBe(false)

    write('src-tauri/gen/android/app/build/stale.txt')
    const second = runAndroidPrecheck(options)
    expect(second.cleaned).toBe(false)
    expect(existsSync(join(root, 'src-tauri/gen/android/app/build/stale.txt'))).toBe(true)

    write(KOTLIN, 'class ChangedAgain')
    const third = runAndroidPrecheck(options)
    expect(third.cleaned).toBe(true)
    expect(existsSync(join(root, 'src-tauri/gen/android/app/build/stale.txt'))).toBe(false)
  })
})
