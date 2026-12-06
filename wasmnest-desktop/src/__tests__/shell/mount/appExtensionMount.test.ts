/**
 * 应用扩展装载：全局浮层 mountOverlay / 应用设置面板 mountSettings
 *
 * 断言壳只放行导出存在且 bundle mountContract 一致的应用，缺导出点名报错。
 */
import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import type { MountOverlayEnv, MountSettingsEnv } from '@/shell/mount/useAppMount'

const asset = vi.hoisted(() => ({ root: '', sources: new Map<string, string>() }))

vi.mock('@tauri-apps/api/core', () => ({
  convertFileSrc: (path: string) =>
    `data:text/javascript,${encodeURIComponent(asset.sources.get(path) ?? '')}`,
}))
vi.mock('@tauri-apps/api/path', () => ({
  join: async (...parts: string[]) => parts.join('/'),
}))
// 目录命令按 appId 返回该应用整包目录（2026-12-06：宿主命令返回应用目录，不再是根目录）
vi.mock('@/utils/invoke', () => ({
  invoke: vi.fn(
    async (_command: string, args?: { appId?: string }) => `${asset.root}/${args?.appId ?? ''}`,
  ),
}))

import {
  MOUNT_CONTRACT,
  mountAppSettings,
  mountOverlayBundle,
} from '@/shell/mount/useAppMount'

declare global {
  // eslint-disable-next-line no-var
  var __appExtensionCalls: string[]
}

function writeBundle(appId: string, source: string): void {
  asset.sources.set(join(asset.root, appId, 'index.js'), source)
}

function overlayEnv(appId: string): MountOverlayEnv {
  return {
    appId,
    mountContract: MOUNT_CONTRACT,
    overlay: {
      api: '1',
      position: { x: 1, y: 1 },
      ballSize: 52,
      onPositionChange: vi.fn(),
      openFullView: vi.fn(),
    },
    appInvoke: async () => null,
    appStorageGet: async () => undefined,
    appStorageSet: async () => {},
    appStorageDelete: async () => {},
    locale: 'zh-CN',
    theme: 'dark',
  }
}

function settingsEnv(appId: string): MountSettingsEnv {
  return {
    appId,
    mountContract: MOUNT_CONTRACT,
    appInvoke: async () => null,
    appStorageGet: async () => undefined,
    appStorageSet: async () => {},
    appStorageDelete: async () => {},
    locale: 'zh-CN',
    theme: 'dark',
  }
}

beforeAll(() => {
  asset.root = mkdtempSync(join(tmpdir(), 'wasmnest-app-ext-'))
  globalThis.__appExtensionCalls = []
})

afterAll(() => {
  asset.sources.clear()
})

describe('mountOverlayBundle', () => {
  it('导出存在时装载并返回句柄', async () => {
    const appId = 'com.wasmnest.overlay.ok'
    writeBundle(
      appId,
      [
        `export const mountContract = '1'`,
        `export async function mountOverlay(root, env) {`,
        `  globalThis.__appExtensionCalls.push('overlay:' + env.overlay.api)`,
        `  root.innerHTML = '<div data-overlay="ok"></div>'`,
        `  return { async unmount() {}, setActive() {} }`,
        `}`,
      ].join('\n'),
    )
    const root = document.createElement('div')
    const handle = await mountOverlayBundle(root, overlayEnv(appId))
    expect(globalThis.__appExtensionCalls).toContain('overlay:1')
    expect(root.querySelector('[data-overlay="ok"]')).not.toBeNull()
    expect(typeof handle.unmount).toBe('function')
  })

  it('声明了浮层但 bundle 未导出 mountOverlay → 点名报错', async () => {
    const appId = 'com.wasmnest.overlay.missing'
    writeBundle(appId, `export const mountContract = '1'\nexport async function mountApp() {}`)
    await expect(mountOverlayBundle(document.createElement('div'), overlayEnv(appId))).rejects
      .toThrowError(/未导出 mountOverlay.*contributes\.globalOverlay/s)
  })
})

describe('mountAppSettings', () => {
  it('导出存在时装载并返回句柄', async () => {
    const appId = 'com.wasmnest.settings.ok'
    writeBundle(
      appId,
      [
        `export const mountContract = '1'`,
        `export async function mountSettings(root) {`,
        `  globalThis.__appExtensionCalls.push('settings')`,
        `  root.innerHTML = '<div data-settings="ok"></div>'`,
        `  return { async unmount() {} }`,
        `}`,
      ].join('\n'),
    )
    const root = document.createElement('div')
    const handle = await mountAppSettings(root, settingsEnv(appId))
    expect(globalThis.__appExtensionCalls).toContain('settings')
    expect(root.querySelector('[data-settings="ok"]')).not.toBeNull()
    expect(typeof handle.unmount).toBe('function')
  })

  it('声明了设置面板但 bundle 未导出 mountSettings → 点名报错', async () => {
    const appId = 'com.wasmnest.settings.missing'
    writeBundle(appId, `export const mountContract = '1'\nexport async function mountApp() {}`)
    await expect(mountAppSettings(document.createElement('div'), settingsEnv(appId))).rejects
      .toThrowError(/未导出 mountSettings.*contributes\.settingsPanel/s)
  })
})