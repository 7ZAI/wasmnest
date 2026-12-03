/**
 * 设置页 — 应用设置入口卡（组件行为）
 *
 * 锁三件事：
 *   1. 首设置页只渲染入口卡（标题 + 打开按钮同一卡头行），不再内嵌应用面板正文；
 *   2. 应用声明的 description 不在入口卡里渲染（用户 2026-12-03 裁决：删描述行）；
 *   3. 点「打开设置」→ openSys('settings', 'app-<appId>')，与「外观」入口同构。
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
  template: `<section class="shell-card"><div class="shell-card-head"><h3 class="shell-card-title">{{ title }}</h3><slot name="action" /></div><slot /></section>`,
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
  it('只渲染入口卡：标题 + 打开按钮（卡头同一行），不渲染应用描述 / 不内嵌应用面板', () => {
    const wrapper = mountSection()

    expect(wrapper.find('.shell-card-title').text()).toBe('Nest AI 助手')
    expect(wrapper.text(), '入口卡不再渲染应用声明的 description').not.toContain(
      '全局悬浮球、模型供应商与对话设置',
    )
    expect(
      wrapper.find('.shell-card-head [data-testid="settings-app-panel-open"]').exists(),
      '打开按钮必须落在标题行（卡头动作槽）',
    ).toBe(true)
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
