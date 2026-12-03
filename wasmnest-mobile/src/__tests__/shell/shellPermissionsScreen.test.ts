/**
 * 权限总览：系统服务不参与授权（manifest kind L1/L2）
 *
 * 需求（2026-10-23 用户裁决）：系统服务 wasm 不需要授权，权限页的
 * 待审批分区、应用列表与空态都不得出现系统服务；业务应用照常展示。
 *
 * 2026-12-03 用户裁决：删除「按应用 / 按权限」视图切换，总览只保留应用清单；
 * 点击应用行进入应用详情查看申请过的权限。
 */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { ref } from 'vue'
import type { Ref } from 'vue'
import type { ShellApp, ShellPermissionGrant } from '@/shell/types'

const mocks = vi.hoisted(() => ({
  apps: null as unknown as Ref<ShellApp[]>,
  openDetail: vi.fn(),
}))

vi.mock('@/shell/composables/useShellApps', () => ({
  useShellApps: () => ({
    apps: mocks.apps,
    approveApp: vi.fn(async () => true),
    launch: vi.fn(async () => true),
  }),
}))

vi.mock('@/shell/composables/useShellNavigation', () => ({
  useShellNavigation: () => ({
    params: ref({}),
    back: vi.fn(),
    openDetail: mocks.openDetail,
    openApp: vi.fn(),
  }),
}))

vi.mock('@/shell/composables/useToast', () => ({
  useToast: () => ({ error: vi.fn(), success: vi.fn() }),
}))

vi.mock('vue-i18n', async (importOriginal) => {
  const actual = await importOriginal<typeof import('vue-i18n')>()
  return { ...actual, useI18n: () => ({ t: (key: string) => key }) }
})

import ShellPermissionsScreen from '@/shell/components/screens/ShellPermissionsScreen.vue'

function grant(key: string, granted = true): ShellPermissionGrant {
  return { key, granted }
}

function app(
  id: string,
  name: string,
  overrides: Partial<ShellApp> & { permissions?: ShellPermissionGrant[] } = {},
): ShellApp {
  return {
    id,
    name,
    version: '1.0.0',
    state: 'disabled',
    permissions: [],
    contributions: {},
    ...overrides,
  }
}

function mountScreen() {
  return mount(ShellPermissionsScreen, {
    global: { stubs: { ShellAppIcon: true } },
  })
}

beforeEach(() => {
  mocks.apps = ref([])
  vi.clearAllMocks()
})

describe('权限总览：仅按应用展示', () => {
  it('系统服务不渲染，业务应用照常渲染', () => {
    mocks.apps.value = [
      app('com.wasmnest.monitor', 'Monitor', {
        kind: 'internal-business',
        permissions: [grant('metrics:read')],
      }),
      app('com.wasmnest.auth-center', 'Auth Center', {
        kind: 'basic-service',
        permissions: [grant('network:http')],
      }),
      app('com.wasmnest.bedcode', 'BedCode', {
        kind: 'business-app',
        permissions: [grant('fs:read')],
      }),
    ]

    const wrapper = mountScreen()
    const text = wrapper.text()

    expect(text).toContain('BedCode')
    expect(text).not.toContain('Monitor')
    expect(text).not.toContain('Auth Center')
  })

  it('不渲染按应用 / 按权限视图切换', () => {
    mocks.apps.value = [
      app('com.wasmnest.bedcode', 'BedCode', {
        kind: 'business-app',
        permissions: [grant('fs:read')],
      }),
    ]

    const wrapper = mountScreen()

    expect(wrapper.find('.shell-segmented').exists()).toBe(false)
    expect(wrapper.text()).not.toContain('shell.permissions.viewApps')
    expect(wrapper.text()).not.toContain('shell.permissions.viewGroups')
  })

  it('点击应用行进入应用详情（申请过的权限在详情里展示）', async () => {
    mocks.apps.value = [
      app('com.wasmnest.bedcode', 'BedCode', {
        kind: 'business-app',
        permissions: [grant('fs:read')],
      }),
    ]

    const wrapper = mountScreen()
    const row = wrapper.findAll('button').find((b) => b.text().includes('BedCode'))
    expect(row, '应用行必须在场').toBeDefined()

    await row!.trigger('click')

    expect(mocks.openDetail).toHaveBeenCalledWith('com.wasmnest.bedcode')
  })

  it('待审批分区：系统服务不进审批列表，业务应用照常', () => {
    mocks.apps.value = [
      app('com.wasmnest.monitor', 'Monitor', {
        kind: 'internal-business',
        state: 'approval',
        permissions: [grant('metrics:read')],
      }),
      app('com.wasmnest.bedcode', 'BedCode', {
        kind: 'business-app',
        state: 'approval',
        permissions: [grant('fs:read')],
      }),
    ]

    const wrapper = mountScreen()
    const text = wrapper.text()

    expect(text).toContain('shell.permissions.pending')
    expect(text).toContain('BedCode')
    expect(text).not.toContain('Monitor')
  })

  it('只有系统服务：落空态，不误报有可管理应用', () => {
    mocks.apps.value = [
      app('com.wasmnest.monitor', 'Monitor', {
        kind: 'internal-business',
        permissions: [grant('metrics:read')],
      }),
    ]

    const wrapper = mountScreen()
    expect(wrapper.text()).toContain('mobile.plugin.noPermissions')
    expect(wrapper.text()).not.toContain('Monitor')
    expect(wrapper.text()).not.toContain('metrics:read')
  })
})
