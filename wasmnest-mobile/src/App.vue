<template>
  <!-- mobile-app / mobile-ui：这两个类是既有 CSS 的祖先选择器口径（流式排版、按类命中的移动端规则）。
       旧宿主 MobileLayout 退役时它一度只在壳内（ShellView）挂着，导致旧路由（设置二级页 / 文件浏览器）
       拿不到那套排版——现在回到全局容器上，与旧布局同口径。 -->
  <div :class="['mobile-app mobile-ui', themeClasses.container]">
    <!-- 启动画面：与桌面端同一个 SplashLoading（真源线框绘画动画）。
         仅前端展示——Android 原生开屏动画与配置不在此处适配。 -->
    <SplashLoading :visible="showSplash" />

    <!-- 路由出口：旧宿主布局（MobileLayout + MobileNav）随阶段 B 退役，
         壳自行承担布局框与安全区（见 src/shell/views/ShellView.vue） -->
    <router-view />

    <!-- 悬浮导航（回主屏 / 多任务）：挂在应用根而非壳根——开关开启后要在任意
         页面可见，含旧设置二级页与 wasmnest 应用运行面；壳根只覆盖壳内屏。
         默认关闭，开关在「设置 → 导航」。层次固定在宿主弹层之下（见 shell.css）。 -->
    <ShellFloatingNav />

    <!-- 应用全局悬浮球（应用声明 contributes.globalOverlay 时装载）：同样挂在
         应用根，任意页面常驻；外观与点击行为由应用包导出的 mountOverlay 决定。 -->
    <ShellAppOverlay />

    <!-- Global Toast Container（vue-sonner，richColors 区分等级） -->
    <Toaster
      :theme="toasterTheme"
      position="top-center"
      rich-colors
      :mobile-offset="{ top: safeArea.top, bottom: safeArea.bottom }"
    />

    <!-- Plugin Dialog Host -->
    <PluginDialogHost />

    <!-- 插件全局弹窗（宿主统一渲染，文件传输等插件经 context.ui.showDialog 触发） -->
    <PluginGlobalDialog />

    <!-- 文件系统授权弹窗（插件目录授权，全局挂载） -->
    <FsAuthDialog />

    <!-- 外网访问授权弹窗（Egress L3，请求时懒触发，全局挂载） -->
    <EgressConsentDialog />
  </div>
</template>

<script setup lang="ts">
import { provide, computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { logger } from '@/utils/frontendLogger'
import { Toaster } from 'vue-sonner'
import SplashLoading from '@/shell/components/SplashLoading.vue'
import ShellFloatingNav from '@/shell/components/ShellFloatingNav.vue'
import ShellAppOverlay from '@/shell/components/ShellAppOverlay.vue'
import {
  SPLASH_BASE_FADE_MS,
  SPLASH_DRAW_TOTAL_MS,
  SPLASH_HOLD_AFTER_DRAW_MS,
} from '@/shell/components/splashTiming'
import { usePlatform } from '@/composables/usePlatform'
import { useOrientation } from '@/composables/useOrientation'
import { useEdgeToEdge } from '@/composables/useEdgeToEdge'
import PluginDialogHost from '@/plugin/components/PluginDialogHost.vue'
import PluginGlobalDialog from '@binblink/wasmnest-plugin-sdk-mobile/ui/plugin-global-dialog'
import FsAuthDialog from '@/components/FsAuthDialog.vue'
import EgressConsentDialog from '@/components/EgressConsentDialog.vue'
import { useTheme } from '@/composables/useTheme'
import { syncLinkCryptoContextToNative, initLinkCryptoPinSync } from '@/composables/useLinkEncryption'
import { useFontSize } from '@/composables/useFontSize'
import { useSettingsStore } from '@/stores/settings'
import { completeStartupTask, startupReady, bindAppsTaskToListReady } from '@/composables/useAppStartup'
import { useShellApps } from '@/shell/composables/useShellApps'
import { useStandaloneRouteBack } from '@/composables/useStandaloneRouteBack'
import { registerHostSurfaceEnv } from '@/shell/hostSurfaceEnv'
// mDNS 广播暂时禁用：移动端目前不需要被发现，避免扫描到自身
// import { useMdnsAdvertiser } from '@/composables/useMdnsAdvertiser'

const { platformInfo } = usePlatform()
const { isLandscape, orientation } = useOrientation()
const { safeArea, keyboardInfo, isReady } = useEdgeToEdge()

// 主题与字体管理
const { themeClasses, setupTheme, cleanupTheme } = useTheme()
const { setupFontSize } = useFontSize()

// Toaster 主题跟随应用设置（'system' 时由 sonner 自身监听系统偏好）
const settingsStore = useSettingsStore()
const toasterTheme = computed(() => settingsStore.settings.ui.theme as 'light' | 'dark' | 'system')

// ==================== 启动画面（与桌面端同一 SplashLoading） ====================
// 只做前端展示：Android 原生开屏动画与配置不在这里适配。收起条件 =
// 启动任务就绪且绘画动画画完（时序真源见 shell/components/splashTiming.ts）。
const showSplash = ref(true)
/** 最低展示时长 = 绘画动画总时长 + 末笔停留（画完即加载完成） */
const SPLASH_MIN_MS = SPLASH_DRAW_TOTAL_MS + SPLASH_HOLD_AFTER_DRAW_MS
/**
 * 启动任务挂起保底。正常路径仍优先由「应用清单就绪」（apps 任务，下方闸门观察
 * 壳清单非空打点）驱动收起——清单早到则画完即收；但兜底不能为等后端插件扫描
 * 把开屏拖到 8s（真机冷启动实测扫描 8~18s，用户感知为「启动越来越慢」）。
 * 到点先进入首页，壳自己的清单轮询继续补位。值 = 动画完整时长 + 1.5s 余量，
 * 与 2026-10-24 首版 SplashLoading 的节奏一致。
 */
const SPLASH_GUARD_MS = SPLASH_MIN_MS + 1500
const splashBootAt = Date.now()
let splashHideTimer: ReturnType<typeof setTimeout> | null = null
let splashGuardTimer: ReturnType<typeof setTimeout> | null = null
let launchStaticTimer: ReturnType<typeof setTimeout> | null = null
let stopSplashReadyWatch: (() => void) | null = null

function hideSplash() {
  showSplash.value = false
  stopSplashReadyWatch?.()
  stopSplashReadyWatch = null
  if (splashHideTimer) {
    clearTimeout(splashHideTimer)
    splashHideTimer = null
  }
  if (splashGuardTimer) {
    clearTimeout(splashGuardTimer)
    splashGuardTimer = null
  }
}

stopSplashReadyWatch = watch(startupReady, (ready) => {
  if (!ready) return
  stopSplashReadyWatch?.()
  stopSplashReadyWatch = null
  const remain = Math.max(0, SPLASH_MIN_MS - (Date.now() - splashBootAt))
  splashHideTimer = setTimeout(hideSplash, remain)
})
// 保底：启动任务（如 connection）挂起时不永久停留在启动面
splashGuardTimer = setTimeout(hideSplash, SPLASH_GUARD_MS)

// apps 任务闸门：壳应用清单非空（后端扫描完成、首页宫格数据就位）即打点——
// 开屏收起与应用显示的关联点。壳不感知开屏时序（L7 壳内自足锁），宿主在
// 这儿观察壳清单事实；返回的停止函数随卸载摘除。
// 视图模型只取一次：getter 每次求值都会新建 computed，取值处传已存在的视图模型。
const shellApps = useShellApps()
const stopAppsListWatch = bindAppsTaskToListReady(() => shellApps.apps.value.length)

// mDNS 广播暂时禁用
// const { startAdvertise, stopAdvertise } = useMdnsAdvertiser()

// 壳外整页路由的系统返回兜底（浏览历史回退；壳根由 ShellHost 自行兜底）
const standaloneRouteBack = useStandaloneRouteBack()

onMounted(async () => {
  // 静态首帧品牌底座与 SplashLoading 底板同色同尺寸：等底板淡入完成再移除，
  // 避免「静态底座 → 组件底板」之间出现一帧空白（SplashLoading 底板从 0 淡入）。
  const launchStatic = document.getElementById('launch-static')
  if (launchStatic) {
    launchStaticTimer = setTimeout(() => launchStatic.remove(), SPLASH_BASE_FADE_MS)
  }
  setupTheme()
  setupFontSize()
  // 开屏启动任务打点:主题/字体/安全区等 UI 子系统就绪
  completeStartupTask('ui')
  // 链路加密上下文启动同步（issue 09）：Rust 侧事件 WS 建连前需要拿到
  // 当前开关与 pin；失败静默（默认全关，不影响明文现状）
  void syncLinkCryptoContextToNative()
  // 监听认证成功时 Rust 广播的 pin（配对码/QR/reauth/生物认证统一出口）：
  // 写入 localStorage 供 HTTP/终端 WS 通道与设置页指纹展示（修复 pin 断链）
  try {
    const unlisten = await initLinkCryptoPinSync()
    unlistenQueue.push(unlisten)
  } catch (e) {
    logger.error('[App] initLinkCryptoPinSync failed:', e)
  }
  // mDNS 广播暂时禁用
  // try {
  //   const deviceName = `WasmNest-Mobile-${Math.random().toString(36).slice(2, 6)}`
  //   await startAdvertise(0, deviceName)
  // } catch (e) {
  //   logger.warn('[App] mDNS advertise failed:', e)
  // }
})

// pin 事件监听器句柄（onUnmounted 释放，避免 HMR/测试重复注册泄漏）
const unlistenQueue: Array<() => void> = []

onUnmounted(async () => {
  if (splashHideTimer) clearTimeout(splashHideTimer)
  if (splashGuardTimer) clearTimeout(splashGuardTimer)
  if (launchStaticTimer) clearTimeout(launchStaticTimer)
  stopSplashReadyWatch?.()
  stopSplashReadyWatch = null
  stopAppsListWatch()
  standaloneRouteBack.dispose()
  cleanupTheme()
  for (const unlisten of unlistenQueue.splice(0)) {
    try {
      unlisten()
    } catch (e) {
      logger.error('[App] unlisten failed:', e)
    }
  }
  // await stopAdvertise()
})

// 宿主环境注入面（单一清单）：壳内子组件走 provide，独立运行面 Vue 应用由
// surfaceRuntime 创建实例时逐应用透传（见 shell/hostSurfaceEnv.ts 头注）
const hostSurfaceEnv = {
  platformInfo,
  isLandscape,
  orientation,
  safeArea,
  keyboardInfo,
  safeAreaReady: isReady,
}
registerHostSurfaceEnv(hostSurfaceEnv)
for (const key of Object.keys(hostSurfaceEnv)) {
  provide(key, hostSurfaceEnv[key as keyof typeof hostSurfaceEnv])
}

// 宿主提供组件面（wasmnestHostComponents）已整面退役（issue #24）：FileExplorer /
// FileSidebar 五件套随唯一消费者 bedcode 迁入应用仓 fileExplorer 域，应用侧直接
// import 渲染，宿主不再 provide（详见 docs/host-exceptions.md §4.2 处置行）。
</script>
