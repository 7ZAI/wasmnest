/**
 * 宿主壳应用视图模型
 * -----------------------------------------------------------------------------
 * 把 ShellRegistry 里的存储模型投影成 UI 需要的形状（排序、统计、派生列表），
 * 并把「启动 / 停止 / 改权限」这些动作收口到一处——组件只调动作、不直接碰数据源。
 *
 * 这样做的收益：数据源从插件系统换成 WASM 应用平台时，组件一行都不用改；
 * 动作的成功/失败口径也只有一份实现（状态回写 + 日志 + 错误暴露）。
 *
 * 停用 / 卸载成功后还会摘掉该应用的运行屏（closeAppRun）：运行面由应用注册，
 * 应用一没注册就失效，运行屏留在栈里只会显示空态。收口在这一处而不是分散到各
 * 屏的按钮，是为了「退出即离开运行面」这条不变量只有一个落点。
 */

import { computed, ref, watch, type Component, type ComputedRef, type Ref } from 'vue'
import i18n from '@/locales'
import { currentHostLocale } from '../appDisplayName'
import { logger } from '@/utils/frontendLogger'
import { parseInvokeError, showUserError, userErrorText } from '@/utils/userError'
import { getShellRegistry } from '../registry'
import type { ShellApp, ShellAppSource, ShellInstallRestoreDecider } from '../types'
import { pushRecent } from './useShellRecent'
import { disposeSurfaceApp, reconcileSurfaceApps } from '../surfaceRuntime'
import { useAppSurfaces } from './useAppSurfaces'
import { useShellNavigation } from './useShellNavigation'
import { useShellNotifications } from './useShellNotifications'

/** 生命周期通知图标（24×24 stroke 视框，与壳内其它 SVG 同规范） */
const APP_EVENT_ICONS = {
  approved: 'M20 6L9 17l-5-5',
  installed: 'M12 3v12 M7 10l5 5 5-5 M4 21h16',
  uninstalled: 'M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16',
  failed: 'M10.29 3.86L1.82 18a2 2 0 001.71 3h16.94a2 2 0 001.71-3L13.71 3.86a2 2 0 00-3.42 0z M12 9v4 M12 17h.01',
} as const

/**
 * 动作失败 → 用户可见正文（ADR 0030）
 *
 * Tauri/SDK 的 rejection 多为信封对象 `{code, request_id, params?}`（不是 Error），
 * 直接 `String(e)` 会把通知体打成 `[object Object]`、把信封 JSON 打进 UI。
 * 统一走错误消费层：用户面只出 `errors.<code>` 友好文案，原文由 showUserError 落日志。
 */
function actionErrorText(e: unknown): string {
  // 纯映射（不落日志）：调用方已在 catch 里记录原始拒绝值 / request_id
  return userErrorText(parseInvokeError(e))
}

/**
 * 推送一条应用生命周期通知
 *
 * 归属（AGENTS §5.1 B6）：壳只对**自身动作的结果**落通知（启动失败/审批/安装/卸载），
 * 不解释插件业务事件；文案是平台自己的，应用名是注册表事实。
 */
function notifyAppEvent(
  kind: keyof typeof APP_EVENT_ICONS,
  app: ShellApp,
  extra?: { body?: string; sticky?: boolean },
): void {
  const t = i18n.global.t
  useShellNotifications().pushNotification({
    kind: 'event',
    icon: APP_EVENT_ICONS[kind],
    source: t('shell.notify.source.shell'),
    title: t(`shell.notify.app.${kind}.title`, { name: app.name }),
    body: extra?.body ?? t(`shell.notify.app.${kind}.body`),
    appId: app.id,
    sticky: extra?.sticky ?? false,
  })
}

/** 平台统计（应用管理页顶部） */
export interface ShellStats {
  /** 已安装应用数 */
  installed: number
  /** 运行中应用数 */
  running: number
  /** 应用数据总占用（字节）；部分应用未统计时为 undefined，UI 显示「—」而非伪造 0 */
  totalBytes: number | undefined
}

const registry = getShellRegistry()

// 语言切换：注册表内清单原文不变，仅重新解析展示名（低频动作，不重拉 IPC）
watch(currentHostLocale, () => {
  registry.reproject()
})

/** 是否正在拉取清单 */
const loading: Ref<boolean> = ref(false)
/**
 * 清单是否已首次拉取落地（模块级，跨壳挂载保持「已拉过」这一事实）
 *
 * 为什么必须有它：壳先渲染、清单后拉取，这中间 `apps` 为空——运行屏若把「查不到
 * 应用」当成终态，就会闪一句「应用不存在」（2026-10-16 用户反馈）。「还没拉」与
 * 「拉完确实没有」必须分开：前者出加载态，后者才出空态。
 *
 * 放模块级而非组件级：清单记录与壳内屏幕栈一样跨挂载存活（ShellView 卸载只摘数据源、
 * 不清记录，见其 onUnmounted 注释），重挂的壳不必等一次完整拉取才允许判空。
 */
const listReady: Ref<boolean> = ref(false)
/**
 * 启动扫描是否仍在等第一份非空清单（模块级，跨壳挂载保留）。
 *
 * 与 listReady 的区别：listReady 表示「首次拉取已落地」（空清单也算落地，运行屏
 * 据此判「应用不存在」）；本状态只服务首页——后端插件扫描未完成时首页应显示
 * 「正在加载应用」，不能把 0 应用误报成「尚未安装」。首个非空清单自动清；
 * 扫描窗口超时由 ShellView 调 markStartupScanDone() 收口。
 */
const startupScanPending: Ref<boolean> = ref(true)
/** 最近一次动作的错误原因（供 UI 展示；成功清空） */
const lastError: Ref<string | null> = ref(null)

/** 应用清单（保持注册/写入顺序） */
const apps: ComputedRef<ShellApp[]> = computed(() => registry.appsRef.value)
/** 打开记录（useAppSurfaces 模块单例）：销毁对账的判据之一 */
const { opened } = useAppSurfaces()

/**
 * 展示排序：按名称（中文用 localeCompare，避免拼音序错乱）。
 * 不做「运行中优先」（2026-10-24 用户裁决删除）：launch 乐观置 running 会让刚
 * 点击的应用立刻跳到宫格首位，位置漂移破坏找图标的肌肉记忆；权限页为同一理由
 * 早已独立用名称序（见 ShellPermissionsScreen）。运行状态由角标表达，不靠位置。
 */
const sortedApps: ComputedRef<ShellApp[]> = computed(() =>
  [...apps.value].sort((a, b) => a.name.localeCompare(b.name, 'zh-Hans-CN')),
)

/** 运行中应用（多任务页消费） */
const runningApps: ComputedRef<ShellApp[]> = computed(() =>
  apps.value.filter((a) => a.state === 'running'),
)

/** 平台统计 */
const stats: ComputedRef<ShellStats> = computed(() => {
  const measured = apps.value.every((a) => typeof a.sizeBytes === 'number')
  return {
    installed: apps.value.length,
    running: apps.value.filter((a) => a.state === 'running').length,
    totalBytes: measured
      ? apps.value.reduce((sum, a) => sum + (a.sizeBytes ?? 0), 0)
      : undefined,
  }
})

/** 按 id 取应用（含合并后的贡献） */
function getApp(appId: string): ShellApp | undefined {
  return registry.getApp(appId)
}

/** 结束「启动扫描中」占位（扫描窗口超时 / 数据源缺失时由 ShellView 调） */
function markStartupScanDone(): void {
  startupScanPending.value = false
}

/** 从所有数据源重拉应用清单 */
async function refresh(): Promise<void> {
  loading.value = true
  try {
    const sources = registry.listSources()
    if (sources.length === 0) {
      logger.warn('[Shell] no app source registered; app list stays empty')
      // 没有数据源 = 永远不会扫出应用，不能让首页一直停在加载态
      startupScanPending.value = false
      return
    }
    // 各数据源独立失败不影响其它源：一个源挂掉不该让整个首页空白
    await Promise.all(
      sources.map(async (source) => {
        try {
          const list = await source.list()
          registry.upsertApps(source.id, list)
        } catch (e) {
          logger.error(`[Shell] app source list failed: source=${source.id}`, e)
          lastError.value = actionErrorText(e)
        }
      }),
    )
  } finally {
    loading.value = false
    // 无论成功失败都算「已尝试过」：否则拉取持续失败时运行屏会永远停在加载态
    listReady.value = true
    // 首个非空清单 = 后端扫描完成（或至少已产出可显示的应用）
    if (apps.value.length > 0) startupScanPending.value = false
  }
  // 模块级兜底对账（销毁不依赖 ShellHost 是否挂载）：清单刷新后，
  // 「打开过 ∩ 运行中 ∩ 有运行面」之外的应用实例就地销毁并清打开记录。
  // 与 ShellHost 的 watcher 幂等共存（ensure 对同组件身份直接复用）
  void reconcileSurfaceApps({ apps: apps.value, opened: opened.value, resolveSurface })
}

/** 启动应用（幂等：已运行只记一次最近使用） */
async function launch(appId: string): Promise<boolean> {
  const app = registry.getApp(appId)
  const source = registry.getSourceOf(appId)
  if (!app || !source) {
    logger.error(`[Shell] launch failed: unknown app appId=${appId}`)
    lastError.value = `unknown app: ${appId}`
    return false
  }
  // 不再对「已运行」早退（2026-10-14 修正）：后端实例跨 WebView 重载继续存活，
  // 而插件的**前端模块是随页面加载的**——早退会让「重载后打开已运行应用」只看到运行面占位
  // （实测：reload → 首页点 WasmNest → 占位屏）。数据源的 launch 本身幂等
  // （后端 activate 幂等早退 / loader 对已加载模块直接返回），重跑一遍的代价远小于缺模块。

  // 乐观置为运行中：启动是秒级操作，先动 UI 避免点击后无反馈
  registry.patchApp(appId, { state: 'running', error: undefined })
  try {
    await source.launch(appId)
    pushRecent(appId)
    lastError.value = null
    // 清单刷新不阻塞打开：activate 后的真实状态（Activated / Degraded）由后台
    // refresh 收敛即可。此前同步 await 一次全量清单 IPC，把「点击 → 运行面」
    // 又拉长数百毫秒（真机冷启动清单 8 条含目录统计）。
    void refresh().catch((e) => logger.error('[Shell] post-launch refresh failed', e))
    return true
  } catch (e) {
    const message = actionErrorText(e)
    logger.error(`[Shell] launch failed: appId=${appId}`, e)
    registry.patchApp(appId, { state: 'error', error: message })
    lastError.value = message
    // 失败原因归错误消费层：通知栏只出友好文案（技术详情已由 actionErrorText 落日志）
    notifyAppEvent('failed', app, { body: message })
    return false
  }
}

/** 停止应用（保留数据，回收内存与后台任务） */
async function stop(appId: string): Promise<boolean> {
  const app = registry.getApp(appId)
  const source = registry.getSourceOf(appId)
  if (!app || !source) {
    logger.error(`[Shell] stop failed: unknown app appId=${appId}`)
    return false
  }

  registry.patchApp(appId, { state: 'stopped', error: undefined })
  // 先 dispose UI 再拆插件上下文：组件要在 pluginContext
  // 仍有效时完成 onUnmounted 清理；dispose 幂等，重复停用不重复 unmount
  await disposeSurfaceApp(appId)
  try {
    await source.stop(appId)
    lastError.value = null
    await refresh()
    // 停用即退出：运行面注册随前端模块一起被 dispose（pluginLoader.deactivate 走
    // context._disposables），运行屏留在栈里就只剩「应用暂无可用界面」空态。这里摘掉
    // 该应用的运行屏，退出动作才有落点；失败时不动栈（运行面多半还在，留用户看错误态）
    useShellNavigation().closeAppRun(appId)
    return true
  } catch (e) {
    const message = actionErrorText(e)
    logger.error(`[Shell] stop failed: appId=${appId}`, e)
    registry.patchApp(appId, { state: 'error', error: message })
    lastError.value = message
    return false
  }
}

/**
 * 批准应用的权限申请（整单：全部声明权限 + 内容哈希钉扎）
 *
 * 与「逐项授权」不同：这是后端审批链的入口（`plugin_approve`），批准后应用才可启动。
 * 数据源不支持审批时返回 false，UI 据此不渲染入口（能力诚实原则）。
 */
async function approveApp(appId: string): Promise<boolean> {
  const app = registry.getApp(appId)
  const source = registry.getSourceOf(appId)
  if (!app || !source?.approve) {
    logger.warn(`[Shell] approve unsupported: appId=${appId}`)
    return false
  }
  try {
    await source.approve(appId)
    lastError.value = null
    await refresh()
    notifyAppEvent('approved', app)
    return true
  } catch (e) {
    const message = actionErrorText(e)
    logger.error(`[Shell] approve failed: appId=${appId}`, e)
    lastError.value = message
    return false
  }
}

/** 该应用是否可批准（取决于数据源能力，不是 UI 拍脑袋） */
function supportsApprove(appId: string): boolean {
  return typeof registry.getSourceOf(appId)?.approve === 'function'
}

/**
 * 逐项变更权限授予
 *
 * @returns true 已生效；false 数据源不支持或调用失败——UI 据此保留原状并提示，
 *          不做「点了就算通过」的假成功。
 */
async function setPermissionGrant(
  appId: string,
  permissionKey: string,
  granted: boolean,
): Promise<boolean> {
  const source = registry.getSourceOf(appId)
  if (!source?.setPermissionGrant) {
    logger.warn(
      `[Shell] permission control unsupported: appId=${appId} permission=${permissionKey}`,
    )
    return false
  }

  const app = registry.getApp(appId)
  if (!app) return false

  try {
    const ok = await source.setPermissionGrant(appId, permissionKey, granted)
    if (!ok) return false
    registry.patchApp(appId, {
      permissions: app.permissions.map((p) =>
        p.key === permissionKey ? { ...p, granted } : p,
      ),
    })
    return true
  } catch (e) {
    logger.error(
      `[Shell] set permission failed: appId=${appId} permission=${permissionKey}`,
      e,
    )
    return false
  }
}

/** 该应用的权限是否可逐项控制（取决于数据源能力，不是 UI 拍脑袋） */
function supportsPermissionControl(appId: string): boolean {
  return typeof registry.getSourceOf(appId)?.setPermissionGrant === 'function'
}

/**
 * 解析应用运行面组件
 *
 * 优先级：应用自带 surface → 数据源延迟解析（如从插件注册表取工具箱视图）。
 * 两级都没有时返回 undefined，由运行屏渲染「该应用尚未提供运行面」空态——
 * 空态要写明原因，不能是空白页。
 */
function resolveSurface(appId: string): Component | undefined {
  const app = registry.getApp(appId)
  if (!app) return undefined
  return app.contributions.surface?.component ?? registry.getSourceOf(appId)?.resolveSurface?.(appId)
}

/** 应用自带主题色（仅作用于应用内部） */
function surfaceAccent(appId: string): string | undefined {
  return registry.getApp(appId)?.contributions.surface?.accent
}

/**
 * 是否有数据源支持安装本地包
 *
 * 「添加应用」区按能力渲染：没有安装能力的形态不该出现点了没反应的按钮。
 */
function supportsInstall(): boolean {
  return registry.listSources().some((s) => typeof s.installFromLocalPackage === 'function')
}

/**
 * 安装本地应用包
 *
 * @param decideRestore 「旧数据是否恢复」询问回调（数据源在落盘前调用；
 *        缺省不恢复）。壳层负责弹窗，数据源不碰 UI。
 * @returns 安装后的应用 id；null = 用户取消（调用方不弹错误）。
 *          失败由 catch 抛出，错误已由 lastError 暴露。
 */
async function installFromLocalPackage(
  decideRestore?: ShellInstallRestoreDecider,
): Promise<string | null> {
  const source = registry
    .listSources()
    .find((s): s is ShellAppSource & Required<Pick<ShellAppSource, 'installFromLocalPackage'>> =>
      typeof s.installFromLocalPackage === 'function',
    )
  if (!source) {
    logger.warn('[Shell] install unsupported by every registered source')
    return null
  }
  try {
    const installedId = await source.installFromLocalPackage(decideRestore)
    if (installedId !== null) {
      await refresh()
      // 安装成功的新应用名要到刷新后的清单里取（安装前注册表里还没有它）
      const installed = registry.getApp(installedId)
      if (installed) notifyAppEvent('installed', installed)
    }
    return installedId
  } catch (e) {
    // 安装失败对用户是「一次显式动作失败」：由错误消费层统一弹友好 toast（ADR 0030），
    // 调用方不再各自拼 e.message（否则信封对象会被拼成 `[object Object]`）。
    logger.error('[Shell] install local package failed', e)
    showUserError(e)
    lastError.value = actionErrorText(e)
    return null
  }
}

/** 该应用是否可卸载（内置应用通常不可） */
function supportsRemove(appId: string): boolean {
  return typeof registry.getSourceOf(appId)?.remove === 'function'
}

/** 该应用是否支持自启偏好（取决于数据源能力） */
function supportsAutostart(appId: string): boolean {
  return typeof registry.getSourceOf(appId)?.setAutostart === 'function'
}

/** 查询自启偏好（未实现 / 查询失败按关处理，UI 不伪造开启） */
async function isAutostart(appId: string): Promise<boolean> {
  const source = registry.getSourceOf(appId)
  if (!source?.isAutostart) return false
  try {
    return await source.isAutostart(appId)
  } catch (e) {
    logger.error(`[Shell] read autostart failed: appId=${appId}`, e)
    return false
  }
}

/** 设置自启偏好（只改偏好，不触发当前进程启停） */
async function setAutostart(appId: string, autostart: boolean): Promise<boolean> {
  const source = registry.getSourceOf(appId)
  if (!source?.setAutostart) {
    logger.warn(`[Shell] autostart unsupported: appId=${appId}`)
    return false
  }
  try {
    await source.setAutostart(appId, autostart)
    lastError.value = null
    return true
  } catch (e) {
    logger.error(`[Shell] set autostart failed: appId=${appId}`, e)
    lastError.value = actionErrorText(e)
    return false
  }
}

/** 卸载应用（L3）；`keepData` = 保留应用数据（私有库 + KV） */
async function removeApp(appId: string, keepData = false): Promise<boolean> {
  const source = registry.getSourceOf(appId)
  const app = registry.getApp(appId)
  if (!source?.remove) {
    logger.warn(`[Shell] remove unsupported: appId=${appId}`)
    return false
  }
  // 同停用的顺序契约：先 dispose UI（含清打开记录），再走插件卸载
  await disposeSurfaceApp(appId)
  try {
    const ok = await source.remove(appId, keepData)
    if (ok) {
      registry.clearApp(appId)
      await refresh()
      // 卸载通知需要应用名，但此时应用已从注册表移除——用移除前抓到的快照
      if (app) notifyAppEvent('uninstalled', app)
      // 同停用：应用没了，它的运行屏不能留在栈里（否则返回时只剩「应用不存在」提示）
      useShellNavigation().closeAppRun(appId)
    }
    return ok
  } catch (e) {
    logger.error(`[Shell] remove app failed: appId=${appId}`, e)
    lastError.value = actionErrorText(e)
    return false
  }
}

/** 宿主壳应用视图模型 */
export interface ShellApps {
  apps: ComputedRef<ShellApp[]>
  sortedApps: ComputedRef<ShellApp[]>
  runningApps: ComputedRef<ShellApp[]>
  stats: ComputedRef<ShellStats>
  loading: ComputedRef<boolean>
  /** 清单是否已首次拉取落地（false = 还在拉，UI 应出加载态而非空态；见模块内 listReady 注释） */
  listReady: ComputedRef<boolean>
  /** 启动扫描是否仍在等第一份非空清单（首页据此区分加载态与真空态） */
  startupScanPending: ComputedRef<boolean>
  lastError: ComputedRef<string | null>
  getApp: typeof getApp
  markStartupScanDone: typeof markStartupScanDone
  refresh: typeof refresh
  launch: typeof launch
  stop: typeof stop
  approveApp: typeof approveApp
  supportsApprove: typeof supportsApprove
  setPermissionGrant: typeof setPermissionGrant
  supportsPermissionControl: typeof supportsPermissionControl
  resolveSurface: typeof resolveSurface
  surfaceAccent: typeof surfaceAccent
  supportsInstall: typeof supportsInstall
  installFromLocalPackage: typeof installFromLocalPackage
  supportsRemove: typeof supportsRemove
  removeApp: typeof removeApp
  supportsAutostart: typeof supportsAutostart
  isAutostart: typeof isAutostart
  setAutostart: typeof setAutostart
}

/** 获取宿主壳应用视图模型（单例） */
export function useShellApps(): ShellApps {
  return {
    apps,
    sortedApps,
    runningApps,
    stats,
    loading: computed(() => loading.value),
    listReady: computed(() => listReady.value),
    startupScanPending: computed(() => startupScanPending.value),
    lastError: computed(() => lastError.value),
    getApp,
    markStartupScanDone,
    refresh,
    launch,
    stop,
    approveApp,
    supportsApprove,
    setPermissionGrant,
    supportsPermissionControl,
    resolveSurface,
    surfaceAccent,
    supportsInstall,
    installFromLocalPackage,
    supportsRemove,
    removeApp,
    supportsAutostart,
    isAutostart,
    setAutostart,
  }
}
