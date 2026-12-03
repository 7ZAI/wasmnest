/**
 * 设置页 — 应用设置二级页（组件行为）
 *
 * 锁四件事：
 *   1. 扫描中显示加载态、条目缺失显示显性不可用，不静默空白；
 *   2. 声明 globalOverlay 的应用渲染壳级悬浮开关（retry / reset / toggle 接线）；
 *   3. 未声明浮层或浮层不属本应用时不渲染悬浮行；
 *   4. 应用自绘面板经 AppSettingsPanelHost 装载，落在二级页而非首设置页。
 */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { nextTick, ref } from 'vue'

const mocks = vi.hoisted(() => ({
  entries: null as unknown as ReturnType<typeof ref>,
  ready: null as unknown as ReturnType<typeof ref>,
  overlays: null as unknown as Record<string, unknown>,
  setEnabled: vi.fn(),
  resetPosition: vi.fn(),
  retry: vi.fn(),
}))

vi.mock('vue-i18n', async (importOriginal) => {
  const actual = await importOriginal<typeof import('vue-i18n')>()
  return { ...actual, useI18n: () => ({ t: (key: string) => key }) }
})

vi.mock('@/shell/composables/useAppSettingsPanels', () => ({
  useAppSettingsPanels: () => ({ entries: mocks.entries, ready: mocks.ready }),
}))

vi.mock('@/shell/composables/useShellOverlays', () => ({
  useShellOverlays: () => mocks.overlays,
}))

import SysAppSettingsView from '@/shell/sys/SysAppSettingsView.vue'

const ShellCardStub = {
  props: ['title', 'icon'],
  template: `<section class="shell-card"><h3 class="shell-card-title">{{ title }}</h3><slot /></section>`,
}

const PanelHostStub = {
  props: ['appId'],
  template: `<div data-testid="panel-host" :data-app-id="appId" />`,
}

function mountPage(appId = 'com.wasmnest.assistant') {
  return mount(SysAppSettingsView, {
    props: { appId },
    global: {
      stubs: {
        ShellCard: ShellCardStub,
        AppSettingsPanelHost: PanelHostStub,
      },
    },
  })
}

function assistantEntry(hasOverlay = true) {
  return {
    appId: 'com.wasmnest.assistant',
    appName: 'Nest AI 助手',
    icon: 'ai',
    declaration: { id: 'nest', title: 'Nest AI 助手', description: '对话设置', order: 100 },
    hasOverlay,
  }
}

beforeEach(() => {
  mocks.setEnabled.mockReset()
  mocks.resetPosition.mockReset()
  mocks.retry.mockReset()
  mocks.entries = ref([assistantEntry()])
  mocks.ready = ref(true)
  mocks.overlays = {
    activeEntry: ref({ appId: 'com.wasmnest.assistant' }),
    enabled: ref(true),
    phase: ref('ready'),
    reason: ref(undefined),
    setEnabled: mocks.setEnabled,
    resetPosition: mocks.resetPosition,
    retry: mocks.retry,
  }
})

describe('应用设置二级页', () => {
  it('扫描中显示加载态；扫描完成且无该应用条目时显性提示不可用', async () => {
    mocks.ready = ref(false)
    const loading = mountPage()
    expect(loading.text()).toContain('shell.settings.appPanels.loading')
    loading.unmount()

    mocks.ready = ref(true)
    mocks.entries = ref([])
    const missing = mountPage()
    expect(missing.text()).toContain('shell.settings.appPanels.missing')
    expect(missing.find('[data-testid="panel-host"]').exists()).toBe(false)
    missing.unmount()
  })

  it('渲染悬浮开关与应用面板装载点', () => {
    const wrapper = mountPage()

    expect(wrapper.find('[data-testid="settings-app-overlay-row"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="panel-host"]').attributes('data-app-id')).toBe(
      'com.wasmnest.assistant',
    )
    wrapper.unmount()
  })

  it('悬浮开关 / 重置 / 重试接线到壳偏好动作', async () => {
    const wrapper = mountPage()

    await wrapper.find('[data-testid="settings-app-overlay-toggle"]').setValue(false)
    expect(mocks.setEnabled).toHaveBeenCalledWith(false)

    await wrapper.find('[data-testid="settings-app-overlay-reset"]').trigger('click')
    expect(mocks.resetPosition).toHaveBeenCalled()

    expect(wrapper.find('[data-testid="settings-app-overlay-retry"]').exists()).toBe(false)
    ;(mocks.overlays.phase as ReturnType<typeof ref>).value = 'failed'
    await nextTick()
    await wrapper.find('[data-testid="settings-app-overlay-retry"]').trigger('click')
    expect(mocks.retry).toHaveBeenCalled()
    wrapper.unmount()
  })

  it('未声明浮层或浮层不属本应用时不渲染悬浮行', () => {
    mocks.entries = ref([assistantEntry(false)])
    const noOverlay = mountPage()
    expect(noOverlay.find('[data-testid="settings-app-overlay-row"]').exists()).toBe(false)
    noOverlay.unmount()

    mocks.entries = ref([assistantEntry(true)])
    ;(mocks.overlays.activeEntry as ReturnType<typeof ref>).value = { appId: 'other.app' }
    const otherOwner = mountPage()
    expect(otherOwner.find('[data-testid="settings-app-overlay-row"]').exists()).toBe(false)
    otherOwner.unmount()
  })
})
