/**
 * 桌面壳关闭方式选择弹窗行为锁
 *
 * 契约（真源 = ShellDialogLayer close-choice 分支 + bootstrap/window_close）：
 * - 无应用运行且偏好「每次询问」时，宿主广播 `window-close-choice-requested`；
 * - 「后台运行」只隐藏主窗口（进程驻留系统托盘），「直接关闭」走 confirm_window_close；
 * - 勾选「不再提示」才把本次选择写入 ui.close_behavior（quit / tray）。
 */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'

const mocks = vi.hoisted(() => ({
  dialog: { value: null as string | null },
  dialogAppId: { value: null as string | null },
  quitInProgress: { value: false },
  installTarget: { value: null as unknown },
  plugins: { value: [] as Array<{ id: string; name?: string; state: string; kind?: string }> },
  windowLabel: 'main',
  hide: vi.fn(async () => {}),
  closeHandler: null as ((event: { payload: unknown }) => void) | null,
  choiceHandler: null as ((event: { payload: unknown }) => void) | null,
  unlisten: vi.fn(),
  listen: vi.fn(async (name: string, handler: (event: { payload: unknown }) => void) => {
    if (name === 'window-close-requested') mocks.closeHandler = handler
    if (name === 'window-close-choice-requested') mocks.choiceHandler = handler
    return mocks.unlisten
  }),
  invoke: vi.fn(async () => undefined),
  saveSettings: vi.fn(async () => {}),
}))

vi.mock('@tauri-apps/api/event', () => ({ listen: mocks.listen }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }))
vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({ label: mocks.windowLabel, hide: mocks.hide }),
}))
vi.mock('@/utils/frontendLogger', () => ({
  logger: { warn: vi.fn(), error: vi.fn() },
}))
vi.mock('@/utils/appCommands', () => ({
  ensureHostCredential: vi.fn(async () => 'test-host-credential'),
}))
vi.mock('@/stores/settings', () => ({
  useSettingsStore: () => ({ saveSettings: mocks.saveSettings }),
}))
vi.mock('@/shell/composables/useShellState', () => ({
  useShellState: () => ({
    dialog: mocks.dialog,
    dialogAppId: mocks.dialogAppId,
    quitInProgress: mocks.quitInProgress,
    installTarget: mocks.installTarget,
  }),
}))
vi.mock('@/shell/composables/useShellApps', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/shell/composables/useShellApps')>()
  return {
    ...actual,
    useShellApps: () => ({
      plugins: mocks.plugins,
      appOf: () => undefined,
      busyId: { value: null },
      installing: { value: false },
    }),
  }
})
vi.mock('vue-i18n', async (importOriginal) => {
  const actual = await importOriginal<typeof import('vue-i18n')>()
  return { ...actual, useI18n: () => ({ t: (key: string) => key }) }
})

import ShellDialogLayer from '@/shell/components/ShellDialogLayer.vue'

function mountLayer() {
  return mount(ShellDialogLayer, {
    global: { stubs: { teleport: true, ShellIcon: true } },
  })
}

function buttonByText(wrapper: ReturnType<typeof mountLayer>, text: string) {
  return wrapper.findAll('button').find((b) => b.text().includes(text))
}

beforeEach(() => {
  mocks.dialog.value = null
  mocks.dialogAppId.value = null
  mocks.quitInProgress.value = false
  mocks.installTarget.value = null
  mocks.plugins.value = []
  mocks.windowLabel = 'main'
  mocks.closeHandler = null
  mocks.choiceHandler = null
  mocks.hide.mockClear()
  mocks.listen.mockClear()
  mocks.unlisten.mockClear()
  mocks.invoke.mockClear()
  mocks.invoke.mockResolvedValue(undefined)
  mocks.saveSettings.mockClear()
  mocks.saveSettings.mockResolvedValue(undefined)
})

describe('关闭方式选择弹窗', () => {
  it('主窗口收到 window-close-choice-requested 时打开选择面', async () => {
    mountLayer()
    await flushPromises()

    expect(mocks.listen).toHaveBeenCalledWith('window-close-choice-requested', expect.any(Function))
    mocks.choiceHandler?.({ payload: undefined })
    await flushPromises()

    expect(mocks.dialog.value).toBe('close-choice')
  })

  it('选择「后台运行」只隐藏窗口，未勾选时不写偏好', async () => {
    mocks.dialog.value = 'close-choice'
    const wrapper = mountLayer()
    await flushPromises()

    await buttonByText(wrapper, 'shell.dialog.closeChoice.tray')!.trigger('click')
    await flushPromises()

    expect(mocks.hide).toHaveBeenCalledTimes(1)
    expect(mocks.dialog.value).toBe(null)
    expect(mocks.saveSettings).not.toHaveBeenCalled()
    expect(mocks.invoke).not.toHaveBeenCalled()
  })

  it('勾选「不再提示」后选择后台运行会持久化 tray 偏好', async () => {
    mocks.dialog.value = 'close-choice'
    const wrapper = mountLayer()
    await flushPromises()

    await wrapper.find('input[type="checkbox"]').setValue(true)
    await buttonByText(wrapper, 'shell.dialog.closeChoice.tray')!.trigger('click')
    await flushPromises()

    expect(mocks.saveSettings).toHaveBeenCalledWith({ ui: { close_behavior: 'tray' } })
    expect(mocks.hide).toHaveBeenCalledTimes(1)
  })

  it('勾选「不再提示」后选择直接关闭会持久化 quit 并走宿主优雅退出', async () => {
    mocks.dialog.value = 'close-choice'
    const wrapper = mountLayer()
    await flushPromises()

    await wrapper.find('input[type="checkbox"]').setValue(true)
    await buttonByText(wrapper, 'shell.dialog.closeChoice.quit')!.trigger('click')
    await flushPromises()

    expect(mocks.saveSettings).toHaveBeenCalledWith({ ui: { close_behavior: 'quit' } })
    expect(mocks.invoke).toHaveBeenCalledWith('confirm_window_close', {
      credential: 'test-host-credential',
    })
    expect(mocks.dialog.value).toBe('exit')
    // mock 的 dialog 不是响应式对象，进度态从壳状态断言（真实壳里是 ref）
    expect(mocks.quitInProgress.value).toBe(true)
  })

  it('直接关闭未勾选「不再提示」时只退出、不写偏好', async () => {
    mocks.dialog.value = 'close-choice'
    const wrapper = mountLayer()
    await flushPromises()

    await buttonByText(wrapper, 'shell.dialog.closeChoice.quit')!.trigger('click')
    await flushPromises()

    expect(mocks.saveSettings).not.toHaveBeenCalled()
    expect(mocks.invoke).toHaveBeenCalledTimes(1)
    expect(mocks.dialog.value).toBe('exit')
  })
})
