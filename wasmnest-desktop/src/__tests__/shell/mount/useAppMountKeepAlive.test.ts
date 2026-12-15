/**
 * 表面保活装载层行为（`.scratch/2026-10-23-app-surface-keepalive/spec.md` §2.1 / §2.2）
 *
 * 与 `appSurfaceRegistry.test.ts`（纯记账）互补：这里经**真实动态 import** 装载
 * 临时 bundle，验证 `useAppMount` 的对外行为——
 *   - 首次 mount 建实例；再次 mount 同一 app 只 attach（不重建、不换令牌）；
 *   - detach 不销毁；dispose 才 unmount 并释放界面租约；
 *   - 并发首次 mount 合并为一次（不许出现两个实例争同一 appId，造成孤儿实例与
 *     重复 acquire）。
 */

import { describe, it, expect, beforeAll, afterAll, beforeEach, afterEach, vi } from 'vitest'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import type { AppMountEnv } from '@/shell/mount/useAppMount'

/** 宿主 asset 目录 + bundle 源码 + 装载观测（在途跟踪用的同一份真源） */
const asset = vi.hoisted(() => ({
  root: '',
  sources: new Map<string, string>(),
  // 目录命令按 appId 返回该应用整包目录（2026-12-06：不再是单一根目录）
  invoke: vi.fn(
    async (_command: string, args?: { appId?: string }) => `${asset.root}/${args?.appId ?? ''}`,
  ),
}))

vi.mock('@tauri-apps/api/core', () => ({
  convertFileSrc: (path: string) =>
    `data:text/javascript,${encodeURIComponent(asset.sources.get(path) ?? '')}`,
}))
vi.mock('@tauri-apps/api/path', () => ({
  join: async (...parts: string[]) => parts.join('/'),
}))
vi.mock('@/utils/invoke', () => ({
  invoke: (command: string, args?: Record<string, unknown>) => asset.invoke(command, args),
}))

import {
  MOUNT_CONTRACT,
  appViewportAspect,
  attachAppSurface,
  detachAppBundle,
  disposeAppBundle,
  fitAppSurfacePreview,
  listAppSurfaces,
  mountAppBundle,
  presentAppSurfaceInPreview,
  veilAppSurfaceSlot,
} from '@/shell/mount/useAppMount'
import { appSurfaces } from '@/shell/mount/appSurfaceRegistry'

declare global {
  // eslint-disable-next-line no-var
  var __surfaceLifecycle: { mounts: string[]; unmounts: string[]; active: string[] }
}

function writeBundle(appId: string): void {
  asset.sources.set(
    join(asset.root, appId, 'index.js'),
    [
      `export const mountContract = '${MOUNT_CONTRACT}'`,
      `export async function mountApp(root) {`,
      `  globalThis.__surfaceLifecycle.mounts.push(${JSON.stringify(appId)})`,
      `  root.innerHTML = '<div data-app="' + ${JSON.stringify(appId)} + '"></div>'`,
      `  return {`,
      `    async unmount() { globalThis.__surfaceLifecycle.unmounts.push(${JSON.stringify(appId)}) },`,
      `    setActive(active) {`,
      `      globalThis.__surfaceLifecycle.active.push(`,
      `        ${JSON.stringify(appId)} + ':' + String(active),`,
      `      )`,
      `    },`,
      `  }`,
      `}`,
    ].join('\n'),
  )
}

function mountEnv(appId: string): AppMountEnv {
  return {
    appId,
    mountContract: MOUNT_CONTRACT,
    invoke: async () => null,
    appInvoke: async () => null,
    appStorageGet: async () => undefined,
    appStorageSet: async () => {},
    appStorageDelete: async () => {},
    locale: 'zh-CN',
    theme: 'dark',
    initialRoute: '/',
  }
}

/** 某个命令被调用了几次（invoke 的 mock 参数是 [command, args]） */
function invokeCount(command: string): number {
  return asset.invoke.mock.calls.filter((call) => call[0] === command).length
}

/** jsdom 不做布局：给元素伪造布局尺寸（只读 getter，模拟真实实测值） */
function fakeSize(el: HTMLElement, width: number, height: number): void {
  Object.defineProperty(el, 'clientWidth', { configurable: true, get: () => width })
  Object.defineProperty(el, 'clientHeight', { configurable: true, get: () => height })
}

/** 已入文档的挂载槽（`app-instance-host` 的归属断言需要真实父链） */
function createSlot(): HTMLElement {
  const slot = document.createElement('div')
  document.body.appendChild(slot)
  return slot
}

beforeAll(() => {
  asset.root = mkdtempSync(join(tmpdir(), 'wasmnest-surface-lifecycle-'))
  globalThis.__surfaceLifecycle = { mounts: [], unmounts: [], active: [] }
})

afterAll(() => {
  asset.sources.clear()
})

beforeEach(() => {
  globalThis.__surfaceLifecycle.mounts.length = 0
  globalThis.__surfaceLifecycle.unmounts.length = 0
  globalThis.__surfaceLifecycle.active.length = 0
  asset.invoke.mockClear()
})

afterEach(async () => {
  // 模块级注册表：逐例回收，避免测试之间互相污染
  for (const appId of listAppSurfaces()) await disposeAppBundle(appId)
  document.body.innerHTML = ''
})

describe('表面保活：首次建实例、切走保留、停用销毁', () => {
  it('再次 mount 同一 app 只 attach 复用实例（不重建、不闪新实例）', async () => {
    const appId = 'com.wasmnest.lifecycle.reuse'
    writeBundle(appId)
    const slotA = createSlot()
    const slotB = createSlot()

    const first = await mountAppBundle(slotA, mountEnv(appId))
    const host = slotA.querySelector('.app-instance-host')
    const second = await mountAppBundle(slotB, mountEnv(appId))

    expect(second, '同一 app 必须返回同一句柄').toBe(first)
    expect(globalThis.__surfaceLifecycle.mounts, '不得重复创建实例').toEqual([appId])
    expect(slotA.children.length, '实例容器已移动到新槽').toBe(0)
    expect(slotB.querySelector('.app-instance-host')).toBe(host)
  })

  it('detach 只脱离文档；dispose 才 unmount 并释放界面租约', async () => {
    const appId = 'com.wasmnest.lifecycle.lease'
    writeBundle(appId)
    const slot = createSlot()
    await mountAppBundle(slot, mountEnv(appId))

    expect(invokeCount('plugin_surface_open'), '首次创建 acquire 一次').toBe(1)

    detachAppBundle(appId)
    expect(slot.querySelector('.app-instance-host'), '切走必须脱文档（后台不渲染）').toBeNull()
    expect(globalThis.__surfaceLifecycle.unmounts, '切走不得销毁实例').toEqual([])
    expect(invokeCount('plugin_surface_close'), '切走不释放界面租约').toBe(0)
    expect(globalThis.__surfaceLifecycle.active).toEqual([`${appId}:true`, `${appId}:false`])

    await disposeAppBundle(appId)
    expect(globalThis.__surfaceLifecycle.unmounts, 'dispose 才销毁').toEqual([appId])
    expect(invokeCount('plugin_surface_close'), 'dispose 释放界面租约').toBe(1)
    expect(listAppSurfaces()).toEqual([])
  })

  it('dispose 后重新打开是全新实例（旧 DOM / 状态不复活）', async () => {
    const appId = 'com.wasmnest.lifecycle.fresh'
    writeBundle(appId)
    const slot = createSlot()

    await mountAppBundle(slot, mountEnv(appId))
    await disposeAppBundle(appId)
    await mountAppBundle(slot, mountEnv(appId))

    expect(globalThis.__surfaceLifecycle.mounts).toEqual([appId, appId])
    expect(globalThis.__surfaceLifecycle.unmounts).toEqual([appId])
    expect(slot.querySelectorAll('.app-instance-host')).toHaveLength(1)
  })

  it('并发首次 mount 合并为一次：不产生孤儿实例 / 不重复 acquire 租约', async () => {
    const appId = 'com.wasmnest.lifecycle.concurrent'
    writeBundle(appId)
    const slotA = createSlot()
    const slotB = createSlot()

    const [handleA, handleB] = await Promise.all([
      mountAppBundle(slotA, mountEnv(appId)),
      mountAppBundle(slotB, mountEnv(appId)),
    ])

    expect(globalThis.__surfaceLifecycle.mounts, '并发首次打开只许建一个实例').toEqual([appId])
    expect(handleB).toBe(handleA)
    expect(invokeCount('plugin_surface_open'), '界面租约只 acquire 一次').toBe(1)
    expect(document.querySelectorAll('.app-instance-host'), '不得留下孤儿容器').toHaveLength(1)
  })

  it('staged 装载：先落进槽里布局但不可见，attach 后才转正（换应用不露壁纸）', async () => {
    const appId = 'com.wasmnest.lifecycle.staged'
    writeBundle(appId)
    const slot = createSlot()

    await mountAppBundle(slot, mountEnv(appId), { staged: true })

    const host = slot.querySelector<HTMLElement>('.app-instance-host')
    expect(host, '暂存实例已在槽里（按应用区尺寸布局）').toBeTruthy()
    expect(host!.classList.contains('app-instance-staged'), '装载完成前不可见').toBe(true)
    expect(host!.parentElement).toBe(slot)
    expect(globalThis.__surfaceLifecycle.active, '暂存态不算前台').toEqual([])

    expect(attachAppSurface(slot, appId)).toBe(true)
    expect(host!.classList.contains('app-instance-staged'), 'attach = 就位').toBe(false)
    expect(globalThis.__surfaceLifecycle.active).toEqual([`${appId}:true`])
  })

  it('veilAppSurfaceSlot 只在槽上加视觉类：实例 / 结构不变，关闭即恢复', async () => {
    const appId = 'com.wasmnest.lifecycle.veil'
    writeBundle(appId)
    const slot = createSlot()
    await mountAppBundle(slot, mountEnv(appId))
    const host = slot.querySelector('.app-instance-host')

    veilAppSurfaceSlot(true)
    expect(slot.classList.contains('is-shell-veiled')).toBe(true)
    expect(slot.querySelector('.app-instance-host'), '只动视觉，不搬 DOM').toBe(host)

    veilAppSurfaceSlot(false)
    expect(slot.classList.contains('is-shell-veiled')).toBe(false)
  })
})

describe('应用区比例（多任务卡片形状的来源）', () => {
  it('取保活实例实测尺寸；一个都没量到 → 0（调用方回默认 16:10）', () => {
    expect(appViewportAspect(), '没有实例时不得瞎猜比例').toBe(0)

    const slot = createSlot()
    const host = document.createElement('div')
    host.className = 'app-instance-host'
    fakeSize(slot, 1440, 900)
    fakeSize(host, 1440, 900)
    appSurfaces.register('com.wasmnest.lifecycle.aspect', host, { unmount: async () => {} })
    appSurfaces.attach('com.wasmnest.lifecycle.aspect', slot)

    expect(appViewportAspect()).toBeCloseTo(1440 / 900, 5)
  })

  it('尺寸还没量到的实例被跳过（不影响其它实例的比例）', () => {
    const slot = createSlot()
    fakeSize(slot, 1280, 800)

    // 未量到：容器在文档外（clientWidth = 0）
    appSurfaces.register('com.wasmnest.lifecycle.zero', document.createElement('div'), {
      unmount: async () => {},
    })
    // 量到：挂进布局槽后实测
    const host = document.createElement('div')
    host.className = 'app-instance-host'
    fakeSize(host, 1280, 800)
    appSurfaces.register('com.wasmnest.lifecycle.good', host, { unmount: async () => {} })
    appSurfaces.attach('com.wasmnest.lifecycle.good', slot)

    expect(appViewportAspect()).toBeCloseTo(1.6, 5)
  })

  it('取挂载槽的实时尺寸：后台实例的旧尺寸不得决定卡片形状', () => {
    const slot = createSlot()
    fakeSize(slot, 1280, 800)

    // 后台实例先注册：尺寸是切走那一刻的旧值（窗口 / 字号变过 → 与当前应用区不一致）
    const bg = document.createElement('div')
    appSurfaces.register('com.wasmnest.lifecycle.bg', bg, { unmount: async () => {} })
    appSurfaces.get('com.wasmnest.lifecycle.bg')!.size = { width: 1280, height: 432 }

    // 前台实例：经公开 attach 挂进槽 → 槽尺寸被记为当前应用区真值（1.6）
    const fg = document.createElement('div')
    fg.className = 'app-instance-host'
    appSurfaces.register('com.wasmnest.lifecycle.fg', fg, { unmount: async () => {} })
    attachAppSurface(slot, 'com.wasmnest.lifecycle.fg')

    // 若按注册顺序 / 实例缓存取第一个，会拿到 1280/432 ≈ 2.96，整批卡片被解算成扁卡
    expect(appViewportAspect()).toBeCloseTo(1.6, 5)
  })
})

describe('多任务卡预览：布局尺寸取应用区当前几何（不是实例旧尺寸）', () => {
  it('窗口变过之后按槽的当前尺寸重排，卡片尺寸变化时内容跟着重缩', async () => {
    const appId = 'com.wasmnest.lifecycle.preview'
    writeBundle(appId)
    const slot = createSlot()
    fakeSize(slot, 1280, 800)
    await mountAppBundle(slot, mountEnv(appId))
    detachAppBundle(appId)

    // 窗口变大：应用区几何变了，后台实例自己的实测还停在 1280×800
    fakeSize(slot, 1600, 900)
    const box = document.createElement('div')
    document.body.appendChild(box)
    fakeSize(box, 800, 450)

    expect(presentAppSurfaceInPreview(appId, box)).toBe(true)
    const host = box.querySelector('.app-instance-host') as HTMLElement
    expect(host.style.width, '预览按当前应用区重排，不沿用切走那一刻的旧尺寸').toBe('1600px')
    expect(host.style.height).toBe('900px')
    expect(host.style.transform, '与缩略区同比例 → contain 零留边').toBe(
      'translate(0px, 0px) scale(0.5)',
    )

    // 卡片尺寸动态变化（关掉一张卡 / 窗口缩放）：内容跟着重缩，仍然铺满
    fakeSize(box, 400, 225)
    expect(fitAppSurfacePreview(appId)).toBe(true)
    expect(host.style.transform).toBe('translate(0px, 0px) scale(0.25)')
  })
})
