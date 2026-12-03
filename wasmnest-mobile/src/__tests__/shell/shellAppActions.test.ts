/**
 * 壳应用动作（审批 / 生命周期通知 / 待审批路由）行为契约测试（2026-10-14）
 *
 * 被测：`src/shell/composables/useShellApps.ts`（approveApp / launch / stop / install / remove）
 *       `src/shell/composables/useShellOpen.ts`（待审批进详情，不尝试启动）
 *
 * | 契约 | 来源 | 规则 | 预期 |
 * |---|---|---|---|
 * | C-A1 | approveApp 正路 | 调数据源审批 + 刷新 | 返回 true，审批记录落到数据源 |
 * | C-A2 | approveApp 反例 | 数据源不支持审批 | 返回 false 且不抛（UI 据此不渲染入口） |
 * | C-A3 | approveApp 异常 | 后端拒绝 | 返回 false + lastError 暴露原因 |
 * | C-A4 | launch 通知 | 启动成功 | 不落通知（启动是静默动作） |
 * | C-A5 | launch 通知去噪 | 已运行再启动（重挂前端模块） | 不落通知 |
 * | C-A6 | launch 失败 | 后端拒绝 | 状态置 error + 推「启动失败」；正文只出友好文案（技术详情进日志） |
 * | C-A7 | stop 通知 | 停止成功 | 不落通知（停止是静默动作） |
 * | C-A8 | install 通知 | 返回安装 id / 用户取消（null） | 有 id 才推「已安装」 |
 * | C-A9 | remove 通知 | 卸载成功 | 推「已卸载」（应用名取自卸载前快照） |
 * | C-A10 | stop 摘运行屏 | 停用成功且该应用运行屏在栈里 | 回落到该屏下面一屏（不留空态） |
 * | C-A11 | stop 不误伤 | 停用的是别的应用 / 停用失败 | 栈不动（当前运行屏仍可用） |
 * | C-A12 | remove 摘运行屏 | 卸载成功且该应用运行屏在栈里 | 回落到该屏下面一屏 |
 * | C-O1 | openShellApp 分支 | 待审批应用 | 进详情页，不调 launch |
 * | C-O2 | openShellApp 正路 | 可启动应用 | launch + 进运行面 |
| C-O3 | 入口意图投递 | 卡片带 onPress 返回的意图 | 启动成功后按 appId 入队，运行面订阅即收 |
| C-O4 | 意图不入残留 | 启动失败 / 待审批 | 不入队（下一次打开不被旧意图劫持） |
 */
import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { defineComponent, h, onUnmounted, type Component } from 'vue'
import { getShellRegistry } from '@/shell/registry'
import { resetShellNotifications, useShellNotifications } from '@/shell/composables/useShellNotifications'
import { useShellApps } from '@/shell/composables/useShellApps'
import { openShellApp, resetShellNavigation, useShellNavigation } from '@/shell/index'
import { getSurfaceAppRegistry, reconcileSurfaceApps } from '@/shell/surfaceRuntime'
import { markSurfaceOpened, useAppSurfaces } from '@/shell/composables/useAppSurfaces'
import {
  pendingSurfaceIntentCount,
  resetSurfaceIntents,
  subscribeSurfaceIntent,
} from '@/shell/surfaceIntent'
import type { ShellApp, ShellAppSource } from '@/shell/types'

const SOURCE_ID = 'app-actions-source'

vi.mock('@/locales', async () => {
  const { ref } = await import('vue')
  return {
    default: {
      global: {
        locale: ref('zh-CN'),
        fallbackLocale: 'zh-CN',
        t: (key: string, params?: Record<string, unknown>) =>
          params ? `${key}:${JSON.stringify(params)}` : key,
      },
    },
  }
})

const shell = getShellRegistry()
const notifications = useShellNotifications()

/** 数据源行为由各用例定制（默认全部成功） */
const source: {
  approve: ReturnType<typeof vi.fn>
  launch: ReturnType<typeof vi.fn>
  stop: ReturnType<typeof vi.fn>
  install: ReturnType<typeof vi.fn>
  remove: ReturnType<typeof vi.fn>
} = {
  approve: vi.fn(async () => {}),
  launch: vi.fn(async () => {}),
  stop: vi.fn(async () => {}),
  install: vi.fn(async () => 'com.test.installed'),
  remove: vi.fn(async () => true),
}

function app(id: string, state: ShellApp['state'], name = id): ShellApp {
  return {
    id,
    name,
    version: '1.0.0',
    state,
    permissions: [{ key: 'fs:read', granted: state !== 'approval' }],
    contributions: {},
  }
}

function registeredSource(): ShellAppSource {
  return {
    id: SOURCE_ID,
    list: async () => [],
    launch: (...args: unknown[]) => source.launch(...(args as [string])) as Promise<void>,
    stop: (...args: unknown[]) => source.stop(...(args as [string])) as Promise<void>,
    approve: (...args: unknown[]) => source.approve(...(args as [string])) as Promise<void>,
    installFromLocalPackage: (decideRestore) =>
      source.install(decideRestore) as unknown as Promise<string | null>,
    remove: (...args: unknown[]) => source.remove(...(args as [string])) as Promise<boolean>,
  }
}

beforeEach(() => {
  resetShellNotifications()
  resetShellNavigation()
  localStorage.clear()
  shell.registerSource(registeredSource())
  for (const fn of Object.values(source)) fn.mockClear()
  source.approve.mockImplementation(async () => {})
  source.launch.mockImplementation(async () => {})
  source.stop.mockImplementation(async () => {})
  source.install.mockImplementation(async () => 'com.test.installed')
  source.remove.mockImplementation(async () => true)
})

const surfaceRegistry = getSurfaceAppRegistry()
const { opened } = useAppSurfaces()

afterEach(async () => {
  shell.clearSource(SOURCE_ID)
  for (const id of surfaceRegistry.list()) await surfaceRegistry.dispose(id)
})

describe('C-A1..C-A3 审批动作', () => {
  it('should_callSourceApproveAndRefresh_when_approving', async () => {
    shell.upsertApps(SOURCE_ID, [app('com.test.p', 'approval', 'PendingApp')])

    const ok = await useShellApps().approveApp('com.test.p')

    expect(ok).toBe(true)
    expect(source.approve).toHaveBeenCalledWith('com.test.p')
    expect(
      notifications.notifications.value.some((n) => n.title.includes('shell.notify.app.approved.title')),
      '批准是用户可见事件，应落通知',
    ).toBe(true)
  })

  it('should_returnFalse_when_sourceCannotApprove', async () => {
    // 无审批能力的数据源：UI 据此不渲染入口，而不是点了没反应
    shell.registerSource({ ...registeredSource(), approve: undefined, id: 'no-approve-source' })
    shell.upsertApps('no-approve-source', [app('com.test.np', 'approval', 'NoApprove')])

    const ok = await useShellApps().approveApp('com.test.np')

    expect(ok).toBe(false)
    expect(source.approve).not.toHaveBeenCalled()
    shell.clearSource('no-approve-source')
  })

  it('should_exposeReason_when_backendRejectsApproval', async () => {
    shell.upsertApps(SOURCE_ID, [app('com.test.p', 'approval', 'PendingApp')])
    source.approve.mockRejectedValueOnce(new Error('hash mismatch'))

    const appsApi = useShellApps()
    const ok = await appsApi.approveApp('com.test.p')

    expect(ok).toBe(false)
    // 错误消费层只暴露友好文案（code 原文 / 后端详情只进日志）
    expect(appsApi.lastError.value).toBe('errors.host.internal')
    expect(appsApi.lastError.value).not.toContain('hash mismatch')
  })
})

describe('C-A4..C-A7 启动 / 停止通知', () => {
  it('should_notNotify_when_launchSucceeds', async () => {
    shell.upsertApps(SOURCE_ID, [app('com.test.a', 'stopped', 'AppA')])

    const ok = await useShellApps().launch('com.test.a')

    expect(ok).toBe(true)
    expect(notifications.notifications.value, '启动是静默动作，不落通知').toHaveLength(0)
  })

  it('should_notNotify_when_appAlreadyRunning', async () => {
    // 壳允许重复点已运行的应用（用于重挂前端模块）：那不是「又启动了一次」
    shell.upsertApps(SOURCE_ID, [app('com.test.a', 'running', 'AppA')])

    await useShellApps().launch('com.test.a')

    expect(source.launch, '数据源仍要跑一遍（幂等）').toHaveBeenCalled()
    expect(notifications.notifications.value).toHaveLength(0)
  })

  it('should_markErrorAndNotify_when_launchFails', async () => {
    shell.upsertApps(SOURCE_ID, [app('com.test.a', 'stopped', 'AppA')])
    source.launch.mockRejectedValueOnce(new Error('approval required'))

    const appsApi = useShellApps()
    const ok = await appsApi.launch('com.test.a')

    expect(ok).toBe(false)
    expect(appsApi.getApp('com.test.a')?.state).toBe('error')
    const failed = notifications.notifications.value.find((n) =>
      n.title.includes('shell.notify.app.failed.title'),
    )
    expect(failed, '启动失败必须可见（通知栏 + 列表状态）').toBeTruthy()
    // ADR 0030：用户面只出 errors.<code> 友好文案，后端原文 / 信封标识不进通知体。
    // 本测试的 i18n 替身直接把 key 原样返回，故断言兜底 key（真机解析为中文文案）。
    expect(failed!.body, '失败原因走错误消费层，不泄露技术详情').toBe('errors.host.internal')
    expect(failed!.body).not.toContain('approval required')
  })

  it('should_notNotify_when_stopSucceeds', async () => {
    shell.upsertApps(SOURCE_ID, [app('com.test.a', 'running', 'AppA')])

    const ok = await useShellApps().stop('com.test.a')

    expect(ok).toBe(true)
    expect(notifications.notifications.value, '停止是静默动作，不落通知').toHaveLength(0)
  })
})

describe('C-A8/C-A9 安装 / 卸载通知', () => {
  it('should_forwardRestoreDecider_when_installing', async () => {
    // 询问 UI 在屏内、决策回调经壳转交数据源：壳不得吞掉或替换该回调
    const decide = vi.fn(async () => false)

    await useShellApps().installFromLocalPackage(decide)

    expect(source.install).toHaveBeenCalledWith(decide)
  })

  it('should_notifyInstalledWithAppName_when_installReturnsId', async () => {
    // 安装成功后清单里才有它：通知名要取刷新后的注册表事实
    shell.registerSource({
      ...registeredSource(),
      id: 'install-source',
      list: async () => [app('com.test.installed', 'approval', 'FreshApp')],
    })
    source.install.mockImplementationOnce(async () => 'com.test.installed')

    const ok = await useShellApps().installFromLocalPackage()

    expect(ok).toBe('com.test.installed')
    const installed = notifications.notifications.value.find((n) =>
      n.title.includes('shell.notify.app.installed.title'),
    )
    expect(installed).toBeTruthy()
    expect(installed!.title).toContain('FreshApp')
    shell.clearSource('install-source')
  })

  it('should_notNotify_when_userCancelsPicker', async () => {
    source.install.mockImplementationOnce(async () => null)

    const ok = await useShellApps().installFromLocalPackage()

    expect(ok).toBeNull()
    expect(notifications.notifications.value, '取消不是事件').toHaveLength(0)
  })

  it('should_notifyUninstalled_when_removeSucceeds', async () => {
    shell.upsertApps(SOURCE_ID, [app('com.test.a', 'stopped', 'AppA')])

    const ok = await useShellApps().removeApp('com.test.a')

    expect(ok).toBe(true)
    const removed = notifications.notifications.value.find((n) =>
      n.title.includes('shell.notify.app.uninstalled.title'),
    )
    expect(removed, '卸载后注册表已无该应用：名字取卸载前快照').toBeTruthy()
    expect(removed!.title).toContain('AppA')
  })
})

describe('C-A10..C-A12 停用 / 卸载后离开运行面', () => {
  it('should_leaveRunScreen_when_stoppingAppShownInRunScreen', async () => {
    shell.upsertApps(SOURCE_ID, [app('com.test.a', 'running', 'AppA')])
    const nav = useShellNavigation()
    nav.openApp('com.test.a')

    const ok = await useShellApps().stop('com.test.a')

    expect(ok).toBe(true)
    // 运行面注册随停用被 dispose：留在运行屏只会看到「应用暂无可用界面」空态
    expect(nav.current.value.id).toBe('home')
  })

  it('should_leaveRunScreenAndOverlays_when_stoppingFromDetailScreen', async () => {
    shell.upsertApps(SOURCE_ID, [app('com.test.a', 'running', 'AppA')])
    const nav = useShellNavigation()
    nav.openApp('com.test.a')
    nav.openDetail('com.test.a')

    await useShellApps().stop('com.test.a')

    expect(nav.current.value.id, '详情页盖在运行屏上：一起摘掉，别回落到已失效的运行面').toBe('home')
  })

  it('should_keepRunScreen_when_stoppingAnotherApp', async () => {
    shell.upsertApps(SOURCE_ID, [
      app('com.test.a', 'running', 'AppA'),
      app('com.test.b', 'running', 'AppB'),
    ])
    const nav = useShellNavigation()
    nav.openApp('com.test.a')

    await useShellApps().stop('com.test.b')

    expect(nav.current.value.id, '停用的是别的应用：当前运行屏不动').toBe('app-run')
    expect(nav.params.value.appId).toBe('com.test.a')
  })

  it('should_keepRunScreen_when_stopFails', async () => {
    shell.upsertApps(SOURCE_ID, [app('com.test.a', 'running', 'AppA')])
    const nav = useShellNavigation()
    nav.openApp('com.test.a')
    source.stop.mockRejectedValueOnce(new Error('busy'))

    const ok = await useShellApps().stop('com.test.a')

    expect(ok).toBe(false)
    expect(nav.current.value.id, '停用失败：运行面多半还在，留用户看错误态').toBe('app-run')
  })

  it('should_leaveRunScreen_when_removingAppShownInRunScreen', async () => {
    shell.upsertApps(SOURCE_ID, [app('com.test.a', 'stopped', 'AppA')])
    const nav = useShellNavigation()
    nav.openApp('com.test.a')

    const ok = await useShellApps().removeApp('com.test.a')

    expect(ok).toBe(true)
    expect(nav.current.value.id, '应用卸载后再返回只会剩「应用不存在」提示').toBe('home')
  })
})

describe('C-O1/C-O2 打开应用路由', () => {
  it('should_openDetailInsteadOfLaunching_when_appPendingApproval', async () => {
    shell.upsertApps(SOURCE_ID, [app('com.test.p', 'approval', 'PendingApp')])
    const nav = useShellNavigation()

    const ok = await openShellApp('com.test.p')

    expect(ok).toBe(true)
    expect(source.launch, '待审批应用启动必被后端拒绝，不能试').not.toHaveBeenCalled()
    expect(nav.current.value.id).toBe('app-detail')
    expect(nav.params.value.appId).toBe('com.test.p')
  })

  it('should_launchAndEnterSurface_when_appIsStartable', async () => {
    shell.upsertApps(SOURCE_ID, [app('com.test.a', 'stopped', 'AppA')])
    const nav = useShellNavigation()

    const ok = await openShellApp('com.test.a')

    expect(ok).toBe(true)
    expect(source.launch).toHaveBeenCalledWith('com.test.a')
    expect(nav.current.value.id).toBe('app-run')
  })

  it('should_stayPut_when_launchFails', async () => {
    shell.upsertApps(SOURCE_ID, [app('com.test.a', 'stopped', 'AppA')])
    source.launch.mockRejectedValueOnce(new Error('boom'))
    const nav = useShellNavigation()

    const ok = await openShellApp('com.test.a')

    expect(ok).toBe(false)
    expect(nav.current.value.id, '启动失败不进运行面（错误留在列表上可见）').toBe('home')
  })
})

describe('C-O3/C-O4 入口意图（快捷卡片直达应用内位置）', () => {
  beforeEach(() => {
    resetSurfaceIntents()
  })

  it('should_queueIntent_when_launchSucceeds', async () => {
    shell.upsertApps(SOURCE_ID, [app('com.test.i', 'stopped', 'IntentApp')])
    const intent = { key: 'open-session', payload: { sessionId: 's1' } }

    const ok = await openShellApp('com.test.i', intent)

    expect(ok).toBe(true)
    const handler = vi.fn()
    subscribeSurfaceIntent('com.test.i', handler)
    expect(handler).toHaveBeenCalledWith(intent)
    expect(pendingSurfaceIntentCount('com.test.i')).toBe(0)
  })

  it('should_notQueueIntent_when_launchFails', async () => {
    shell.upsertApps(SOURCE_ID, [app('com.test.i2', 'stopped', 'IntentApp')])
    source.launch.mockRejectedValueOnce(new Error('boom'))

    const ok = await openShellApp('com.test.i2', { key: 'open-session' })

    expect(ok).toBe(false)
    expect(pendingSurfaceIntentCount('com.test.i2'), '失败不留残留意图').toBe(0)
  })

  it('should_notQueueIntent_when_appPendingApproval', async () => {
    shell.upsertApps(SOURCE_ID, [app('com.test.i3', 'approval', 'PendingApp')])

    const ok = await openShellApp('com.test.i3', { key: 'open-session' })

    expect(ok).toBe(true)
    // 待审批走详情页，应用没被打开；意图不得留在队列里等下一次打开
    expect(pendingSurfaceIntentCount('com.test.i3')).toBe(0)
  })
})

describe('C-A13/C-A14 停用与卸载的显式销毁顺序（先 dispose UI 再拆插件上下文）', () => {
  /** 顺序证据：surface 组件 unmounted 与 source 动作的相对先后 */
  const order: string[] = []
  const counts = { unmounted: 0 }
  const OrderSurface = defineComponent({
    name: 'OrderSurfaceProbe',
    setup() {
      onUnmounted(() => {
        counts.unmounted += 1
        order.push('surface-unmounted')
      })
      return () => h('div', { class: 'order-surface' })
    },
  })

  const resolveFromRegistry = (id: string): Component | undefined =>
    shell.getApp(id)?.contributions?.surface?.component as Component | undefined

  /** 造一个「打开过 ∩ 运行中 ∩ 有运行面」的应用并建出真实例 */
  async function seedRunningSurface(id: string): Promise<void> {
    shell.upsertApps(SOURCE_ID, [app(id, 'running', 'OrderApp')])
    shell.registerSurface(id, { component: OrderSurface })
    markSurfaceOpened(id)
    await reconcileSurfaceApps({ apps: shell.appsRef.value, opened: opened.value, resolveSurface: resolveFromRegistry })
  }

  beforeEach(() => {
    order.length = 0
    counts.unmounted = 0
  })

  it('should_disposeSurfaceBeforeSourceStop_when_stopping', async () => {
    await seedRunningSurface('com.test.o')
    expect(surfaceRegistry.has('com.test.o'), '前置：实例已建').toBe(true)
    source.stop.mockImplementationOnce(async () => {
      order.push('source-stop')
    })

    const ok = await useShellApps().stop('com.test.o')

    expect(ok).toBe(true)
    expect(order, '组件清理必须发生在插件上下文拆除之前').toEqual(['surface-unmounted', 'source-stop'])
    expect(surfaceRegistry.has('com.test.o'), '实例已销毁').toBe(false)
    expect(opened.value.has('com.test.o'), '打开记录同步清空').toBe(false)
  })

  it('should_disposeSurfaceBeforeSourceRemove_when_uninstalling', async () => {
    await seedRunningSurface('com.test.o')
    source.remove.mockImplementationOnce(async () => {
      order.push('source-remove')
      return true
    })

    const ok = await useShellApps().removeApp('com.test.o')

    expect(ok).toBe(true)
    expect(order, '卸载同样先 dispose UI 再拆插件上下文').toEqual(['surface-unmounted', 'source-remove'])
    expect(surfaceRegistry.has('com.test.o')).toBe(false)
  })

  it('should_notDisposeTwice_when_stopFailsThenRetried', async () => {
    await seedRunningSurface('com.test.o')
    source.stop.mockRejectedValueOnce(new Error('backend down'))

    const first = await useShellApps().stop('com.test.o')
    expect(first, '后端失败返回 false').toBe(false)
    expect(counts.unmounted, '失败路径 UI 已销毁一次').toBe(1)
    expect(surfaceRegistry.has('com.test.o')).toBe(false)

    // 用户重试停用：实例已无，不得重复 unmount
    const second = await useShellApps().stop('com.test.o')
    expect(second).toBe(true)
    expect(counts.unmounted, 'dispose 幂等：不重复 unmount').toBe(1)
  })

  it('should_disposeViaRefreshReconcile_when_appLeavesRunningStateWithoutShell', async () => {
    await seedRunningSurface('com.test.o')
    expect(surfaceRegistry.has('com.test.o')).toBe(true)

    // 外部状态变化（如错误终态 / 远端停用）：无壳挂载，仅靠 refresh 对账兜底。
    // refresh 有意不等对账（void：不拖 UI），断言前冲刷对账的微任务链
    shell.upsertApps(SOURCE_ID, [app('com.test.o', 'error', 'OrderApp')])
    await useShellApps().refresh()
    for (let i = 0; i < 6; i++) await Promise.resolve()

    expect(surfaceRegistry.has('com.test.o'), '离开运行态 → 实例销毁').toBe(false)
    expect(counts.unmounted).toBe(1)
    expect(opened.value.has('com.test.o')).toBe(false)
  })

  it('should_continueStop_when_disposeThrows', async () => {
    await seedRunningSurface('com.test.x')
    const record = surfaceRegistry.get('com.test.x')!
    // 销毁期异常（unmount 自身抛错，不经 Vue errorHandler）：不得打断 source.stop
    const boom = vi.spyOn(record.app, 'unmount').mockImplementation(() => {
      throw new Error('unmount-boom')
    })

    const ok = await useShellApps().stop('com.test.x')

    expect(ok, '停用主流程照常完成').toBe(true)
    expect(source.stop).toHaveBeenCalledWith('com.test.x')
    expect(surfaceRegistry.has('com.test.x'), '销毁失败也已完成记账摘除').toBe(false)
    expect(opened.value.has('com.test.x'), '打开记录仍被清空').toBe(false)
    boom.mockRestore()
  })
})
