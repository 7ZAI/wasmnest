/**
 * 移动壳「应用详情」系统服务守卫（manifest kind）
 *
 * 需求（spec `.scratch/2026-10-22-monitor-system-service` §3.2 / §3.3 + 2026-10-23 裁决）：
 * - 系统服务（L1/L2）不渲染卸载入口，即便数据源声明支持卸载；
 * - 系统服务显示自启开关（默认开由宿主 `isAutostart` 给出，UI 不伪造）；
 * - 切换自启写偏好：成功后更新本地态，失败不改（不制造「看起来开了」的假成功）；
 * - 权限清单统一只读（2026-11-04 与桌面端对齐）：系统服务与业务应用都
 *   **不渲染任何逐项开关**；分区说明 / 只读提示等次级文字按布局自解释口径退役；
 * - 权限行逐条展示用途描述（2026-12-03 用户裁决，与桌面端审批弹窗同口径）；
 * - 停止动作按 kind 分词语：服务说「停止服务」（`shell.detail.stopService`）。
 */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import type { Ref } from 'vue'
import { ref } from 'vue'
import type { ShellApp } from '@/shell/types'

const mocks = vi.hoisted(() => ({
  params: null as unknown as Ref<Record<string, unknown>>,
  app: null as unknown as ShellApp | null,
  supportsRemove: true,
  supportsAutostart: true,
  autostartValue: true,
  autostartSetOk: true,
  setAutostart: vi.fn(async () => true),
  removeApp: vi.fn(async () => true),
  toastSuccess: vi.fn(),
  toastError: vi.fn(),
  back: vi.fn(),
  openApp: vi.fn(),
  stopSpy: vi.fn(async () => {}),
}))

vi.mock('@/shell/composables/useShellApps', () => ({
  useShellApps: () => ({
    getApp: () => mocks.app,
    supportsRemove: () => mocks.supportsRemove,
    removeApp: (...args: unknown[]) => mocks.removeApp(...args as [string, boolean?]),
    supportsAutostart: () => mocks.supportsAutostart,
    isAutostart: async () => mocks.autostartValue,
    setAutostart: (...args: unknown[]) => mocks.setAutostart(...args as []),
    stop: (...args: unknown[]) => mocks.stopSpy(...args as []),
    approveApp: vi.fn(async () => {}),
    launch: vi.fn(async () => {}),
  }),
}))

vi.mock('@/shell/composables/useShellNavigation', () => ({
  useShellNavigation: () => ({
    params: mocks.params,
    back: mocks.back,
    openApp: mocks.openApp,
  }),
}))

vi.mock('@/shell/composables/useToast', () => ({
  useToast: () => ({ success: mocks.toastSuccess, error: mocks.toastError }),
}))

vi.mock('vue-i18n', async (importOriginal) => {
  const actual = await importOriginal<typeof import('vue-i18n')>()
  return { ...actual, useI18n: () => ({ t: (key: string) => key }) }
})

import ShellAppDetailScreen from '@/shell/components/screens/ShellAppDetailScreen.vue'

function serviceApp(kind = 'internal-business'): ShellApp {
  return {
    id: 'com.wasmnest.monitor',
    name: 'Monitor',
    version: '0.1.0',
    state: 'disabled',
    kind,
    // 带一条真实声明：服务仍展示权限清单，但不得渲染任何开关
    permissions: [{ key: 'metrics:read', granted: true }],
    contributions: {},
  }
}

function businessApp(): ShellApp {
  return {
    id: 'com.wasmnest.file-transfer',
    name: 'File Transfer',
    version: '0.1.0',
    state: 'disabled',
    kind: 'business-app',
    permissions: [],
    contributions: {},
  }
}

async function mountDetail() {
  const wrapper = mount(ShellAppDetailScreen, {
    global: { stubs: { ShellAppIcon: true, ConfirmDialog: true } },
  })
  await flushPromises()
  return wrapper
}

/** 找「停止」按钮（按 kind 文案定位；业务应用与服务的标签不同） */
function stopButton(wrapper: Awaited<ReturnType<typeof mountDetail>>) {
  return wrapper
    .findAll('button')
    .find((b) => b.text().includes('shell.detail.stopService') || b.text().includes('shell.detail.disable'))
}

/**
 * 挂载一个能记录 confirm 流的替换版 ConfirmDialog 桩：
 * 服务停止确认弹窗是否被打开（modelValue 变 true），以及确认后 emit confirm。
 */
async function mountDetailWithDialogStub() {
  const confirmModel = { value: false }
  const wrapper = mount(ShellAppDetailScreen, {
    global: {
      stubs: {
        ShellAppIcon: true,
        ConfirmDialog: {
          props: ['modelValue'],
          emits: ['update:modelValue', 'confirm'],
          template: `
            <div v-if="modelValue" class="dialog-stub">
              <button class="dialog-confirm" @click="$emit('confirm')">confirm</button>
              <button class="dialog-cancel" @click="$emit('update:modelValue', false)">cancel</button>
            </div>`,
        },
      },
    },
  })
  await flushPromises()
  return { wrapper, confirmModel }
}

/** 自启开关（Toggle 渲染为 checkbox；按文案定位所属分组） */
function autostartCheckbox(wrapper: Awaited<ReturnType<typeof mountDetail>>) {
  const headings = wrapper.findAll('h2')
  const section = headings.find((h) => h.text() === 'shell.apps.autostart')
  if (!section) return null
  // ShellSection 是标题行；开关在紧随其后的分组卡里
  const group = section.element.parentElement?.parentElement?.nextElementSibling
  return group ? wrapper.findAll('input[type="checkbox"]').find((el) => group.contains(el.element)) ?? null : null
}

/** 详情页全部开关（Toggle 一律渲染为 checkbox；权限清单只读，现只剩自启） */
function allToggles(wrapper: Awaited<ReturnType<typeof mountDetail>>) {
  return wrapper.findAll('input[type="checkbox"]')
}

beforeEach(() => {
  vi.clearAllMocks()
  mocks.params = ref({ appId: 'com.wasmnest.monitor' })
  mocks.app = serviceApp()
  mocks.supportsRemove = true
  mocks.supportsAutostart = true
  mocks.autostartValue = true
  mocks.autostartSetOk = true
  mocks.setAutostart.mockImplementation(async () => mocks.autostartSetOk)
})

describe('系统服务详情：不可卸载 + 自启可关', () => {
  it('服务不渲染卸载入口（即便数据源声明可卸载）', async () => {
    const wrapper = await mountDetail()
    expect(wrapper.text()).not.toContain('shell.detail.uninstall')
    expect(wrapper.text()).toContain('shell.detail.stopService')
  })

  it('业务应用仍渲染卸载入口', async () => {
    mocks.params.value = { appId: 'com.wasmnest.file-transfer' }
    mocks.app = businessApp()

    const wrapper = await mountDetail()
    expect(wrapper.text()).toContain('shell.detail.uninstall')
  })

  it('卸载确认缺省删除应用数据：removeApp(id, false)', async () => {
    mocks.params.value = { appId: 'com.wasmnest.file-transfer' }
    mocks.app = businessApp()

    const { wrapper } = await mountDetailWithDialogStub()
    const uninstall = wrapper
      .findAll('button')
      .find((b) => b.text().includes('shell.detail.uninstall'))
    expect(uninstall, '卸载入口必须在位').toBeDefined()
    await uninstall!.trigger('click')
    await flushPromises()

    await wrapper.find('.dialog-confirm').trigger('click')
    await flushPromises()

    expect(mocks.removeApp).toHaveBeenCalledWith('com.wasmnest.file-transfer', false)
  })

  it('卸载成功后应用已从注册表消失，提示仍用动作前快照', async () => {
    mocks.params.value = { appId: 'com.wasmnest.file-transfer' }
    mocks.app = businessApp()
    // 回归（2026-12-06 真机）：removeApp 成功后 clearApp + refresh 会让 app
    // 计算属性变 undefined；成功提示若现取 app.value.name 会抛
    // "Cannot read properties of undefined (reading 'name')"。
    mocks.removeApp.mockImplementationOnce(async () => {
      mocks.app = null
      return true
    })

    const { wrapper } = await mountDetailWithDialogStub()
    const uninstall = wrapper
      .findAll('button')
      .find((b) => b.text().includes('shell.detail.uninstall'))
    expect(uninstall, '卸载入口必须在位').toBeDefined()
    await uninstall!.trigger('click')
    await flushPromises()
    await wrapper.find('.dialog-confirm').trigger('click')
    await flushPromises()

    // i18n 的 t 在 toast 前完成插值；这里只断言成功提示已到达。
    // 若 handleRemove 现取 app.value.name，会在 t 之前抛错，本断言随之失败。
    expect(mocks.toastSuccess).toHaveBeenCalledWith('shell.apps.uninstallSuccess')
    expect(mocks.toastError).not.toHaveBeenCalled()
    expect(mocks.back).toHaveBeenCalled()
  })

  it('服务显示自启开关并反映宿主偏好（默认开）', async () => {
    const wrapper = await mountDetail()
    const checkbox = autostartCheckbox(wrapper)
    expect(checkbox, '服务详情必须显示自启开关').not.toBeNull()
    expect((checkbox!.element as HTMLInputElement).checked).toBe(true)
  })

  it('关闭自启 → 写偏好 (id, false)，成功后开关变关', async () => {
    const wrapper = await mountDetail()
    const checkbox = autostartCheckbox(wrapper)
    expect(checkbox).not.toBeNull()

    await checkbox!.trigger('change')
    await flushPromises()

    expect(mocks.setAutostart).toHaveBeenCalledWith('com.wasmnest.monitor', false)
    expect((autostartCheckbox(wrapper)!.element as HTMLInputElement).checked).toBe(false)
  })

  it('写偏好失败 → 开关回到真实偏好，不伪造成功', async () => {
    mocks.autostartSetOk = false
    const wrapper = await mountDetail()
    const checkbox = autostartCheckbox(wrapper)

    await checkbox!.trigger('change')
    await flushPromises()

    expect(mocks.setAutostart).toHaveBeenCalledWith('com.wasmnest.monitor', false)
    expect((autostartCheckbox(wrapper)!.element as HTMLInputElement).checked).toBe(true)
  })

  it('数据源不支持自启 → 不渲染自启分区（不显示点了没反应的开关）', async () => {
    mocks.supportsAutostart = false

    const wrapper = await mountDetail()
    expect(wrapper.text()).not.toContain('shell.apps.autostart')
  })

  it('服务详情不渲染任何权限开关：权限词与用途描述仍逐条展示', async () => {
    const wrapper = await mountDetail()
    // 只剩自启一个开关；声明的 metrics:read 仍以只读行呈现（信息不隐藏）
    expect(allToggles(wrapper)).toHaveLength(1)
    expect(wrapper.text()).toContain('metrics:read')
    expect(wrapper.text()).toContain('mobile.plugin.perm.metricsRead.desc')
    expect(wrapper.text()).not.toContain('shell.detail.permissionUnsupported')
  })

  it('业务应用权限也只读：清单与用途描述保留，不再渲染逐项开关', async () => {
    mocks.params.value = { appId: 'com.wasmnest.file-transfer' }
    mocks.app = { ...businessApp(), permissions: [{ key: 'fs:write', granted: true }] }

    const wrapper = await mountDetail()
    // 只剩自启一个开关；权限词与用途描述仍逐条展示（信息不隐藏）
    expect(allToggles(wrapper)).toHaveLength(1)
    expect(wrapper.text()).toContain('fs:write')
    expect(wrapper.text()).toContain('mobile.plugin.perm.fsWrite.desc')
    expect(wrapper.text()).not.toContain('shell.detail.permissionServiceFixed')
    expect(wrapper.text()).not.toContain('shell.detail.permissionUnsupported')
  })

  it('详情页不渲染分区说明与只读提示：布局自解释', async () => {
    // 退役面反向锁：分区说明 / 行内提示 / 只读说明 / 授权记录占位文案不得回接
    const retired = [
      'shell.apps.autostartHint',
      'shell.apps.systemServiceHint',
      'shell.detail.permissionsNote',
      'shell.detail.permissionsReadonly',
      'shell.detail.permissionServiceFixed',
      'shell.detail.grants',
      'shell.detail.grantsNote',
      'shell.detail.grantsEmpty',
    ]
    for (const app of [serviceApp(), businessApp()]) {
      mocks.app = app
      const wrapper = await mountDetail()
      for (const key of retired) {
        expect(wrapper.text(), `${key} 不得回接`).not.toContain(key)
      }
      wrapper.unmount()
    }
  })

  it('业务应用的停止按钮仍为「停用应用」', async () => {
    mocks.params.value = { appId: 'com.wasmnest.file-transfer' }
    mocks.app = businessApp()

    const wrapper = await mountDetail()
    expect(wrapper.text()).toContain('shell.detail.disable')
    expect(wrapper.text()).not.toContain('shell.detail.stopService')
  })
})

describe('停止按钮可用性：只在可能持有运行时实例时可点', () => {
  it('未运行态（已停用 / 未启动 / 待审批）→ 停止按钮禁用', async () => {
    for (const state of ['disabled', 'stopped', 'approval'] as const) {
      mocks.app = { ...serviceApp(), state }
      const wrapper = await mountDetail()
      const btn = stopButton(wrapper)
      expect(btn, `state=${state} 时仍应渲染停止按钮（禁用而不是消失）`).toBeDefined()
      expect(
        (btn!.element as HTMLButtonElement).disabled,
        `state=${state} 时没有可停止的对象，按钮必须禁用`,
      ).toBe(true)
      wrapper.unmount()
    }
  })

  it('运行中 → 停止按钮可点', async () => {
    mocks.app = { ...serviceApp(), state: 'running' }
    const wrapper = await mountDetail()
    expect((stopButton(wrapper)!.element as HTMLButtonElement).disabled).toBe(false)
  })

  it('可点态用危险红（红字红描边），禁用态回中性灰', async () => {
    mocks.app = { ...serviceApp(), state: 'running' }
    const wrapper = await mountDetail()
    const classes = stopButton(wrapper)!.classes()
    expect(classes).toContain('text-[var(--mobile-error)]')
    expect(classes).toContain('border-[var(--mobile-error)]')
    expect(classes).toContain('disabled:border-[var(--mobile-border)]')
    expect(classes).toContain('disabled:text-[var(--mobile-text-disabled)]')
    wrapper.unmount()
  })

  it('失败态 → 保留停止入口（清理残留 / 重试停止）', async () => {
    mocks.app = { ...serviceApp(), state: 'error' }
    const wrapper = await mountDetail()
    expect((stopButton(wrapper)!.element as HTMLButtonElement).disabled).toBe(false)
  })
})

describe('系统服务停止：先弹确认，确认后才停（业务应用直停）', () => {
  beforeEach(() => {
    // 停止动作只对运行中的应用开放：动作类用例的前置状态
    mocks.app = { ...serviceApp(), state: 'running' }
  })

  it('服务点「停止服务」→ 弹确认，不直接停止', async () => {
    const { wrapper } = await mountDetailWithDialogStub()
    const btn = stopButton(wrapper)
    expect(btn).toBeDefined()
    await btn!.trigger('click')
    await flushPromises()

    expect(mocks.stopSpy).not.toHaveBeenCalled()
    expect(wrapper.find('.dialog-stub').exists(), '服务停止必须先弹确认弹窗').toBe(true)
  })

  it('确认 → 才执行 stop(appId)', async () => {
    const { wrapper } = await mountDetailWithDialogStub()
    await stopButton(wrapper)!.trigger('click')
    await flushPromises()

    await wrapper.find('.dialog-confirm').trigger('click')
    await flushPromises()

    expect(mocks.stopSpy).toHaveBeenCalledTimes(1)
    expect(mocks.stopSpy).toHaveBeenCalledWith('com.wasmnest.monitor')
  })

  it('取消 → 不执行 stop', async () => {
    const { wrapper } = await mountDetailWithDialogStub()
    await stopButton(wrapper)!.trigger('click')
    await flushPromises()

    await wrapper.find('.dialog-cancel').trigger('click')
    await flushPromises()

    expect(mocks.stopSpy).not.toHaveBeenCalled()
    expect(wrapper.find('.dialog-stub').exists()).toBe(false)
  })

  it('业务应用点「停用应用」→ 直接停止，不弹确认', async () => {
    mocks.params.value = { appId: 'com.wasmnest.file-transfer' }
    mocks.app = { ...businessApp(), state: 'running' }

    const { wrapper } = await mountDetailWithDialogStub()
    await stopButton(wrapper)!.trigger('click')
    await flushPromises()

    expect(mocks.stopSpy).toHaveBeenCalledTimes(1)
    expect(mocks.stopSpy).toHaveBeenCalledWith('com.wasmnest.file-transfer')
    expect(wrapper.find('.dialog-stub').exists()).toBe(false)
  })
})
