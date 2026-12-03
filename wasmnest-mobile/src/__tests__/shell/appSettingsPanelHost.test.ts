/**
 * 设置页应用面板装载宿主单测
 *
 * 覆盖：已运行应用直接装载、待审批应用阻断、未启动应用先激活再装载、
 * 应用缺失 / 面板装载失败的错误路径。
 */
import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { ref } from 'vue'

const mockMountSettings = vi.fn(async () => ({ unmount: vi.fn(async () => {}) }))
const mockLaunch = vi.fn(async () => true)
const mockGetApp = vi.fn()
const lastError = ref<string | null>(null)

vi.mock('vue-i18n', () => ({
  useI18n: () => ({ t: (key: string) => key }),
}))
vi.mock('@/plugin/loader', () => ({
  pluginLoader: { mountSettings: (...args: unknown[]) => mockMountSettings(...args) },
}))
vi.mock('@/shell/composables/useShellApps', () => ({
  useShellApps: () => ({
    getApp: mockGetApp,
    launch: mockLaunch,
    lastError,
    apps: { value: [] },
  }),
}))

import AppSettingsPanelHost from '@/shell/components/AppSettingsPanelHost.vue'

beforeEach(() => {
  vi.clearAllMocks()
  lastError.value = null
})

describe('AppSettingsPanelHost', () => {
  it('should_mountSettings_when_appRunning', async () => {
    mockGetApp.mockReturnValue({ id: 'com.wasmnest.assistant', state: 'running' })
    const wrapper = mount(AppSettingsPanelHost, { props: { appId: 'com.wasmnest.assistant' } })
    await flushPromises()

    expect(mockMountSettings).toHaveBeenCalledTimes(1)
    expect(mockMountSettings.mock.calls[0][1]).toBe('com.wasmnest.assistant')
    expect(wrapper.find('[data-testid="app-settings-panel"]').attributes('data-app-id')).toBe(
      'com.wasmnest.assistant',
    )
    wrapper.unmount()
  })

  it('should_showBlocked_when_appAwaitingApproval', async () => {
    mockGetApp.mockReturnValue({ id: 'com.wasmnest.assistant', state: 'approval' })
    const wrapper = mount(AppSettingsPanelHost, { props: { appId: 'com.wasmnest.assistant' } })
    await flushPromises()

    expect(mockMountSettings).not.toHaveBeenCalled()
    expect(wrapper.text()).toContain('shell.settings.appPanels.blockedApproval')
    wrapper.unmount()
  })

  it('should_launchAppBeforeMounting_when_appStopped', async () => {
    mockGetApp.mockReturnValue({ id: 'com.wasmnest.assistant', state: 'stopped' })
    const wrapper = mount(AppSettingsPanelHost, { props: { appId: 'com.wasmnest.assistant' } })
    await flushPromises()

    expect(mockLaunch).toHaveBeenCalledWith('com.wasmnest.assistant')
    expect(mockMountSettings).toHaveBeenCalledTimes(1)
    wrapper.unmount()
  })

  it('should_showBlocked_when_appMissing', async () => {
    mockGetApp.mockReturnValue(undefined)
    const wrapper = mount(AppSettingsPanelHost, { props: { appId: 'com.missing' } })
    await flushPromises()

    expect(mockMountSettings).not.toHaveBeenCalled()
    expect(wrapper.text()).toContain('shell.settings.appPanels.blocked')
    wrapper.unmount()
  })

  it('should_showFailed_when_mountSettingsRejected', async () => {
    mockGetApp.mockReturnValue({ id: 'com.wasmnest.assistant', state: 'running' })
    mockMountSettings.mockRejectedValueOnce(new Error('no mountSettings export'))
    const wrapper = mount(AppSettingsPanelHost, { props: { appId: 'com.wasmnest.assistant' } })
    await flushPromises()

    expect(wrapper.text()).toContain('shell.settings.appPanels.failed')
    wrapper.unmount()
  })
})
