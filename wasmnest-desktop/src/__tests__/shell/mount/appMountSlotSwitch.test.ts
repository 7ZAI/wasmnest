import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'

/**
 * 挂载槽换应用契约（多任务卡片切换的回归锁）
 *
 * 现象：多任务面板里点 ai-chatbox 卡片，界面仍是 bedcode。
 * 根因：`ShellHost` 的应用分支只渲染**一个** `<AppMountSlot>`，bedcode → ai-chatbox 时
 * Vue 复用同一实例、只改 props——`onMounted` 不会再跑，旧组件只 watcher 了 `route`
 *（把换应用寄望于「组件重建」）。于是旧 app 的 DOM 留在槽里，新 app 从未 mount。
 *
 * 本测试直接驱动 props：
 *   - 挂载时按 A 装载；
 *   - 换 appId 为 B → 必须 detach(A) + mount(B)（反例：只改 props 也能"看起来正常"）；
 *   - 同一 appId 内换 route → 只通知应用，不重建实例；
 *   - 卸载组件 → 只摘槽（detach），**不销毁**（表面保活，2026-10-23）；
 *   - 切回已保活实例 → attach 复用，不重新装载 / 不换发令牌 / 不闪加载面。
 */

// ==================== 模块桩（挂载槽依赖宿主面 env 的全部取数口） ====================
const mountAppBundle = vi.hoisted(() => vi.fn())
const notifyAppRoute = vi.hoisted(() => vi.fn(async () => {}))
const rememberAppRoute = vi.hoisted(() => vi.fn())
const hasAppSurface = vi.hoisted(() => vi.fn(() => false))
const attachAppSurface = vi.hoisted(() => vi.fn(() => true))
const detachAppBundle = vi.hoisted(() => vi.fn(() => true))
const disposeAppBundle = vi.hoisted(() => vi.fn(async () => {}))
const listAppSurfaces = vi.hoisted(() => vi.fn(() => [] as string[]))
// 挂载换发令牌（不信任页面内存缓存）：AppMountSlot 首次装载前必经
const refreshChannelToken = vi.hoisted(() => vi.fn(async () => {}))
// 缩放飞行落地（多任务点卡切换时目标实例从卡片飞回槽）：默认立即兑现
const whenAppSurfaceLanded = vi.hoisted(() => vi.fn(async (_appId: string) => {}))

vi.mock('@/shell/mount/useAppMount', () => ({
  useAppMount: () => ({
    mountAppBundle,
    hasAppSurface,
    attachAppSurface,
    detachAppBundle,
    disposeAppBundle,
    listAppSurfaces,
    notifyAppRoute,
  }),
  MOUNT_CONTRACT: '1',
  mountAppMonitorPanel: vi.fn(),
  whenAppSurfaceLanded,
}))
vi.mock('@/shell/mount/appSession', () => ({ rememberAppRoute }))
vi.mock('@/utils/appCommands', () => ({
  refreshChannelToken,
  appInvoke: vi.fn(async () => null),
  appStorageGet: vi.fn(async () => undefined),
  appStorageSet: vi.fn(async () => {}),
  appStorageDelete: vi.fn(async () => {}),
}))
vi.mock('@/utils/invoke', () => ({ invoke: vi.fn(async () => null) }))
vi.mock('@/stores/settings', () => ({
  useSettingsStore: () => ({ settings: { ui: { language: 'zh-CN', theme: 'dark' } } }),
}))
vi.mock('@/composables/usePlatform', () => ({
  usePlatform: () => ({ platformInfo: { value: { isDesktop: true, isMobile: false } } }),
}))
// 只替换 useRouter（组件用 push 处理 app 的 navigate 事件），保留真实实现供其它模块用
vi.mock('vue-router', async (importOriginal) => {
  const actual = await importOriginal<typeof import('vue-router')>()
  return { ...actual, useRouter: () => ({ push: vi.fn() }) }
})
// 同上：useI18n 返回 key 原文，createI18n 保留（src/i18n 仍在导入图里）
vi.mock('vue-i18n', async (importOriginal) => {
  const actual = await importOriginal<typeof import('vue-i18n')>()
  return { ...actual, useI18n: () => ({ t: (key: string) => key }) }
})

import AppMountSlot from '@/shell/mount/AppMountSlot.vue'

const APP_A = 'com.wasmnest.bedcode'
const APP_B = 'com.wasmnest.ai-chatbox'

/** 每次挂载返回一个可断言卸载的句柄 */
function makeHandle() {
  return { unmount: vi.fn(async () => {}) }
}

describe('AppMountSlot 换应用（多任务切换）', () => {
  let wrapper: VueWrapper | null = null

  beforeEach(() => {
    mountAppBundle.mockReset()
    notifyAppRoute.mockClear()
    rememberAppRoute.mockClear()
    refreshChannelToken.mockClear()
    hasAppSurface.mockReset()
    hasAppSurface.mockReturnValue(false)
    attachAppSurface.mockClear()
    detachAppBundle.mockClear()
    disposeAppBundle.mockClear()
    listAppSurfaces.mockClear()
    whenAppSurfaceLanded.mockReset().mockResolvedValue(undefined)
    mountAppBundle.mockImplementation(async () => makeHandle())
  })

  afterEach(() => {
    wrapper?.unmount()
    wrapper = null
  })

  /** 以 appId A / route /a 挂载并等装载完成 */
  async function mountWith(appId: string, route: string): Promise<void> {
    wrapper = mount(AppMountSlot, { props: { appId, route }, attachTo: document.body })
    await flushPromises()
  }

  it('挂载时按 appId 装载（env.appId 不得串用别的应用）', async () => {
    await mountWith(APP_A, '/sessions')
    expect(mountAppBundle).toHaveBeenCalledTimes(1)
    // 挂载 = 身份重绑：必须强制换发令牌，不能复用页面内存里的旧缓存
    expect(refreshChannelToken).toHaveBeenCalledWith(APP_A)
    const env = mountAppBundle.mock.calls[0][1] as {
      appId: string
      initialRoute: string
      mountContract: string
    }
    expect(env.appId).toBe(APP_A)
    expect(env.initialRoute).toBe('/sessions')
    // 契约版本必须由宿主注入（与 useAppMount 的 MOUNT_CONTRACT 同一值）
    expect(env.mountContract).toBe('1')
  })

  it('换 appId（复用同一实例）→ 先摘旧实例再装载新实例', async () => {
    await mountWith(APP_A, '/sessions')

    await wrapper!.setProps({ appId: APP_B, route: '/chat' })
    await flushPromises()

    expect(detachAppBundle, '旧应用必须摘槽（否则旧 DOM 留在槽里）').toHaveBeenCalledWith(APP_A)
    expect(disposeAppBundle, '切应用 ≠ 停用：不得销毁旧实例').not.toHaveBeenCalled()
    expect(mountAppBundle, '新应用必须重新装载').toHaveBeenCalledTimes(2)
    const env = mountAppBundle.mock.calls[1][1] as { appId: string; initialRoute: string }
    expect(env.appId).toBe(APP_B)
    expect(env.initialRoute).toBe('/chat')
    // 首次装载走暂存：旧实例继续占位到新实例就绪（换位在同一帧，不闪壁纸）
    expect(mountAppBundle.mock.calls[1][2]).toEqual({ staged: true })
  })

  it('首次装载新应用期间旧实例保留在槽里（就绪后一次性换位，不闪壁纸）', async () => {
    await mountWith(APP_A, '/sessions')
    detachAppBundle.mockClear()

    let release: (() => void) | null = null
    mountAppBundle.mockImplementation(
      () =>
        new Promise((resolve) => {
          release = () => resolve(makeHandle())
        }),
    )

    await wrapper!.setProps({ appId: APP_B, route: '/chat' })
    await flushPromises()

    expect(
      detachAppBundle,
      '新应用未就绪前旧实例必须继续挂槽（提前摘会让整页空成壁纸）',
    ).not.toHaveBeenCalledWith(APP_A)

    release?.()
    await flushPromises()

    expect(detachAppBundle, '新实例就绪后再摘旧实例').toHaveBeenCalledWith(APP_A)
    expect((wrapper!.vm as unknown as { status: string }).status).toBe('mounted')
  })

  it('同一 appId 内换 route → 只通知应用消化，不重建实例（反例）', async () => {
    await mountWith(APP_A, '/sessions')
    mountAppBundle.mockClear()

    await wrapper!.setProps({ route: '/tasks' })
    await flushPromises()

    expect(notifyAppRoute).toHaveBeenCalledWith(APP_A, '/tasks')
    expect(mountAppBundle, '同应用换页不该重新 mount').not.toHaveBeenCalled()
    expect(detachAppBundle).not.toHaveBeenCalled()
    expect(disposeAppBundle).not.toHaveBeenCalled()
  })

  it('卸载组件 → 只摘槽，不销毁当前实例（壳卸载 ≠ 应用停用）', async () => {
    await mountWith(APP_A, '/sessions')
    wrapper!.unmount()
    wrapper = null
    await flushPromises()
    expect(detachAppBundle).toHaveBeenCalledWith(APP_A)
    expect(disposeAppBundle, '只有应用离开运行态才销毁').not.toHaveBeenCalled()
  })

  it('切回已保活实例 → attach 复用，不重新装载、不换发令牌', async () => {
    hasAppSurface.mockReturnValue(true)

    await mountWith(APP_A, '/sessions')

    expect(attachAppSurface).toHaveBeenCalledWith(expect.any(HTMLElement), APP_A)
    expect(mountAppBundle, '保活实例不得重复 mount（会丢状态 + 换令牌）').not.toHaveBeenCalled()
    expect(refreshChannelToken, '切回不换发令牌（会作废实例正在用的身份）').not.toHaveBeenCalled()
    // 后台期间宿主路由可能变过：回来仍要同步一次
    expect(notifyAppRoute).toHaveBeenCalledWith(APP_A, '/sessions')
  })

  it('切回已保活实例不经过加载面（原样回来，不闪加载）', async () => {
    hasAppSurface.mockReturnValue(true)

    await mountWith(APP_A, '/sessions')

    expect((wrapper!.vm as unknown as { status: string }).status).toBe('mounted')
    expect(wrapper!.find('.app-mount-status').exists(), '保活切回不应出现加载 / 失败面').toBe(false)
  })

  it('目标实例正从多任务卡飞回槽：落地前不换位（不把飞行中的页面摘走）', async () => {
    await mountWith(APP_A, '/sessions')
    detachAppBundle.mockClear()
    attachAppSurface.mockClear()

    let land: (() => void) | null = null
    whenAppSurfaceLanded.mockImplementation(
      (appId: string) =>
        new Promise<void>((resolve) => {
          if (appId === APP_B) land = resolve
          else resolve()
        }),
    )
    hasAppSurface.mockImplementation((appId: string) => appId === APP_B)

    await wrapper!.setProps({ appId: APP_B, route: '/chat' })
    await flushPromises()

    expect(whenAppSurfaceLanded).toHaveBeenCalledWith(APP_B)
    expect(detachAppBundle, '目标还在飞：旧实例留在卡里随层淡出').not.toHaveBeenCalledWith(APP_A)
    expect(attachAppSurface).not.toHaveBeenCalled()

    land?.()
    await flushPromises()

    expect(detachAppBundle).toHaveBeenCalledWith(APP_A)
    expect(attachAppSurface).toHaveBeenCalledWith(expect.any(HTMLElement), APP_B)
  })

  it('飞行途中又切走：过期的落地等待不得把旧目标挂到槽上', async () => {
    await mountWith(APP_A, '/sessions')
    attachAppSurface.mockClear()

    let land: (() => void) | null = null
    whenAppSurfaceLanded.mockImplementation(
      (appId: string) =>
        new Promise<void>((resolve) => {
          if (appId === APP_B) land = resolve
          else resolve()
        }),
    )
    hasAppSurface.mockImplementation((appId: string) => appId === APP_B || appId === APP_A)

    await wrapper!.setProps({ appId: APP_B, route: '/chat' })
    await flushPromises()
    // B 还在飞，用户又切回 A
    await wrapper!.setProps({ appId: APP_A, route: '/sessions' })
    await flushPromises()

    land?.()
    await flushPromises()

    expect(attachAppSurface.mock.calls.map((call) => call[1])).not.toContain(APP_B)
    expect(attachAppSurface).toHaveBeenLastCalledWith(expect.any(HTMLElement), APP_A)
  })

  it('首次装载新应用时原前台页正飞回槽顶位：等它落地再同帧换位', async () => {
    await mountWith(APP_A, '/sessions')
    detachAppBundle.mockClear()

    let land: (() => void) | null = null
    whenAppSurfaceLanded.mockImplementation(
      (appId: string) =>
        new Promise<void>((resolve) => {
          if (appId === APP_A) land = resolve
          else resolve()
        }),
    )

    await wrapper!.setProps({ appId: APP_B, route: '/chat' })
    await flushPromises()

    expect(mountAppBundle, '新实例已暂存就绪').toHaveBeenCalledTimes(2)
    expect(detachAppBundle, '原前台页还在飞：不能提前摘').not.toHaveBeenCalledWith(APP_A)

    land?.()
    await flushPromises()

    expect(detachAppBundle).toHaveBeenCalledWith(APP_A)
    expect(attachAppSurface).toHaveBeenCalledWith(expect.any(HTMLElement), APP_B)
  })

  it('装载在宽限期内完成 → 不出现加载面（不闪一下）', async () => {
    await mountWith(APP_A, '/sessions')

    expect((wrapper!.vm as unknown as { status: string }).status).toBe('mounted')
    expect(wrapper!.find('.app-mount-status').exists(), '快速装载不该闪加载面').toBe(false)
  })

  it('装载超过宽限期 → 才显示加载面，装载完成后收起', async () => {
    let release: (() => void) | null = null
    mountAppBundle.mockImplementation(
      () =>
        new Promise((resolve) => {
          release = () => resolve(makeHandle())
        }),
    )

    await mountWith(APP_A, '/sessions')
    expect(wrapper!.find('.app-mount-status').exists(), '宽限期内不显示').toBe(false)

    await new Promise((r) => setTimeout(r, 260))
    expect(wrapper!.find('.app-mount-status').exists(), '超过宽限期应显示加载面').toBe(true)

    release?.()
    await flushPromises()
    await new Promise((r) => setTimeout(r, 60))
    expect((wrapper!.vm as unknown as { status: string }).status).toBe('mounted')
    expect(wrapper!.find('.app-mount-status').exists(), '装载完成后加载面收起').toBe(false)
  })

  it('离开应用面（appId 置空）→ 只摘槽，不销毁', async () => {
    await mountWith(APP_A, '/sessions')

    await wrapper!.setProps({ appId: '', route: '/' })
    await flushPromises()

    expect(detachAppBundle).toHaveBeenCalledWith(APP_A)
    expect(disposeAppBundle).not.toHaveBeenCalled()
    expect((wrapper!.vm as unknown as { status: string }).status).toBe('idle')
  })

  it('连续切换：过期代次的装载不得挂到界面上', async () => {
    await mountWith(APP_A, '/sessions')

    // B 的令牌获取挂起不返回 —— 模拟"装载慢"，期间再切到 C
    let releaseSecond: (() => void) | null = null
    refreshChannelToken.mockImplementation(async (appId: string) => {
      if (appId === APP_B) {
        await new Promise<void>((resolve) => {
          releaseSecond = resolve
        })
      }
    })

    const APP_C = 'com.wasmnest.file-transfer'
    await wrapper!.setProps({ appId: APP_B, route: '/chat' })
    await flushPromises() // 让 B 的 watcher 走到「等令牌」
    await wrapper!.setProps({ appId: APP_C, route: '/transfer' })
    await flushPromises()

    // 放行 B：它会完成 env 构建，但代次已过期 → 不得 mount 到槽上
    releaseSecond?.()
    await flushPromises()

    const mountedAppIds = mountAppBundle.mock.calls.map(
      (call) => (call[1] as { appId: string }).appId,
    )
    expect(mountedAppIds, '过期代次的实例不许挂到界面上').not.toContain(APP_B)
    expect(mountedAppIds.at(-1), '最终界面必须属于最后选中的应用').toBe(APP_C)
  })
})

/**
 * DOM 所有权锁：宿主状态层与应用的挂载容器必须分离
 *
 * 应用前端是**另一个 Vue 实例**：`app.mount(container)` 会先 `container.innerHTML = ''`。
 * 若宿主的状态层（加载 / 失败面）与挂载容器同层，挂载瞬间宿主自己的 DOM 被清空
 * （vdom 仍引用着它们）→ 宿主随后 patch 该容器拿到失效容器 →
 * `TypeError: null is not an object (evaluating 't.insertBefore')` → 壳弹
 * 「发生了未知错误，详见日志」（2026-10-21 dev:host 实测）。
 */
describe('AppMountSlot DOM 所有权（状态层不得与应用挂载容器同层）', () => {
  let wrapper: VueWrapper | null = null

  afterEach(() => {
    wrapper?.unmount()
    wrapper = null
  })

  it('加载态的状态层在挂载容器之外，且挂载容器里没有宿主自己的 DOM', async () => {
    // 装载永不 resolve → 停在加载态（状态层在场）
    mountAppBundle.mockImplementation(() => new Promise(() => {}))
    wrapper = mount(AppMountSlot, {
      props: { appId: APP_A, route: '/sessions' },
      attachTo: document.body,
    })
    await flushPromises()
    // 加载面有宽限期（装载很快时不显示，见组件脚本）：等到它出现再断言
    await new Promise((r) => setTimeout(r, 260))

    const slot = wrapper.find('.app-mount-slot')
    const status = wrapper.find('.app-mount-status')
    expect(slot.exists(), '必须有专用的应用挂载容器').toBe(true)
    expect(status.exists(), '装载未完成时应有加载面').toBe(true)
    expect(
      slot.element.contains(status.element),
      '状态层不得与应用挂载容器同层（Vue app.mount 会清空容器 innerHTML）',
    ).toBe(false)
    expect(
      slot.element.children.length,
      '挂载容器里不放宿主自己的 DOM（否则应用 mount 瞬间被清空）',
    ).toBe(0)
  })

  it('应用挂载（复刻 Vue 的 container.innerHTML = ""）后，宿主状态层仍在', async () => {
    // 复刻真实挂载行为：Vue 的 app.mount(container) 先清空容器
    mountAppBundle.mockImplementation(async (slot: HTMLElement) => {
      slot.innerHTML = ''
      return makeHandle()
    })
    wrapper = mount(AppMountSlot, {
      props: { appId: APP_A, route: '/sessions' },
      attachTo: document.body,
    })
    await flushPromises()

    // 挂载完成后状态层退场，但**宿主自己的 DOM 不得被应用清空带走**
    const slot = wrapper.find('.app-mount-slot')
    expect(slot.exists()).toBe(true)
    expect(wrapper.find('.app-mount-status').exists(), '挂载完成后加载面应退场').toBe(false)
  })
})
