/**
 * 设置页 — 应用设置入口卡（组件行为）
 *
 * 锁两件事：
 *   1. 首设置页只渲染入口卡（标题 / 描述 / 打开按钮），不再内嵌应用面板正文；
 *   2. 点「打开设置」→ openSys('settings', 'app-<appId>')，与「外观」入口同构。
 */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { ref } from 'vue'

const mocks = vi.hoisted(() => ({
  entries: null as unknown as ReturnType<typeof ref>,
  openSys: vi.fn(),
}))

vi.mock('vue-i18n', async (importOriginal) => {
  const actual = await importOriginal<typeof import('vue-i18n')>()
  return { ...actual, useI18n: () => ({ t: (key: string) => key }) }
})

vi.mock('@/shell/composables/useAppSettingsPanels', async () => {
  const { ref: vueRef } = await import('vue')
  return {
    useAppSettingsPanels: () => ({ entries: mocks.entries, ready: vueRef(true) }),
  }
})

vi.mock('@/shell/composables/useShellState', () => ({
  useShellState: () => ({ openSys: mocks.openSys }),
}))

import SettingsAppPanelsSection from '@/shell/settings/SettingsAppPanelsSection.vue'

const ShellCardStub = {
  props: ['title', 'icon'],
  template: `<section class="shell-card"><h3 class="shell-card-title">{{ title }}</h3><slot /></section>`,
}

function mountSection() {
  return mount(SettingsAppPanelsSection, {
    global: { stubs: { ShellCard: ShellCardStub, ShellIcon: true } },
  })
}

beforeEach(() => {
  mocks.openSys.mockReset()
  mocks.entries = ref([
    {
      appId: 'com.wasmnest.assistant',
      appName: 'Nest AI 助手',
      icon: 'ai',
      declaration: {
        id: 'nest',
        title: 'Nest AI 助手',
        description: '全局悬浮球、模型供应商与对话设置',
        order: 100,
      },
      hasOverlay: true,
    },
  ])
})

describe('应用设置入口卡', () => {
  it('只渲染入口卡：标题 / 描述 / 打开按钮，不内嵌应用面板', () => {
    const wrapper = mountSection()

    expect(wrapper.find('.shell-card-title').text()).toBe('Nest AI 助手')
    expect(wrapper.text()).toContain('全局悬浮球、模型供应商与对话设置')
    expect(wrapper.find('[data-testid="settings-app-panel-open"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="app-settings-panel"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="settings-app-overlay-toggle"]').exists()).toBe(false)
    wrapper.unmount()
  })

  it('点「打开设置」进入该应用的设置二级页', async () => {
    const wrapper = mountSection()

    await wrapper.find('[data-testid="settings-app-panel-open"]').trigger('click')

    expect(mocks.openSys).toHaveBeenCalledWith('settings', 'app-com.wasmnest.assistant')
    wrapper.unmount()
  })
})
