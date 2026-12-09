/**
 * Plugin Loader
 *
 * 加载、激活、停用插件的 TS/Vue 前端模块
 * 插件代码编译进主 bundle，通过 import() 从 http://tauri.localhost/ 加载
 */

import type {
  PluginInfo,
  PluginModule,
  PluginContext,
  MonitorPanelEnv,
  MonitorPanelHandle,
  MountSettingsEnv,
  MountSettingsHandle,
  MountOverlayEnv,
  MountOverlayHandle,
} from './types'
import { nextTick } from 'vue'
import i18n from '@/locales'
import { logger } from '@/utils/frontendLogger'
import * as pluginCmds from './commands'
import type { PluginShellInfo } from './commands'
import { ensureHostCredential, ensureChannelToken } from './credentials'
import { toPluginAssetUrl } from './assets'
import { createPluginContext } from './context'
import { clearPluginEvents } from './events'
import { getPluginRegistry } from './registry'
import { disposeAppRunScope, loadPluginModuleScoped } from './app-run-scope'

/** 已激活的插件实例 */
interface ActivePlugin {
  manifest: PluginInfo
  module: PluginModule
  context: PluginContext
}

/** 前端模块导入超时（毫秒） */
const IMPORT_TIMEOUT = 5000

/** 应用包挂载契约版本（与桌面 MOUNT_CONTRACT 同值；破坏性形状变更才 bump） */
export const MOBILE_MOUNT_CONTRACT = '1'

/** 启动扫描就绪轮询间隔（毫秒） */
const STARTUP_SCAN_POLL_MS = 250

/** 启动扫描就绪等待上限（毫秒） */
const STARTUP_SCAN_TIMEOUT_MS = 20000

/** 插件加载器 */
class PluginLoaderClass {
  private plugins: Map<string, ActivePlugin> = new Map()
  private scanRetryTimer: ReturnType<typeof setTimeout> | null = null
  private scanRetryStartedAt = 0
  /** 前端装载在途表：同一插件的并发入口合并为一次装载 */
  private frontendLoads: Map<string, Promise<void>> = new Map()

  /**
   * 应用启动时只预载「启动时自动激活」应用的前端模块
   *
   * 移动端是应用模型：启动只扫描已安装 wasm-app，不启动任何应用。只有显式
   * 打开自启动开关（`plugin.autostart.{id}`）的应用才会在 boot 预载，
   * 其余应用由用户在宿主壳里点击后经 `activate()` 加载（后端激活 + 前端模块）。
   *
   * 自启偏好随清单同位返回（`plugin_list_loaded` 的 `autostart` 字段），不再
   * 逐插件发 `plugin_is_autostart`——冷启动主链上的 N 次串行 IPC 就消在这里。
   */
  async loadAll(): Promise<void> {
    // 先于任何插件模块 import：loader 会话域内首个调用者生效（ADR 0058）——
    // 插件代码只在模块被导入后才开始运行，宿主前端 bootstrap 必须先占住
    // 本页面加载的密钥位，否则插件前端可抢先自取宿主面凭证
    await ensureHostCredential()
    const manifests = await pluginCmds.pluginListLoaded()
    logger.log(`[PluginLoader] Found ${manifests.length} plugin(s)`)
    await this.loadManifests(manifests)

    // 后端在 setup 的异步任务里解压内置插件 → 初始化 WASM 运行时 → 扫描加载，
    // 实测全程数秒（设备上 WASM 编译慢）。前端首次查询 plugin_list_loaded 极可能
    // 落在扫描完成前，拿到空列表 → 遍历 0 个 manifest → 扩展点（工具箱/导航/设置/
    // 终端）全部丢失，直到手动重开插件才恢复。此处异步轮询兜底：扫描完成（列表
    // 非空）即补载；loadAll 本身已在 mount 之后的后台任务里跑（main.ts），不阻塞首帧。
    if (manifests.length === 0) {
      this.scheduleScanRetry()
    }
  }

  /** 启动扫描未完成时按间隔轮询补载，直到列表非空或超时放弃 */
  private scheduleScanRetry(): void {
    if (this.scanRetryTimer) return
    this.scanRetryStartedAt = Date.now()
    const tick = async () => {
      this.scanRetryTimer = null
      try {
        const manifests = await pluginCmds.pluginListLoaded()
        logger.log(`[PluginLoader] Scan retry: found ${manifests.length} plugin(s)`)
        if (manifests.length > 0) {
          await this.loadManifests(manifests)
          return
        }
      } catch (e) {
        // 后端尚未就绪时命令异常：继续轮询，直到超时
        logger.warn('[PluginLoader] Scan retry query failed, will retry:', e)
      }
      if (Date.now() - this.scanRetryStartedAt < STARTUP_SCAN_TIMEOUT_MS) {
        this.scanRetryTimer = setTimeout(tick, STARTUP_SCAN_POLL_MS)
      } else {
        logger.warn('[PluginLoader] Plugin scan not ready after timeout; entries need manual re-toggle')
      }
    }
    this.scanRetryTimer = setTimeout(tick, STARTUP_SCAN_POLL_MS)
  }

  /** 逐插件加载前端模块（幂等：重试/重复调用时跳过已加载插件） */
  private async loadManifests(manifests: PluginShellInfo[]): Promise<void> {
    for (const manifest of manifests) {
      // Rust-only 插件：前端无需加载
      if (manifest.pluginType === 'backend') {
        logger.log(`[PluginLoader] Rust plugin ${manifest.id} managed by backend`)
        continue
      }

      if (this.plugins.has(manifest.id)) continue

      // 门禁取「启动时自动激活」偏好（`plugin.autostart.{id}`），
      // 而非插件运行时状态、也不是启用偏好：
      // - 不用运行时状态：后端 boot 自动激活是异步任务，前端首次查
      //   `plugin_list_loaded` 可能拿到尚未完成的 Loaded 态，据此跳过会
      //   让本应自启的应用漏载；偏好是持久化存储，查询时立即可用。
      // - 不用启用偏好（`plugin.enabled.{id}`）：启用只表示「应用可用」，
      //   与 boot 是否启动解耦（持久化 ≠ 自启动）。业务应用缺省不自启，前端
      //   自然也不预载，避免「前端已加载但后端未运行」的悬空状态
      //   （loader.activate 会因 plugins Map 已有记录而短路后端激活）。
      // - 缺省口径归后端（L1/L2 服务缺省 true、L3 应用缺省 false，
      //   `PluginManager::is_autostart`）：前端不得自己再定一套缺省，否则
      //   服务型应用会在预载面被静默漏掉。
      const isAutostart = manifest.autostart
      if (!isAutostart) {
        logger.log(`[PluginLoader] Plugin ${manifest.id} not autostart, skipping frontend load`)
        continue
      }

      // 按运行时状态补充门禁（意图优先，状态辅助）：
      // - activating 中间态：后端仍在激活进行中，跳过本次前端加载，等最终态轮询兜底
      // - degraded：后端实例在运行、命令可用，UI 入口照常挂载，仅标注降级原因
      // 状态值取线上 camelCase（真源 = 共享 crate 的 PluginState serde 属性）
      const st = manifest.state
      if (st.state === 'activating') {
        logger.log(`[PluginLoader] Plugin ${manifest.id} activating, deferring frontend load`)
        continue
      }
      if (st.state === 'degraded') {
        logger.warn(`[PluginLoader] Plugin ${manifest.id} loaded but degraded: ${st.error}`)
      }

      await this.loadFrontend(manifest)
    }
  }

  /**
   * 激活指定插件
   *
   * 后端激活与前端加载分步收口：后端激活失败仅标记错误（无实例存活可拆）；
   * 前端加载失败的对称拆解（clearPlugin + 后端停用 + markError）由 loadFrontend
   * 内部完成，此处不重复处理
   */
  async activate(pluginId: string, knownInfo?: PluginInfo): Promise<void> {
    if (this.plugins.has(pluginId)) return

    // 壳数据源（pluginAppSource.launch）已取过同一份 info 时直接复用：
    // 打开应用的链路上每多一次全量清单查询就多一段等待
    const info = knownInfo ?? (await pluginCmds.pluginGetInfo(pluginId))
    if (!info) {
      logger.error(`[PluginLoader] Plugin ${pluginId} not found`)
      return
    }

    try {
      await pluginCmds.pluginActivate(pluginId)
    } catch (e: any) {
      logger.error(`[PluginLoader] Failed to activate ${pluginId}:`, e)
      // 自报面身份（issue #28）：宿主代报用 loader 会话（可作用于任意目标）
      await pluginCmds.pluginMarkError(
        pluginId,
        e.message || 'Activation failed',
        await ensureHostCredential(),
      )
      return
    }
    await this.loadFrontend(info)
  }

  /**
   * 停用插件
   *
   * 对称拆解（幂等）：即使前端模块从未加载成功（plugins Map 无记录），后端
   * WASM 实例也可能因 plugin_activate 成功而存活（持有 mDNS browse 句柄等），
   * 必须通知后端停用，保证「前端注册表为空 ⇔ 后端非存活」。前端侧各步存在则
   * 执行、缺失则跳过；重复调用无副作用（后端对未激活/已停用状态幂等早退）。
   *
   * 除资源回收外还作废运行期 store 作用域（disposeAppRunScope）：停止应用 =
   * store 停止运行，再次 activate 是全新 store；模块在内不在内都执行（无作用域时
   * 为 no-op）。
   */
  async deactivate(pluginId: string): Promise<void> {
    const plugin = this.plugins.get(pluginId)

    if (plugin) {
      // 清理所有 Disposable：先取快照——每个句柄 dispose 时会把**自己**从
      // `_disposables` 里摘掉（自摘改自 F8），直接 forEach 原数组会跳过后继条目
      for (const d of [...plugin.context._disposables]) {
        try { d.dispose() } catch (e) {
          logger.error(`[PluginLoader] Error disposing resource for ${pluginId}:`, e)
        }
      }

      // 调用插件的 deactivate（先于注册表清理：若模块停用期间再注册，随后即被清掉）
      if (plugin.module.deactivate) {
        try { await plugin.module.deactivate() } catch (e) {
          logger.error(`[PluginLoader] Error in deactivate for ${pluginId}:`, e)
        }
      }

      this.plugins.delete(pluginId)
    }

    // 清理事件监听与注册表：前端模块未加载时也执行（激活期失败残留兜底）。
    // 兜底清理失败不中断后续流程，避免注册表残留
    try {
      clearPluginEvents(pluginId)
    } catch (e) {
      logger.error(`[PluginLoader] Error clearing events for ${pluginId}:`, e)
    }

    try {
      getPluginRegistry().clearPlugin(pluginId)
    } catch (e) {
      logger.error(`[PluginLoader] Error clearing registry for ${pluginId}:`, e)
    }

    // 先等一次 Vue flush，让运行面组件随注册表清理真正卸载，再通知后端停用。
    // 顺序不可反：后端停用会撤销插件的全部权限，而组件卸载与在途初始化
    // （get-settings / get-device-snapshot 等）可能晚于一次 IPC 往返才落地；
    // 若二者并行，这些命令会在权限已撤销后到达，报成 `permission denied`
    // （真机日志：Plugin deactivated 后 7~20ms 出现 storage / mdns 拒绝）。
    // 前端先收口 ⇔ 后端后停用，停用后不会再有插件命令在途。
    await nextTick()

    // 通知后端（无论前端模块是否加载过）
    try {
      await pluginCmds.pluginDeactivate(pluginId)
    } catch (e) {
      logger.error(`[PluginLoader] Error notifying backend for deactivation of ${pluginId}:`, e)
    }

    // 运行期 store 作用域作废：组件已在上一步 flush 中卸载，此时 $dispose 不会
    // 把半死的 store 留在渲染路径上。作用域丢弃后，再次激活 useStore() 会新建
    // store（回到初始 state）。
    disposeAppRunScope(pluginId)

    logger.log(`[PluginLoader] Plugin deactivated: ${pluginId}`)
  }

  /**
   * 装载提供方应用的自定义监控面板（monitor 统一壳用；宿主中介）。
   *
   * 只 import 提供方前端模块并调用其可选 `mountMonitorPanel` 导出；
   * **不调用 activate**——面板是只读旁路，不因被监控而启动应用后端。
   * 面板需要后端数据时自行显示「应用未运行」或由用户先启动应用。
   */
  async mountMonitorPanel(
    container: HTMLElement,
    appId: string,
    panelId: string,
  ): Promise<MonitorPanelHandle> {
    const info = await pluginCmds.pluginGetInfo(appId)
    if (!info) throw new Error(`monitor panel provider not found: ${appId}`)
    const module = await loadPluginModuleScoped(appId, () =>
      this.importWithTimeout(toPluginAssetUrl(info.extensionPath, info.main)),
    )
    if (typeof module.mountMonitorPanel !== 'function') {
      throw new Error(
        `plugin ${appId} 未导出 mountMonitorPanel（panel=${panelId}）——` +
          `manifest contributes.monitorPanels 有声明但实现缺失`,
      )
    }
    const env: MonitorPanelEnv = {
      appId,
      panelId,
      // 面板代码属于提供方应用本身 ⇒ 用**该应用**的通道令牌（issue #28）；
      // 应用未运行时宿主拒签，面板自行显示「应用未运行」（与 mountMonitorPanel
      // 不激活后端的既有契约一致）
      appInvoke: async (command, ...args) =>
        pluginCmds.pluginInvoke(appId, command, args[0] ?? null, await ensureChannelToken(appId)),
      appStorageGet: async (key) => pluginCmds.pluginStorageGet(appId, key, await ensureChannelToken(appId)),
      locale: i18n.global.locale.value,
      theme:
        typeof document !== 'undefined' && document.documentElement.classList.contains('dark')
          ? 'dark'
          : 'light',
      platform: 'mobile',
    }
    const handle = await module.mountMonitorPanel(container, env)
    if (!handle || typeof handle.unmount !== 'function') {
      throw new Error(`plugin ${appId} mountMonitorPanel returned an invalid handle`)
    }
    logger.log(`[PluginLoader] monitor panel mounted: ${appId}/${panelId}`)
    return handle
  }

  /**
   * 装载应用设置面板（宿主设置页「应用设置」模块区域消费）。
   *
   * 与监控面板不同，设置面板需要读写应用数据：调用方必须先激活应用，本方法
   * 只负责 import 模块并调用可选 `mountSettings` 导出；未导出 / 句柄非法均
   * 显性抛错，由设置页呈现装载失败，不静默空白。
   */
  async mountSettings(container: HTMLElement, appId: string): Promise<MountSettingsHandle> {
    const info = await pluginCmds.pluginGetInfo(appId)
    if (!info) throw new Error(`settings panel app not found: ${appId}`)
    const module = await loadPluginModuleScoped(appId, () =>
      this.importWithTimeout(toPluginAssetUrl(info.extensionPath, info.main)),
    )
    if (typeof module.mountSettings !== 'function') {
      throw new Error(
        `plugin ${appId} 未导出 mountSettings——` +
          `manifest contributes.settingsPanel 有声明但实现缺失`,
      )
    }
    const env: MountSettingsEnv = {
      appId,
      appInvoke: async (command, ...args) =>
        pluginCmds.pluginInvoke(appId, command, args[0] ?? null, await ensureChannelToken(appId)),
      appStorageGet: async (key) =>
        pluginCmds.pluginStorageGet(appId, key, await ensureChannelToken(appId)),
      appStorageSet: async (key, value) =>
        pluginCmds.pluginStorageSet(appId, key, value, await ensureChannelToken(appId)),
      appStorageDelete: async (key) =>
        pluginCmds.pluginStorageDelete(appId, key, await ensureChannelToken(appId)),
      locale: i18n.global.locale.value,
      theme:
        typeof document !== 'undefined' && document.documentElement.classList.contains('dark')
          ? 'dark'
          : 'light',
      platform: 'mobile',
    }
    const handle = await module.mountSettings(container, env)
    if (!handle || typeof handle.unmount !== 'function') {
      throw new Error(`plugin ${appId} mountSettings returned an invalid handle`)
    }
    logger.log(`[PluginLoader] settings panel mounted: ${appId}`)
    return handle
  }

  /**
   * 装载应用全局悬浮球（壳级浮层区消费）。
   *
   * 调用方必须先激活应用；本方法只负责 import 模块并调用可选 `mountOverlay`
   * 导出，未导出 / 句柄非法均显性抛错，由浮层状态机呈现失败原因。
   */
  async mountOverlay(
    container: HTMLElement,
    appId: string,
    overlay: MountOverlayEnv['overlay'],
  ): Promise<MountOverlayHandle> {
    const info = await pluginCmds.pluginGetInfo(appId)
    if (!info) throw new Error(`overlay app not found: ${appId}`)
    const module = await loadPluginModuleScoped(appId, () =>
      this.importWithTimeout(toPluginAssetUrl(info.extensionPath, info.main)),
    )
    if (typeof module.mountOverlay !== 'function') {
      throw new Error(
        `plugin ${appId} 未导出 mountOverlay——` +
          `manifest contributes.globalOverlay 有声明但实现缺失`,
      )
    }
    const env: MountOverlayEnv = {
      appId,
      mountContract: MOBILE_MOUNT_CONTRACT,
      overlay,
      appInvoke: async (command, ...args) =>
        pluginCmds.pluginInvoke(appId, command, args[0] ?? null, await ensureChannelToken(appId)),
      appStorageGet: async (key) =>
        pluginCmds.pluginStorageGet(appId, key, await ensureChannelToken(appId)),
      appStorageSet: async (key, value) =>
        pluginCmds.pluginStorageSet(appId, key, value, await ensureChannelToken(appId)),
      appStorageDelete: async (key) =>
        pluginCmds.pluginStorageDelete(appId, key, await ensureChannelToken(appId)),
      locale: i18n.global.locale.value,
      theme:
        typeof document !== 'undefined' && document.documentElement.classList.contains('dark')
          ? 'dark'
          : 'light',
      platform: 'mobile',
    }
    const handle = await module.mountOverlay(container, env)
    if (!handle || typeof handle.unmount !== 'function') {
      throw new Error(`plugin ${appId} mountOverlay returned an invalid handle`)
    }
    logger.log(`[PluginLoader] overlay mounted: ${appId}`)
    return handle
  }

  /** 获取已激活插件 */
  getActivePlugin(pluginId: string): ActivePlugin | undefined {
    return this.plugins.get(pluginId)
  }

  /**
   * 加载前端模块（内部方法）
   *
   * 并发去重：启动扫描（loadManifests）与用户激活（activate）各有多次 await，
   * `plugins.has` 检查到 `plugins.set` 之间存在窗口。同一插件并发进入时合并为
   * 一次装载，否则会创建两个 PluginContext（registerSurface / 事件监听 /
   * disposable 双份），Map 只留后一份且 deactivate 只清一份。
   */
  private loadFrontend(manifest: PluginInfo): Promise<void> {
    if (this.plugins.has(manifest.id)) return Promise.resolve()

    const pending = this.frontendLoads.get(manifest.id)
    if (pending) {
      // 并发合并：后到者等待同一次装载（以第一到者的 manifest 快照为准）
      return pending
    }

    const task = this.doLoadFrontend(manifest)
    this.frontendLoads.set(manifest.id, task)
    const cleanup = () => {
      if (this.frontendLoads.get(manifest.id) === task) {
        this.frontendLoads.delete(manifest.id)
      }
    }
    void task.then(cleanup, cleanup)
    return task
  }

  private async doLoadFrontend(manifest: PluginInfo): Promise<void> {
    try {
      // 经 Tauri asset protocol 从插件目录直读前端模块
      // Android 上自动变为 http://tauri.localhost/，与桌面端 convertFileSrc 方案一致
      //
      // 装载走运行期作用域的「装载窗口」：窗口内插件顶层 defineStore 绑定到本插件，
      // 之后每次 useStore 解析本插件当前运行期的 Pinia（停止即作废，见 app-run-scope.ts）。
      // 窗口是全局标记，内部已串行化——并发装载不会让两个插件的 store 串绑
      const module = await loadPluginModuleScoped(manifest.id, () =>
        this.importWithTimeout(toPluginAssetUrl(manifest.extensionPath, manifest.main)),
      )

      const context = createPluginContext(manifest, {
        mountMonitorPanel: (container, appId, panelId) =>
          this.mountMonitorPanel(container, appId, panelId),
      })
      // 关键：先注册 context 再激活 —— activate 内 registerSurface / registerSlot 等会立即
      // 更新壳注册表的响应式状态，宿主可能随之渲染插件组件，必须保证
      // PluginViewHost provide 能取到 context，否则插件组件 inject 得到 undefined 崩溃
      getPluginRegistry().setContext(manifest.id, context)
      await this.activateWithTimeout(module, context)

      this.plugins.set(manifest.id, { manifest, module, context })
      logger.log(`[PluginLoader] Plugin frontend loaded: ${manifest.id}`)
    } catch (e: any) {
      logger.error(`[PluginLoader] Failed to load frontend for ${manifest.id}:`, e)
      // 激活失败：摘除激活期间可能残留的注册（含动态路由），避免半激活状态
      getPluginRegistry().clearPlugin(manifest.id)
      // 装载失败可能已建过运行期作用域（模块求值到一半抛错）：一并作废，不留半截状态
      disposeAppRunScope(manifest.id)
      // 对称拆解后端：plugin_activate 可能已成功（WASM 实例存活，状态
      // Activated/Degraded），必须先于 markError 停用——后端 deactivate 仅对
      // Activated/Degraded 生效，markError 置 Error 后实例将无法再拆解。
      // 保证「前端注册表为空 ⇔ 后端非存活」，重启用从干净状态重启（不命中幂等早退）
      try {
        await pluginCmds.pluginDeactivate(manifest.id)
      } catch (deactivateErr) {
        logger.error(`[PluginLoader] Error tearing down backend for ${manifest.id}:`, deactivateErr)
      }
      await pluginCmds.pluginMarkError(
        manifest.id,
        e.message || 'Frontend load failed',
        await ensureHostCredential(),
      )
    }
  }

  /** 带超时的动态导入 */
  private async importWithTimeout(url: string): Promise<PluginModule> {
    let timer: ReturnType<typeof setTimeout>
    const timeout = new Promise<never>((_, reject) => {
      timer = setTimeout(() => reject(new Error(`Import timeout: ${url}`)), IMPORT_TIMEOUT)
    })
    try {
      return await Promise.race([
        import(/* @vite-ignore */ url),
        timeout,
      ])
    } finally {
      clearTimeout(timer!)
    }
  }

  /** 带超时的 activate 调用 */
  private async activateWithTimeout(
    module: PluginModule,
    context: PluginContext,
  ): Promise<void> {
    let timer: ReturnType<typeof setTimeout>
    const timeout = new Promise<never>((_, reject) => {
      timer = setTimeout(() => reject(new Error('Activate timeout')), IMPORT_TIMEOUT)
    })
    try {
      await Promise.race([module.activate(context), timeout])
    } finally {
      clearTimeout(timer!)
    }
  }
}

/** 全局单例 */
export const pluginLoader = new PluginLoaderClass()
