import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Ref } from 'vue'

interface OverlayEntry {
  appId: string
  prefKey: string
  declaration: { ballSize?: number }
}

interface OverlayHarness {
  activeEntry: Ref<OverlayEntry | null>
  enabled: Ref<boolean>
  reloadToken: Ref<number>
  phase: Ref<string>
  position: Ref<{ x: number; y: number }>
  setPhase: ReturnType<typeof vi.fn>
  setSuspended: ReturnType<typeof vi.fn>
  setPosition: ReturnType<typeof vi.fn>
}

interface AppHarness {
  app: { state: 'running' | 'degraded' | 'dormant' | 'stopped' }
  appOf: ReturnType<typeof vi.fn>
  activate: ReturnType<typeof vi.fn>
  lastError: Ref<string | null>
}

interface OverlayHandle {
  unmount: ReturnType<typeof vi.fn>
  setActive?: ReturnType<typeof vi.fn>
  setTheme?: ReturnType<typeof vi.fn>
  setLocale?: ReturnType<typeof vi.fn>
  setPosition?: ReturnType<typeof vi.fn>
}

interface SettingsHandle {
  unmount: ReturnType<typeof vi.fn>
  setTheme?: ReturnType<typeof vi.fn>
  setLocale?: ReturnType<typeof vi.fn>
}

const h = vi.hoisted(() => ({
  overlays: null as unknown as OverlayHarness,
  apps: null as unknown as AppHarness,
  mountOverlayBundle: vi.fn(),
  mountAppSettings: vi.fn(),
  ensureChannelToken: vi.fn(async () => undefined),
  route: { path: '/' },
  settings: { settings: { ui: { language: 'zh-CN', theme: 'dark' } } },
}))

vi.mock('vue-router', () => ({ useRoute: () => h.route }))
vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }))
vi.mock('@/utils/appCommands', () => ({
  appInvoke: vi.fn(async () => null),
  appStorageDelete: vi.fn(async () => undefined),
  appStorageGet: vi.fn(async () => undefined),
  appStorageSet: vi.fn(async () => undefined),
  ensureChannelToken: h.ensureChannelToken,
}))
vi.mock('@/stores/settings', () => ({ useSettingsStore: () => h.settings }))
vi.mock('@/utils/frontendLogger', () => ({
  logger: { warn: vi.fn(), error: vi.fn(), log: vi.fn() },
}))
vi.mock('@/shell/mount/useAppMount', () => ({
  MOUNT_CONTRACT: '1',
  mountOverlayBundle: h.mountOverlayBundle,
  mountAppSettings: h.mountAppSettings,
}))
vi.mock('@/shell/composables/useShellState', () => ({
  useShellState: () => ({ openApp: vi.fn() }),
}))
vi.mock('@/shell/composables/useShellOverlays', async () => {
  const { ref } = await import('vue')
  const phase = ref('idle')
  h.overlays = {
    activeEntry: ref({
      appId: 'com.wasmnest.assistant',
      prefKey: 'assistant-overlay',
      declaration: { ballSize: 52 },
    }),
    enabled: ref(true),
    reloadToken: ref(0),
    phase,
    position: ref({ x: 0.5, y: 0.5 }),
    setPhase: vi.fn((value: string) => {
      phase.value = value
    }),
    setSuspended: vi.fn(),
    setPosition: vi.fn(),
  }
  return { useShellOverlays: () => h.overlays }
})
vi.mock('@/shell/composables/useShellApps', async () => {
  const { reactive, ref } = await import('vue')
  const app = reactive({
    state: 'running' as 'running' | 'degraded' | 'dormant' | 'stopped',
  })
  h.apps = {
    app,
    appOf: vi.fn(() => app),
    activate: vi.fn(async () => true),
    lastError: ref(null),
  }
  return { useShellApps: () => h.apps, pluginIdOfAppRoute: () => undefined }
})

import ShellOverlayHost from '@/shell/components/ShellOverlayHost.vue'
import AppSettingsPanelHost from '@/shell/settings/AppSettingsPanelHost.vue'

function deferred<T>() {
  let resolve!: (value: T) => void
  const promise = new Promise<T>((done) => {
    resolve = done
  })
  return { promise, resolve }
}

function overlayHandle(): OverlayHandle {
  return {
    unmount: vi.fn(async () => undefined),
    setActive: vi.fn(),
    setTheme: vi.fn(),
    setLocale: vi.fn(),
    setPosition: vi.fn(),
  }
}

function settingsHandle(): SettingsHandle {
  return {
    unmount: vi.fn(async () => undefined),
    setTheme: vi.fn(),
    setLocale: vi.fn(),
  }
}

beforeEach(() => {
  h.mountOverlayBundle.mockReset()
  h.mountAppSettings.mockReset()
  h.ensureChannelToken.mockClear()
  h.apps.activate.mockClear()
  h.overlays.activeEntry.value = {
    appId: 'com.wasmnest.assistant',
    prefKey: 'assistant-overlay',
    declaration: { ballSize: 52 },
  }
  h.overlays.enabled.value = true
  h.overlays.reloadToken.value = 0
  h.overlays.phase.value = 'idle'
  h.apps.app.state = 'running'
})

afterEach(() => {
  vi.clearAllMocks()
})

describe('扩展挂载宿主的并发装载', () => {
  it('插件清单条目重建但浮层键未变时，不重装、也不把已停止的服务重新激活', async () => {
    h.mountOverlayBundle.mockResolvedValue(overlayHandle())
    const wrapper = mount(ShellOverlayHost)
    await flushPromises()
    expect(h.mountOverlayBundle).toHaveBeenCalledTimes(1)

    h.apps.app.state = 'dormant'
    await flushPromises()
    expect(h.apps.activate).not.toHaveBeenCalled()

    // 插件清单 refresh 会重建条目对象；prefKey 未变不得触发浮层重装。
    h.overlays.activeEntry.value = {
      appId: 'com.wasmnest.assistant',
      prefKey: 'assistant-overlay',
      declaration: { ballSize: 52 },
    }
    await flushPromises()
    expect(h.mountOverlayBundle).toHaveBeenCalledTimes(1)
    expect(h.apps.activate).not.toHaveBeenCalled()
    wrapper.unmount()
    await flushPromises()
  })

  it('服务停止后撤离浮层；重新运行服务后再补装（不靠自动激活）', async () => {
    const initial = overlayHandle()
    h.mountOverlayBundle.mockResolvedValue(initial)
    const wrapper = mount(ShellOverlayHost)
    await flushPromises()
    expect(h.mountOverlayBundle).toHaveBeenCalledTimes(1)

    h.apps.app.state = 'dormant'
    await flushPromises()
    expect(initial.unmount).toHaveBeenCalledTimes(1)
    expect(h.apps.activate).not.toHaveBeenCalled()

    h.mountOverlayBundle.mockResolvedValue(overlayHandle())
    h.apps.app.state = 'running'
    await flushPromises()
    expect(h.mountOverlayBundle).toHaveBeenCalledTimes(2)
    expect(h.apps.activate).not.toHaveBeenCalled()
    wrapper.unmount()
    await flushPromises()
  })

  it('旧浮层卸载完成前发起的新装载不会被旧调用反向覆盖', async () => {
    const initial = overlayHandle()
    const oldUnmount = deferred<undefined>()
    initial.unmount.mockReturnValueOnce(oldUnmount.promise)
    h.mountOverlayBundle.mockResolvedValueOnce(initial)

    const wrapper = mount(ShellOverlayHost)
    await flushPromises()
    expect(h.overlays.phase.value).toBe('ready')

    const nextMount = deferred<OverlayHandle>()
    h.mountOverlayBundle.mockReturnValueOnce(nextMount.promise)
    h.overlays.reloadToken.value += 1
    await flushPromises()
    h.overlays.reloadToken.value += 1
    await flushPromises()

    expect(h.mountOverlayBundle).toHaveBeenCalledTimes(2)
    oldUnmount.resolve(undefined)
    await flushPromises()
    expect(h.mountOverlayBundle).toHaveBeenCalledTimes(2)

    nextMount.resolve(overlayHandle())
    await flushPromises()
    expect(h.overlays.phase.value).toBe('ready')
    wrapper.unmount()
    await flushPromises()
  })

  it('应用设置面板只保留最后一次状态变化对应的装载', async () => {
    const initial = settingsHandle()
    const oldUnmount = deferred<undefined>()
    initial.unmount.mockReturnValueOnce(oldUnmount.promise)
    h.mountAppSettings.mockResolvedValueOnce(initial)

    const wrapper = mount(AppSettingsPanelHost, {
      props: { appId: 'com.wasmnest.assistant' },
    })
    await flushPromises()
    expect(wrapper.find('.app-settings-panel__mount').attributes('style')).toBeUndefined()

    const nextMount = deferred<SettingsHandle>()
    h.mountAppSettings.mockReturnValueOnce(nextMount.promise)
    h.apps.app.state = 'degraded'
    await flushPromises()
    h.apps.app.state = 'running'
    await flushPromises()

    expect(h.mountAppSettings).toHaveBeenCalledTimes(2)
    oldUnmount.resolve(undefined)
    await flushPromises()
    expect(h.mountAppSettings).toHaveBeenCalledTimes(2)

    nextMount.resolve(settingsHandle())
    await flushPromises()
    expect(wrapper.find('.app-settings-panel__mount').attributes('style')).toBeUndefined()
    wrapper.unmount()
    await flushPromises()
  })
})
