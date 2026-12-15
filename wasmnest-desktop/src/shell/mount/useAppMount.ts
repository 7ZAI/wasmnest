/**
 * 应用装载机制（桌面 UI 宿主修正 · 机制 B：同窗口全屏挂载独立构建的 app 包）
 *
 * 每个桌面 wasm app 前端是**独立构建**的挂载包（app 形态，非贡献面 / 非面板）：
 * 入口导出 `mountApp(root, env): Promise<AppMountHandle>`（契约见下）。宿主经
 * `convertFileSrc(<宿主给出的整包根目录>/<appId>/index.js)` 动态 import 装载，
 * 全屏挂载到挂载槽元素。整包根目录由宿主命令 `plugin_get_asset_dir` 提供（启动装配
 * 解析的唯一 `plugins_dir`，含 dev 回退）——**前端不拼路径**：resource 基目录在 dev 下
 * 是 `src-tauri/target/debug`，bundle resources 会被复制到它下面的 `resources/` 子目录，
 * 少写这一层就是「后端能扫描到、前端 asset URL 404」的静默断裂（2026-10-17 实测）。
 * 但**不复活**贡献面 / 注册表 / 启停状态机。
 *
 * 每个 app 实例是独立 Vue 应用（自带 router/stores/i18n/样式，bundled 自身依赖）：
 * **首次打开创建、切走保留、停用/卸载才销毁**（2026-10-23 表面保活裁决）：
 * - 切走 = `detachAppBundle`：容器脱离文档、实例与 DOM 保留，后台不渲染（JS 定时器
 *   继续），切回来 `attachAppSurface` 同一实例放回挂载槽；
 * - 停用 / 卸载 = `disposeAppBundle`：才真正 unmount 并释放界面租约。
 * 宿主只持有实例的**挂载容器与句柄**，不解释应用内部状态（§5.1 红线不变）。
 *
 * 界面租约（service-leases）随之从「每次挂载/卸载」改为「**首次创建 / 销毁**」：
 * 首次打开 → `plugin_surface_open`；`disposeAppBundle` → `plugin_surface_close`。
 * 端点注册只写路由表，不启动监听器。
 *
 * 例外由宿主判定：manifest `backgroundTransport: true` 的服务端型应用，租约跟
 * **应用运行期**走（启动成功 acquire，停用由内核回收），界面开关不再参与——
 * 前端照常调用两条命令，宿主命令层对这类应用直接返回 no-op，避免「界面卸载
 * 就把 8775 关掉」。
 *
 * 多任务卡片（2026-10-30 用户裁决）：卡片缩略区展示**真实实例的当前页面**——宿主把
 * 保活实例的容器搬进卡片，按**当前应用区整幅尺寸**重排后等比缩放（与应用区同源 →
 * 缩略区比例一致 → contain 正好铺满），不再要求应用自绘预览面；卡片里的实例 inert，
 * 收起后回后台（脱离文档不渲染）。代价：多任务层打开期间所有运行中应用都会重新渲染
 * （见 `ShellTaskSwitcher` 注释）。
 *
 * 返回（2026-11-21）：平台返回键（工具栏 / 悬浮导航）在应用全屏态先问应用
 * `AppMountHandle.back()`——应用内部逐页回退，到应用根页面返回 false 才由平台退面
 * （回进入应用前的那一屏，最终回主屏）。分工与移动端系统返回一致：平台只负责
 * 「问一次 + 兜底」，不解释应用内部页面层级。
 */
import { convertFileSrc } from '@tauri-apps/api/core'
import { join } from '@tauri-apps/api/path'
import type { AppUpdateCheckResult, AppControlAPI } from '@binblink/wasmnest-plugin-sdk-desktop'
import { logger } from '@/utils/frontendLogger'
import { ensureHostCredential } from '@/utils/appCommands'
import { invoke } from '@/utils/invoke'
import {
  appSurfaces,
  APP_SURFACE_STAGED_CLASS,
  type AppSurfaceHandle,
  type PreviewBoxSize,
} from './appSurfaceRegistry'
import { createAppSurfaceFlight, type SurfaceBox } from './appSurfaceFlight'

// ==================== 挂载契约（宿主面声明；各 app entry.ts 同形重复——drift 锁钉住） ====================

/**
 * 挂载契约版本（宿主壳 ↔ app 整包）。
 *
 * 只在**破坏性**改动 {@link AppMountEnv} / {@link AppMountHandle} 形状时 bump
 * （删除 / 改名 / 语义变化）；新增可选字段是兼容变更，不 bump。分发化之后宿主与
 * app 整包不再天然同版本，装载时必须显式比对（见 {@link assertMountContract}）。
 */
export const MOUNT_CONTRACT = '1'

/** app 前端挂载环境（宿主注入；令牌/凭证已绑定本 app） */
export interface AppMountEnv {
  /** 插件 id（= 应用 id） */
  appId: string
  /** 挂载契约版本（宿主 MOUNT_CONTRACT；不匹配 = 显性报错，不静默挂载） */
  mountContract: string
  /** 宿主面命令（白名单代理，ADR 0058 方案 A）：plugin_list_loaded / get_app_settings 等；白名单真源在桌面 src-tauri APP_FRONTEND_INVOKE_WHITELIST */
  invoke: <T = unknown>(command: string, args?: Record<string, unknown>) => Promise<T>
  /**
   * 应用更新检查（宿主统一默认实现；appId 与宿主面凭证已绑定在本环境）
   *
   * 检查结果已由宿主完成「取 Release → 身份/完整性校验 → 平台兼容裁决」；
   * 应用设置页的 SDK 默认卡片直接消费。更新动作不在应用内执行：统一收口在
   * 宿主应用管理页（需先停用应用、替换目录并重新审批）。
   */
  appUpdate?: {
    check: () => Promise<AppUpdateCheckResult>
  }
  /** 插件面命令（plugin_invoke，本 app 通道令牌已绑定） */
  appInvoke: <T = unknown>(command: string, ...args: unknown[]) => Promise<T>
  /**
   * 通用应用调用桥（可选：仅 manifest 声明 `apps:control` 时注入，票 02 / spec §4.2）。
   *
   * **新增可选字段属兼容变更，不 bump MOUNT_CONTRACT**：旧宿主不注入 = 无此能力，
   * 应用必须显性提示「未授权」并给出去哪里开启。宿主只做白名单与审计，不解释工具
   * 结果、不持有 AI 状态（宿主薄壳红线 B1–B6）。
   */
  apps?: AppControlAPI
  /** 本 app 插件 KV 存储（plugin_storage_*，宿主面凭证已绑定） */
  appStorageGet: <T = unknown>(key: string) => Promise<T | undefined>
  appStorageSet: (key: string, value: unknown) => Promise<void>
  appStorageDelete: (key: string) => Promise<void>
  /**
   * 本应用链路加密策略（可选：旧宿主不注入 = 无此能力，应用必须显性提示）
   *
   * 策略属于应用（2026-11-04 裁决）：应用在自己的设置页决定 off / preferred /
   * required，覆盖本应用全部 HTTP / WS 端点；宿主不设全局下限、只执行与只读审计。
   * 通道令牌已绑定本 app，只能读写自己。
   */
  appLinkCryptoGet?: () => Promise<'off' | 'preferred' | 'required'>
  appLinkCryptoSet?: (policy: 'off' | 'preferred' | 'required') => Promise<void>
  /**
   * 全局浮层状态快照（可选：旧宿主不注入）。
   *
   * 应用据 `supported && enabled` 决定整页是否继续渲染应用内浮球，避免
   * 「整页一份 + 壳级一份」双浮球；`reason` 供整页首屏一次性提示。
   */
  overlay?: {
    supported: boolean
    enabled: boolean
    reason?: 'unsupported' | 'disabled' | 'load-failed'
  }
  /** 宿主面事实（挂载时快照；后续变更经 handle.setLocale / setTheme 通知） */
  locale: string
  theme: string
  platform?: string
  /** 宿主路由传入的应用初始路径（应用以内存路由消化） */
  initialRoute: string
  /**
   * 宿主面事件出口（可选）。当前两种事件：
   * - `'navigate'`（payload = 宿主任一已知路径字符串）：请求壳路由跳转；
   * - `'route'`（payload = `{ path: string }`）：应用**自报内部当前页**——应用跑内存
   *   路由，宿主 history 看不到它的内部跳转，壳据此记住「切回该应用时回到哪一页」。
   */
  onEvent?: (type: string, payload: unknown) => void
  /**
   * 自定义监控面板装载（只对 monitor 的 env 注入）。
   *
   * monitor 提供统一壳；面板实现住提供方应用工程，由宿主经 bundle 缓存装载，
   * monitor 不直接 import 他人 bundle、不拼 asset URL。
   */
  mountMonitorPanel?: (
    root: HTMLElement,
    appId: string,
    panelId: string,
  ) => Promise<MonitorPanelHandle>
}

// ==================== 自定义监控面板（monitor 统一壳 ↔ 提供方整包） ====================

/**
 * 监控面板环境（收窄只读面）：只给提供方自己的令牌 / 只读存储。
 * 不提供宿主 `invoke`、写存储、导航、事件出口；面板无权新增权限。
 */
export interface MonitorPanelEnv {
  appId: string
  panelId: string
  /** 本应用插件面命令（与主界面同一令牌 / 权限；只在面板内只读取数） */
  appInvoke: <T = unknown>(command: string, ...args: unknown[]) => Promise<T>
  /** 本应用插件 KV 只读访问 */
  appStorageGet: <T = unknown>(key: string) => Promise<T | undefined>
  locale: string
  theme: string
  platform?: string
}

/** 监控面板句柄（monitor 切换页签 / 卸载时销毁） */
export interface MonitorPanelHandle {
  unmount(): Promise<void>
}

/** 提供方 app bundle 可选导出；未导出 = 没有该面板实现（不是错误） */
export type MountMonitorPanel = (
  root: HTMLElement,
  env: MonitorPanelEnv,
) => Promise<MonitorPanelHandle>

// ==================== 全局浮层（壳级常驻 ↔ 应用整包） ====================

/** 浮层位置（归一化比例 0..1，窗口 / DPI 变化不失效） */
export interface OverlayPosition {
  x: number
  y: number
}

/** 浮层装载环境（收窄面：不提供宿主 `invoke` / `apps` 桥 / 监控面板装载） */
export interface MountOverlayEnv {
  appId: string
  mountContract: string
  overlay: {
    /** 浮层契约版本（当前 '1'） */
    api: '1'
    /** 归一化位置（缺省 {1,1}） */
    position: OverlayPosition
    /** 浮球直径（px；宿主按 manifest 声明传入，缺省 52） */
    ballSize: number
    /** 位置回写（壳写壳偏好；拖拽抬手才调用） */
    onPositionChange: (position: OverlayPosition) => void
    /** 打开整页（壳执行 openApp；应用不直接改壳路由） */
    openFullView: () => void
  }
  appInvoke: <T = unknown>(command: string, ...args: unknown[]) => Promise<T>
  appStorageGet: <T = unknown>(key: string) => Promise<T | undefined>
  appStorageSet: (key: string, value: unknown) => Promise<void>
  appStorageDelete: (key: string) => Promise<void>
  locale: string
  theme: string
  platform?: string
}

/** 浮层句柄（壳随开关 / 路由 / 主题变化调用） */
export interface MountOverlayHandle {
  unmount(): Promise<void>
  setTheme?(theme: string): void
  setLocale?(locale: string): void
  /** 前台态：false = 当前应用面接管 / 壳不可见，浮层暂停动画与 idle 计时 */
  setActive?(active: boolean): void
  /** 壳设置里重置位置 / 外部更新偏好时同步浮球落点 */
  setPosition?(position: OverlayPosition): void
}

/** 应用 bundle 的浮层导出 */
export type MountOverlay = (root: HTMLElement, env: MountOverlayEnv) => Promise<MountOverlayHandle>

// ==================== 应用设置面板（宿主设置页 ↔ 应用整包） ====================

/**
 * 应用设置面板环境
 *
 * 设置面板与浮层共用同一套「应用已激活 + 通道令牌」前置；只提供应用自己的
 * 命令面与存储，不提供宿主 `invoke` / 壳路由控制。
 */
export interface MountSettingsEnv {
  appId: string
  mountContract: string
  appInvoke: <T = unknown>(command: string, ...args: unknown[]) => Promise<T>
  appStorageGet: <T = unknown>(key: string) => Promise<T | undefined>
  appStorageSet: (key: string, value: unknown) => Promise<void>
  appStorageDelete: (key: string) => Promise<void>
  locale: string
  theme: string
  platform?: string
  /** 应用浮层状态快照（应用设置面板可展示悬浮开关说明） */
  overlay?: {
    supported: boolean
    enabled: boolean
    reason?: 'unsupported' | 'disabled' | 'load-failed'
  }
}

/** 设置面板句柄 */
export interface MountSettingsHandle {
  unmount(): Promise<void>
  setTheme?(theme: string): void
  setLocale?(locale: string): void
}

/** 应用 bundle 的设置面板导出 */
export type MountSettings = (
  root: HTMLElement,
  env: MountSettingsEnv,
) => Promise<MountSettingsHandle>

/** app 前端挂载句柄（宿主卸载 / 路由通知用） */
export interface AppMountHandle {
  /** 卸载应用实例（销毁 Vue 实例 / 路由 / 监听） */
  unmount(): Promise<void>
  /** 宿主路由变化通知（应用内存路由消化；未实现 = 不支持宿主内路由切换） */
  setRoute?(route: string): void
  /**
   * 前台 / 后台切换通知（可选，2026-10-23 表面保活契约）。
   *
   * `false` = 应用界面已切到后台：DOM 与实例仍在（切回来原样），但已脱离文档、
   * 不再渲染；应用可据此暂停轮询 / 动画 / 高频定时器。
   * `true` = 回到前台（同一实例，不会重新 mount）。
   *
   * 未实现 = 壳照常保活，只是应用自己继续按原节奏跑。新增可选成员属兼容变更，
   * 不 bump {@link MOUNT_CONTRACT}。
   */
  setActive?(active: boolean): void
  /**
   * 全局浮层状态变化通知（可选）：壳开关 / 装载失败 / 恢复时通知**已挂载的整页
   * 实例**，整页据此切换应用内浮球与提示，无需重挂载。
   */
  setOverlayState?(state: {
    supported: boolean
    enabled: boolean
    reason?: 'unsupported' | 'disabled' | 'load-failed'
  }): void
  /** 宿主面事实变更通知（语言 / 主题） */
  setLocale?(locale: string): void
  setTheme?(theme: string): void
  /**
   * 应用内部返回（可选，2026-11-21）：与移动端系统返回同一分工。
   *
   * 平台工具栏「返回」/ 悬浮导航「返回」在应用全屏态时**先调本方法**，语义与移动端
   * `context.ui.onBackPressed` 的消费契约一致：
   * - `true` = 本次返回已被应用消费（应用内部退一页 / 收一层应用内浮层），平台不再退面；
   * - `false` / 未实现 = 应用已在根页面，平台兜底（回进入应用前的平台面，最终回主屏）。
   *
   * 「什么算上一页」由应用决定：应用自持内存路由，平台不解释其内部页面层级。
   * 应用在根页面必须返回 false（或直接不实现），否则用户按返回会「无反应」。
   * 同步返回：应用若需异步确认，先自行展示应用内确认层并返回 true（已接管）。
   *
   * 新增可选成员属兼容变更，不 bump {@link MOUNT_CONTRACT}——旧应用不实现时
   * 行为与旧宿主一致（返回直达平台面）。
   */
  back?(): boolean
}

/** 装载超时（秒）；超时 = 包损坏 / 契约不匹配，显性报错不静默 */
const MOUNT_TIMEOUT_MS = 8000

/**
 * 表面实例注册表（`appSurfaces`，见 `appSurfaceRegistry.ts`）：
 * 首次打开创建、切走 detach（保留）、停用 / 卸载 dispose（销毁）。
 */

/** 槽 ↔ 多任务卡的缩放飞行（`appSurfaceFlight.ts`），与注册表共用同一份记账 */
const surfaceFlight = createAppSurfaceFlight(appSurfaces)

/**
 * app 挂载包模块面：`mountApp` 必有（否则契约不匹配）。
 * `mountContract` 由各 app `entry.ts` 导出（与宿主 {@link MOUNT_CONTRACT} 比对）。
 */
interface AppBundleModule {
  mountContract?: string
  mountApp?: (root: HTMLElement, env: AppMountEnv) => Promise<AppMountHandle>
  mountMonitorPanel?: MountMonitorPanel
  /** 壳级全局浮层（manifest 声明 contributes.globalOverlay 时存在） */
  mountOverlay?: MountOverlay
  /** 应用设置面板（manifest 声明 contributes.settingsPanel 时存在） */
  mountSettings?: MountSettings
}

/**
 * 已装载模块（appId → import promise）。
 *
 * 主应用与多任务预览共用同一 bundle URL 和模块缓存：打开多任务层时不会重复下载 /
 * 重复执行同一份整包。**失败不缓存**——产物构建中 / 刚清理时首次 import 可能失败，
 * 必须能重试，否则一次失败被钉成「本进程永远挂不上」。
 */
const loadedModules = new Map<string, Promise<AppBundleModule>>()

/** 装载 app 前端模块（bundle URL + import 超时的唯一入口）
 *
 * 顺序不变量（ADR 0058 方案 A）：所有装载路径（挂载槽 / 多任务预览 / 监控面板）
 * 都以「应用已激活」为前提，而激活经 `useShellApps` 先取宿主面凭证（loader 会话，
 * 域内首个调用者生效）。**不得新增不经过 activate 就 import app 模块的路径**——
 * 那会让插件前端有机会抢在宿主前自取宿主面凭证。
 */
export async function loadAppModule(appId: string): Promise<AppBundleModule> {
  const cached = loadedModules.get(appId)
  if (cached) return cached
  const pending = (async () => {
    const bundleUrl = await appBundleUrl(appId)
    logger.log(`[AppMount] loading bundle: ${appId} <- ${bundleUrl}`)
    return (await importWithTimeout(bundleUrl, MOUNT_TIMEOUT_MS)) as AppBundleModule
  })()
  loadedModules.set(appId, pending)
  pending.catch(() => {
    if (loadedModules.get(appId) === pending) loadedModules.delete(appId)
  })
  return pending
}

/**
 * 校验 app 整包的挂载契约版本（动态 import 之后、创建 app 之前）。
 *
 * 不匹配 / 缺失 = **显性报错**：分发化之后宿主运行时与 app 产物可以独立升级，
 * 版本错位必须点名（appId / 期望值 / 实际值 / 修复指引），不能退化成 mount
 * 失败的白屏。错误由挂载槽捕获并落到失败面 + 日志（ADR 0030）。
 */
export function assertMountContract(appId: string, actual: string | undefined): void {
  if (actual === MOUNT_CONTRACT) return
  const actualText = actual === undefined ? '缺失（bundle 未导出该常量）' : `实际 "${actual}"`
  throw new Error(
    `app bundle "${appId}" 挂载契约不匹配（mountContract）：期望 "${MOUNT_CONTRACT}"，${actualText}。` +
      `请重编 app（应用仓 pnpm run build）后再挂载，或换用 mountContract 与 app 整包匹配的宿主版本。`,
  )
}

/**
 * 应用界面租约：挂载时（mount 之前）为应用持有 `net.transport`。
 *
 * 端点注册只写路由表，不启动监听器；「界面打开」是**未声明 `backgroundTransport`
 * 的应用**的传输面需求信号（服务端型应用由宿主在启动成功后持有，本调用为 no-op）。
 * 失败只记日志：应用本地界面仍可用，但不会对外广播（宿主命令返回
 * StartFailed 等错误，排障看日志）。
 */
async function notifySurfaceOpen(appId: string): Promise<void> {
  try {
    await invoke('plugin_surface_open', { appId, credential: await ensureHostCredential() })
  } catch (e) {
    logger.error(`[AppMount] surface open failed: ${appId}`, e)
  }
}

/** 应用界面租约：卸载时释放（未持有 = 幂等成功；失败只记日志） */
async function notifySurfaceClose(appId: string): Promise<void> {
  try {
    await invoke('plugin_surface_close', { appId, credential: await ensureHostCredential() })
  } catch (e) {
    logger.error(`[AppMount] surface close failed: ${appId}`, e)
  }
}

/** 应用实例容器：跨挂载槽移动（应用包自己的 Vue 实例挂在它里面） */
function createInstanceHost(staged = false): HTMLElement {
  const host = document.createElement('div')
  host.className = staged ? `app-instance-host ${APP_SURFACE_STAGED_CLASS}` : 'app-instance-host'
  return host
}

/** 是否已有保活实例（切回来走 attach，不重新 mount） */
export function hasAppSurface(appId: string): boolean {
  return appSurfaces.has(appId)
}

/** 列出所有保活实例（`ShellHost` 停用回收用） */
export function listAppSurfaces(): string[] {
  return appSurfaces.list()
}

/** 最近一次把实例放进挂载槽的槽元素（多任务普通收起时把前台实例送回去） */
let lastSlotEl: HTMLElement | null = null

/** 挂载槽最近一次**可见时**的实测尺寸（主屏打开多任务时槽隐藏，量不到布局） */
let lastViewportSize: { width: number; height: number } | null = null

/** 正在被观察的槽元素（与 `slotObserver` 一一对应） */
let observedSlotEl: HTMLElement | null = null
let slotObserver: ResizeObserver | null = null

/**
 * 记下槽的可见尺寸。
 *
 * 槽是应用区的唯一几何真源（所有应用共用同一个槽）。多任务层收起后槽会被
 * `v-show` 隐藏（clientWidth/Height = 0），所以在每次可见的时机记住它，供
 * 主屏打开多任务时定卡片形状。
 */
function rememberViewport(slotEl: HTMLElement | null): void {
  if (!slotEl) return
  const width = slotEl.clientWidth
  const height = slotEl.clientHeight
  if (width > 0 && height > 0) lastViewportSize = { width, height }
}

/**
 * 盯着槽的尺寸变化：窗口 / 工具栏变化后应用区几何就变了，而后台实例与多任务卡
 * 都不会再经过 `attachAppSurface`（那条路径才顺手记一次尺寸）。不盯的话缓存会停在
 * 上一次 attach 的旧值，卡片比例与预览布局尺寸一起过期。
 */
function observeSlot(slotEl: HTMLElement): void {
  if (observedSlotEl === slotEl) return
  slotObserver?.disconnect()
  slotObserver = null
  observedSlotEl = slotEl
  if (typeof ResizeObserver === 'undefined') return
  slotObserver = new ResizeObserver(() => rememberViewport(observedSlotEl))
  slotObserver.observe(slotEl)
}

/** 槽节点被拆除（壳重挂 / 测试回收）：缓存与观察器随之失效 */
function forgetSlot(): void {
  lastSlotEl = null
  lastViewportSize = null
  slotObserver?.disconnect()
  slotObserver = null
  observedSlotEl = null
}

/** 把保活实例放回挂载槽（切回来）；返回 false = 没有实例（应走 mountAppBundle） */
export function attachAppSurface(slotEl: HTMLElement, appId: string): boolean {
  // 正在飞行的实例由飞行层代管：槽要接手就立刻结束飞行（不触发旧落地意图）
  surfaceFlight.cancel(appId)
  if (!appSurfaces.attach(appId, slotEl)) return false
  // 接手完成再结束停靠：容器放回原层序；飞行层里没有实例了才回收
  surfaceFlight.unpark(appId)
  lastSlotEl = slotEl
  observeSlot(slotEl)
  rememberViewport(slotEl)
  return true
}

/**
 * 多任务卡：把实例搬进卡片缩略区（真实实例、按应用区整幅尺寸等比缩放）。
 *
 * 卡片不是前台：实例在预览期间不收到 `setActive(true)`，收起后仍是后台实例。
 *
 * 布局尺寸取 `appViewportSize()`（当前应用区几何），不取实例自己的旧实测：
 * 窗口变过之后旧尺寸与缩略区比例脱钩，contain 只会留边（比例不对 + 没铺满）。
 *
 * @returns false = 没有保活实例（例如装载失败 / 已被停用）→ 卡片回退品牌卡
 */
export function presentAppSurfaceInPreview(
  appId: string,
  boxEl: HTMLElement,
  boxSize?: PreviewBoxSize,
): boolean {
  surfaceFlight.cancel(appId)
  const ok = appSurfaces.attachPreview(appId, boxEl, boxSize, appViewportSize() ?? undefined)
  // 接手完成再结束停靠（见 attachAppSurface）
  surfaceFlight.unpark(appId)
  return ok
}

/** 卡片尺寸 / 应用区几何变化（窗口缩放 / 卡片数变化）：重算布局尺寸与等比缩放 */
export function fitAppSurfacePreview(appId: string, boxSize?: PreviewBoxSize): boolean {
  return appSurfaces.fitPreview(appId, boxSize, appViewportSize() ?? undefined)
}

/** 卡片卸载：把实例从卡片摘下（保留实例，回后台不渲染） */
export function leaveAppSurfacePreview(appId: string): boolean {
  // 飞行中的实例不在卡片里（落地由飞行回调接手）：卡片卸载不得把它摘走
  if (surfaceFlight.isFlying(appId)) return false
  return appSurfaces.detachPreview(appId)
}

/**
 * 缩放飞行：实例从挂载槽飞进多任务卡的缩略区（`box` = 缩略区盒子的视口矩形）。
 *
 * 多任务层入场时前台页不「原地消失再出现在卡片里」，而是缩小飞进自己的卡——
 * 没有品牌占位卡闪现，也没有槽里空成壁纸的那一帧。落地后调用方让卡片接手
 * （`AppSurfaceTile` 的 `deferred` 解除）。
 *
 * @returns false = 没有实例 / 量不到应用区几何（调用方保持瞬时路径）
 */
export function flyAppSurfaceToPreview(
  appId: string,
  box: SurfaceBox,
  onArrive?: () => void,
): boolean {
  const surface = appSurfaces.get(appId)
  const layout = appViewportSize() ?? surface?.size ?? null
  if (!layout) return false
  // 前台页还在挂载槽里：**原地**缩放飞进卡片（不重新挂载 → 整页不会空白几帧）；
  // 落地后继续停在槽里（卡片位置），直到层收起或它被搬走
  const stayIn =
    lastSlotEl &&
    (surface?.location === 'slot' || surface?.host.parentElement === lastSlotEl)
      ? lastSlotEl
      : undefined
  return surfaceFlight.fly(appId, layout, {
    to: box,
    durationMs: flightDurationMs(),
    onArrive,
    stayIn,
  })
}

/**
 * 缩放飞行：实例从多任务卡飞回挂载槽（多任务层收起 / 点卡切换）。
 *
 * 目标应用首次装载（还没有实例）时，调用方让**原前台页**飞回槽顶位，新实例暂存
 * 就绪后同帧换位——装载期不露壁纸。
 *
 * @returns false = 没有实例 / 槽不可见（调用方保持瞬时路径）
 */
export function flyAppSurfaceToSlot(appId: string, onArrive?: () => void): boolean {
  const surface = appSurfaces.get(appId)
  const layout = appViewportSize() ?? surface?.size ?? null
  const box = slotBox()
  if (!layout || !box) return false
  // 已经停在槽里（原地停靠在卡片位置的前台页）：原地放大回槽，不重新挂载
  const stayIn =
    lastSlotEl && surface?.host.parentElement === lastSlotEl ? lastSlotEl : undefined
  return surfaceFlight.fly(appId, layout, {
    to: box,
    durationMs: flightDurationMs(),
    onArrive,
    stayIn,
  })
}

/** 实例是否正在槽 ↔ 卡之间飞行 */
export function isAppSurfaceFlying(appId: string): boolean {
  return surfaceFlight.isFlying(appId)
}

/** 飞行结束（落地或取消）后兑现；没有飞行时立即兑现（挂载槽换位前等它） */
export function whenAppSurfaceLanded(appId: string): Promise<void> {
  return surfaceFlight.landed(appId)
}

/** 挂载槽当前的视口矩形（槽隐藏 / 已拆除时为 null） */
function slotBox(): SurfaceBox | null {
  if (!lastSlotEl) return null
  if (!lastSlotEl.isConnected) {
    forgetSlot()
    return null
  }
  const rect = lastSlotEl.getBoundingClientRect()
  if (!(rect.width > 0) || !(rect.height > 0)) return null
  return { left: rect.left, top: rect.top, width: rect.width, height: rect.height }
}

/**
 * 飞行时长（ms）——真源是壳的 `--motion-duration-base`（与层淡入淡出同一套 token），
 * 量不到（无布局的测试环境）回 200ms；过渡由 `appSurfaceFlight` 逐帧写 transform。
 */
function flightDurationMs(): number {
  if (typeof document === 'undefined') return 200
  const raw = getComputedStyle(document.documentElement)
    .getPropertyValue('--motion-duration-base')
    .trim()
  const value = Number.parseFloat(raw)
  if (!Number.isFinite(value) || value <= 0) return 200
  return raw.endsWith('ms') ? value : value * 1000
}

/** 多任务普通收起（没有切换应用）：把前台实例送回最近一次的挂载槽 */
export function returnAppSurfaceToSlot(appId: string): boolean {
  if (!lastSlotEl) return false
  return attachAppSurface(lastSlotEl, appId)
}

/**
 * 多任务层打开期间把挂载槽里的实例整体淡出（关闭时恢复）。
 *
 * 只给**没有多任务卡的实例**用（服务型应用）：它留在槽里，层的淡入要 130ms，
 * 这段窗口里整页会从「应用页面」变成「模糊底下的壁纸」，让它与层同节奏淡出，
 * 视觉连续。有卡片的前台应用不走这里——它在层入场时缩放飞进自己的卡
 * （见 {@link flyAppSurfaceToPreview}），槽里不留东西。
 *
 * 只加一个类、不做 DOM 搬运；实例是否在槽里由注册表决定，这里是纯视觉层。
 */
export function veilAppSurfaceSlot(veiled: boolean): void {
  if (!lastSlotEl) return
  if (!lastSlotEl.isConnected) {
    forgetSlot()
    return
  }
  lastSlotEl.classList.toggle('is-shell-veiled', veiled)
}

/**
 * 应用区整幅尺寸（px）——卡片缩略区形状与预览布局尺寸的**共同真源**。
 *
 * 取**挂载槽**的实测尺寸，不是某个实例的缓存尺寸：
 * - 多任务打开时前台实例已经被搬进卡片（`location = 'preview'`），按实例找「前台」
 *   会落空，只能拿到后台实例在切走那一刻的旧尺寸；
 * - 窗口缩放 / 字号档位变化后，后台实例的旧尺寸与当前应用区不一致，整批卡片会按
 *   过期比例解算（缩略区变扁），看起来就是「卡片没显示应用界面」。
 *
 * 槽可见时用实时尺寸（顺手刷新缓存）；主屏隐藏时用最近一次可见尺寸。
 *
 * @returns null = 还没量到任何几何（首帧 / 全部已停用）→ 调用方回退实例实测 / 默认值
 */
export function appViewportSize(): { width: number; height: number } | null {
  // 槽节点被拆除（壳重挂 / 测试回收）：缓存随之失效，不能拿上一份壳的尺寸去算比例
  if (lastSlotEl && !lastSlotEl.isConnected) forgetSlot()
  rememberViewport(lastSlotEl)
  if (lastViewportSize) return { ...lastViewportSize }
  // 还没有槽尺寸（首帧 / 从未挂载）：退回任一实例的最近实测
  for (const appId of appSurfaces.list()) {
    const size = appSurfaces.get(appId)?.size
    if (size && size.width > 0 && size.height > 0) return { ...size }
  }
  return null
}

/**
 * 应用区整幅的宽高比（宽 / 高）。
 *
 * 多任务卡片用它定缩略区形状（`recentsLayout.RecentsCardMetrics.aspect`）：缩略区比例
 * 与应用页一致时，卡片里的实例按 contain 缩放正好铺满、不留边也不裁切。
 *
 * @returns 0 = 还没量到任何实例（首帧 / 全部已停用）→ 调用方用默认 16:10
 */
export function appViewportAspect(): number {
  const size = appViewportSize()
  return size ? size.width / size.height : 0
}

/**
 * 切走：把实例容器从挂载槽移除，但**保留实例**（DOM / 组件状态 / 内存路由原样）。
 *
 * 不释放界面租约——应用仍在运行，只是不在前台；真正回收在
 * [`disposeAppBundle`]（停用 / 卸载）。后台不渲染（容器脱离文档），JS 定时器继续。
 */
export function detachAppBundle(appId: string): boolean {
  surfaceFlight.cancel(appId)
  const ok = appSurfaces.detach(appId)
  // 接手完成再结束停靠（见 attachAppSurface）
  surfaceFlight.unpark(appId)
  return ok
}

/** 停用 / 卸载：真正销毁实例并释放界面租约（幂等） */
export async function disposeAppBundle(appId: string): Promise<void> {
  if (!appSurfaces.has(appId)) return
  surfaceFlight.cancel(appId)
  try {
    await appSurfaces.dispose(appId)
  } catch (e) {
    logger.error(`[AppMount] dispose failed: ${appId}`, e)
  }
  surfaceFlight.unpark(appId)
  await notifySurfaceClose(appId)
}

/** @deprecated 停用 / 卸载请用 {@link disposeAppBundle}；切走请用 {@link detachAppBundle} */
export const unmountAppBundle = disposeAppBundle

/** 在途首次装载（appId → promise；并发首次打开合并用） */
const mounting = new Map<string, Promise<AppMountHandle>>()

/**
 * 装载并挂载一个 app 前端到挂载槽元素（首次打开）。
 *
 * 已有保活实例（切回来）不走这里：调用方先用 [`hasAppSurface`] +
 * [`attachAppSurface`] 复用实例——**不能重复 mount**：会重建 DOM / 丢状态，
 * 且 `refreshChannelToken` 会换发令牌、作废后台实例正在用的身份。
 *
 * 并发首次打开（用户快速切走再切回同一应用）合并为一次 mount：后到者等前一个
 * 装载完成后直接 attach。否则两个 Vue 实例会争同一 appId 的记账（一个变孤儿、
 * 界面租约被重复 acquire），这正是保活形态下最容易泄漏的路径。
 *
 * `staged = true`（换应用装载期）：实例按暂存类落进槽里（绝对定位 + 不可见），
 * **不 attach**——调用方保留旧实例继续占位，等新实例装载完成后再
 * `attachAppSurface` 一次性换位。这样首次装载的几百毫秒里界面不会空成壁纸。
 */
export function mountAppBundle(
  slotEl: HTMLElement,
  env: AppMountEnv,
  options?: { staged?: boolean },
): Promise<AppMountHandle> {
  const appId = env.appId
  const staged = options?.staged === true
  const existing = appSurfaces.get(appId)
  if (existing) {
    // 暂存语义下不抢槽：调用方自己决定何时 attach（与旧实例换位）
    if (!staged) attachAppSurface(slotEl, appId)
    return Promise.resolve(existing.handle as AppMountHandle)
  }

  const pending = mounting.get(appId)
  if (pending) {
    return pending.then((handle) => {
      // 先到的装载已把实例登记进注册表：本槽只做 attach，绝不再 mount 一份。
      // 暂存语义下先摘回后台，等调用方换位后再 attach（不提前进布局）。
      if (staged) detachAppBundle(appId)
      else attachAppSurface(slotEl, appId)
      return handle
    })
  }

  const started = mountAppSurface(slotEl, env, staged).finally(() => {
    if (mounting.get(appId) === started) mounting.delete(appId)
  })
  mounting.set(appId, started)
  return started
}

/** 首次装载实体（`mountAppBundle` 已处理复用 / 合并，这里只管建实例） */
async function mountAppSurface(
  slotEl: HTMLElement,
  env: AppMountEnv,
  staged: boolean,
): Promise<AppMountHandle> {
  const appId = env.appId
  const module = await loadAppModule(appId)
  assertMountContract(appId, module.mountContract)
  if (typeof module.mountApp !== 'function') {
    throw new Error(`app bundle "${appId}" does not export mountApp (contract mismatch)`)
  }

  // 界面首次打开即租用传输面：先于 mount，让应用首屏的网络路径在服务就绪后运行；
  // mount 失败释放，避免失败挂载留下租约。切走 / 切回不再 acquire / release。
  await notifySurfaceOpen(appId)
  const host = createInstanceHost(staged)
  slotEl.appendChild(host)
  let handle: AppMountHandle
  try {
    handle = await module.mountApp(host, env)
  } catch (e) {
    host.remove()
    await notifySurfaceClose(appId)
    throw e
  }
  appSurfaces.register(appId, host, handle as AppSurfaceHandle)
  if (!staged) attachAppSurface(slotEl, appId)
  logger.log(`[AppMount] mounted: ${appId}${staged ? ' (staged)' : ''}`)
  return handle
}

/**
 * 在容器中装载提供方 app 的自定义监控面板（host-mediated；monitor 只拿句柄）。
 *
 * - 复用 {@link loadAppModule} 的 bundle 缓存；不重复下载；
 * - 校验 mountContract 与可选导出存在，失败 fail-visible（点名 appId / panelId）；
 * - 面板实例与主应用实例生命周期独立，句柄由调用方（monitor）持有并负责卸载。
 */
export async function mountAppMonitorPanel(
  root: HTMLElement,
  env: MonitorPanelEnv,
): Promise<MonitorPanelHandle> {
  const module = await loadAppModule(env.appId)
  assertMountContract(env.appId, module.mountContract)
  if (typeof module.mountMonitorPanel !== 'function') {
    throw new Error(
      `app bundle "${env.appId}" 未导出 mountMonitorPanel（panel=${env.panelId}）` +
        `——manifest contributes.monitorPanels 有声明但实现缺失`,
    )
  }
  const handle = await module.mountMonitorPanel(root, env)
  if (!handle || typeof handle.unmount !== 'function') {
    throw new Error(
      `app bundle "${env.appId}" mountMonitorPanel 返回的句柄非法（panel=${env.panelId}）`,
    )
  }
  logger.log(`[AppMount] mounted monitor panel: ${env.appId}/${env.panelId}`)
  return handle
}

/**
 * 装载应用设置的壳级全局浮层（manifest `contributes.globalOverlay`）。
 *
 * 前置：调用方必须先完成应用激活并取得通道令牌（与 {@link loadAppModule} 同一
 * ADR 0058 约束，不得绕过 activate 直接 import 应用模块）。装载失败不吞：
 * 点名 appId 与导出缺失，由壳状态机落 `Failed` 并保留原因供设置卡展示。
 */
export async function mountOverlayBundle(
  root: HTMLElement,
  env: MountOverlayEnv,
): Promise<MountOverlayHandle> {
  const module = await loadAppModule(env.appId)
  assertMountContract(env.appId, module.mountContract)
  if (typeof module.mountOverlay !== 'function') {
    throw new Error(
      `app bundle "${env.appId}" 未导出 mountOverlay` +
        `——manifest contributes.globalOverlay 有声明但实现缺失`,
    )
  }
  const handle = await module.mountOverlay(root, env)
  if (!handle || typeof handle.unmount !== 'function') {
    throw new Error(`app bundle "${env.appId}" mountOverlay 返回的句柄非法`)
  }
  logger.log(`[AppMount] mounted global overlay: ${env.appId}/${env.overlay.api}`)
  return handle
}

/**
 * 装载应用设置面板（manifest `contributes.settingsPanel`）。
 *
 * 与浮层同一激活前置；面板实例独立于整页实例，由设置卡持有并在卸载 / 应用停用
 * 时销毁。壳只提供卡片容器与命令 / 存储面，不解释面板内容。
 */
export async function mountAppSettings(
  root: HTMLElement,
  env: MountSettingsEnv,
): Promise<MountSettingsHandle> {
  const module = await loadAppModule(env.appId)
  assertMountContract(env.appId, module.mountContract)
  if (typeof module.mountSettings !== 'function') {
    throw new Error(
      `app bundle "${env.appId}" 未导出 mountSettings` +
        `——manifest contributes.settingsPanel 有声明但实现缺失`,
    )
  }
  const handle = await module.mountSettings(root, env)
  if (!handle || typeof handle.unmount !== 'function') {
    throw new Error(`app bundle "${env.appId}" mountSettings 返回的句柄非法`)
  }
  logger.log(`[AppMount] mounted settings panel: ${env.appId}`)
  return handle
}

/** 通知已挂载 app：宿主路由变化（实例可能处于后台保活态，仍要同步） */
export async function notifyAppRoute(appId: string, route: string): Promise<void> {
  const surface = appSurfaces.get(appId)
  if (!surface) return
  try {
    ;(surface.handle as AppMountHandle).setRoute?.(route)
  } catch (e) {
    logger.error(`[AppMount] setRoute failed: ${appId}`, e)
  }
}

/**
 * 通知已挂载 app：全局浮层开关 / 装载状态变化。
 *
 * 整页实例据此切换应用内浮球（壳级浮层生效时不出现双浮球），失败只记日志，
 * 不影响壳的浮层状态机。
 */
export function notifyAppOverlayState(
  appId: string,
  state: {
    supported: boolean
    enabled: boolean
    reason?: 'unsupported' | 'disabled' | 'load-failed'
  },
): void {
  const surface = appSurfaces.get(appId)
  if (!surface) return
  try {
    ;(surface.handle as AppMountHandle).setOverlayState?.(state)
  } catch (e) {
    logger.warn(`[AppMount] setOverlayState failed: ${appId}`, e)
  }
}

/**
 * 应用整包目录（路径真源 = 宿主 `plugin_get_asset_dir`，**按 appId 解析**）。
 *
 * 应用整包可能住内置目录（随包）或用户 zip 安装目录（`app_data_dir/plugins`），
 * 只有宿主知道内核实际加载的是哪一份（同 id 更新副本由版本裁决胜出），前端不得
 * 自己拼根目录。
 *
 * 按 appId 缓存：同一应用重复挂载 / 重试不重复 IPC；**失败不缓存**——第一次挂载
 * 可能早于产物就绪（构建中 / 刚清理 / 安装尚未完成），重试必须能重新问宿主，
 * 否则一次失败会被钉成「本进程永远挂不上」。
 */
const bundleDirPromises = new Map<string, Promise<string>>()

function appBundleDir(appId: string): Promise<string> {
  const cached = bundleDirPromises.get(appId)
  if (cached) return cached
  const pending = invoke<string>('plugin_get_asset_dir', { appId }).catch((e) => {
    bundleDirPromises.delete(appId)
    throw e
  })
  bundleDirPromises.set(appId, pending)
  return pending
}

/**
 * app 前端整包 URL：`<宿主给出的应用整包目录>/index.js`（目录已含 appId）。
 *
 * 目录由宿主解析（含 dev 回退 / 用户安装目录），前端不拼任何
 * `resources/plugins` 字面量——同一份路径约定只留一处，避免再次出现
 * 「后端对、前端少一层 / 用户安装的应用挂不上」的静默 404。
 */
async function appBundleUrl(appId: string): Promise<string> {
  const dir = await appBundleDir(appId)
  return convertFileSrc(await join(dir, 'index.js'))
}

/** 动态 import 带超时（装载挂死 = 显性报错，不白屏） */
function importWithTimeout(url: string, timeoutMs: number): Promise<unknown> {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      reject(new Error(`app bundle import timed out after ${timeoutMs}ms`))
    }, timeoutMs)
    import(/* @vite-ignore */ url)
      .then((m) => {
        clearTimeout(timer)
        resolve(m)
      })
      .catch((e) => {
        clearTimeout(timer)
        reject(e)
      })
  })
}

export function useAppMount() {
  return {
    mountAppBundle,
    hasAppSurface,
    attachAppSurface,
    detachAppBundle,
    disposeAppBundle,
    /** @deprecated 用 disposeAppBundle（停用） / detachAppBundle（切走） */
    unmountAppBundle,
    listAppSurfaces,
    notifyAppRoute,
    notifyAppOverlayState,
    presentAppSurfaceInPreview,
    fitAppSurfacePreview,
    leaveAppSurfacePreview,
    flyAppSurfaceToPreview,
    flyAppSurfaceToSlot,
    isAppSurfaceFlying,
    whenAppSurfaceLanded,
    returnAppSurfaceToSlot,
    veilAppSurfaceSlot,
    appViewportAspect,
  }
}
