<template>
  <!-- 壳级浮层宿主：全屏安全区，默认不接收指针事件；应用在自己的根容器里把
       浮球 / 小窗设为 pointer-events:auto。层级固定在多任务与宿主弹层之下。 -->
  <div ref="rootEl" class="shell-overlay-host" data-testid="shell-overlay-host"></div>
</template>

<script setup lang="ts">
/**
 * ShellOverlayHost — 全局浮层装载点（挂在 ShellHost，任意壳面常驻）
 *
 * 职责只有「机制」：读取 manifest 声明与壳偏好，确保应用激活、取通道令牌、
 * 动态装载应用包的 mountOverlay，并在开关 / 路由 / 主题变化时驱动句柄。
 * 浮层外观、开合、问答内容全部由应用决定。
 */
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { logger } from '@/utils/frontendLogger'
import {
  appInvoke,
  appStorageDelete,
  appStorageGet,
  appStorageSet,
  ensureChannelToken,
} from '@/utils/appCommands'
import { useSettingsStore } from '@/stores/settings'
import { MOUNT_CONTRACT, mountOverlayBundle, type MountOverlayHandle } from '../mount/useAppMount'
import { pluginIdOfAppRoute, useShellApps } from '../composables/useShellApps'
import { useShellOverlays } from '../composables/useShellOverlays'
import { useShellState } from '../composables/useShellState'

const rootEl = ref<HTMLElement | null>(null)
const overlays = useShellOverlays()
const appsStore = useShellApps()
const shellState = useShellState()
const settingsStore = useSettingsStore()
const route = useRoute()

let hostEl: HTMLElement | null = null
let handle: MountOverlayHandle | null = null
/** 装载序号：开关 / 声明变化时旧装载的异步结果必须作废，不覆盖新实例 */
let generation = 0
let disposed = false

function cleanupDom(): void {
  if (hostEl) {
    hostEl.remove()
    hostEl = null
  }
}

async function unloadCurrent(): Promise<void> {
  const current = handle
  handle = null
  cleanupDom()
  if (!current) return
  try {
    await current.unmount()
  } catch (e) {
    logger.warn('[ShellOverlay] unmount failed', e)
  }
}

async function unload(): Promise<void> {
  generation += 1
  await unloadCurrent()
}

/**
 * 确保应用已激活。
 *
 * 与 loadAppModule 的 ADR 0058 约束一致：应用未运行时不 import 整包。待审批 /
 * 启动失败落 Blocked，原因给设置卡展示；壳不替用户批准权限。
 */
async function ensureRunning(appId: string, seq: number): Promise<boolean> {
  const app = appsStore.appOf(appId)
  const block = (reason: string): false => {
    if (seq === generation && !disposed) overlays.setPhase('blocked', reason)
    return false
  }
  if (!app) return block('app-missing')
  if (app.state === 'running' || app.state === 'degraded') return true
  if (app.state === 'approval') return block('approval')
  if (app.state === 'error') return block('app-error')
  const ok = await appsStore.activate(appId)
  if (!ok) return block(appsStore.lastError.value ?? 'activate-failed')
  return true
}

function isOwnedByApp(appId: string): boolean {
  return pluginIdOfAppRoute(route.path) === appId
}

/** 当前路由属主 = 浮层应用时暂停浮层（整页接管，不出现双浮球） */
function applyActive(): void {
  const entry = overlays.activeEntry.value
  if (!entry) return
  const suspended = isOwnedByApp(entry.appId)
  overlays.setSuspended(suspended)
  try {
    handle?.setActive?.(!suspended)
  } catch (e) {
    logger.warn('[ShellOverlay] setActive failed', e)
  }
}

async function load(): Promise<void> {
  const seq = generation + 1
  const entry = overlays.activeEntry.value
  if (!entry) {
    await unload()
    if (seq === generation && !disposed) overlays.setPhase('idle')
    return
  }
  if (!overlays.enabled.value) {
    await unload()
    if (seq === generation && !disposed) overlays.setPhase('disabled')
    return
  }
  if (!rootEl.value) return

  await unload()
  if (seq !== generation || disposed) return
  overlays.setPhase('loading')
  try {
    if (!(await ensureRunning(entry.appId, seq))) return
    if (seq !== generation || disposed) return
    // 令牌只确保可取（不换发），避免作废整页实例正在用的同一张令牌
    await ensureChannelToken(entry.appId)
    if (seq !== generation || disposed) return

    hostEl = document.createElement('div')
    hostEl.className = 'shell-overlay-host__instance'
    rootEl.value.appendChild(hostEl)

    const instance = await mountOverlayBundle(hostEl, {
      appId: entry.appId,
      mountContract: MOUNT_CONTRACT,
      overlay: {
        api: '1',
        position: overlays.position.value,
        ballSize: entry.declaration.ballSize ?? 52,
        onPositionChange: (position) => overlays.setPosition(position),
        openFullView: () => {
          void shellState.openApp(entry.appId)
        },
      },
      appInvoke: <T = unknown>(command: string, ...args: unknown[]) =>
        appInvoke<T>(entry.appId, command, ...args),
      appStorageGet: <T = unknown>(key: string) => appStorageGet<T>(entry.appId, key),
      appStorageSet: (key, value) => appStorageSet(entry.appId, key, value),
      appStorageDelete: (key) => appStorageDelete(entry.appId, key),
      locale: settingsStore.settings.ui.language ?? 'zh-CN',
      theme: settingsStore.settings.ui.theme,
      platform: 'desktop',
    })
    if (seq !== generation || disposed) {
      await instance.unmount()
      return
    }
    handle = instance
    overlays.setPhase('ready')
    // 主题 / 语言快照补齐（装载期间用户可能已切换）
    instance.setTheme?.(settingsStore.settings.ui.theme)
    instance.setLocale?.(settingsStore.settings.ui.language ?? 'zh-CN')
    applyActive()
    logger.log(`[ShellOverlay] ready: ${entry.appId}`)
  } catch (e) {
    if (seq !== generation || disposed) return
    logger.error(`[ShellOverlay] mount failed: ${entry.appId}`, e)
    await unloadCurrent()
    if (seq === generation && !disposed) overlays.setPhase('failed', e instanceof Error ? e.message : String(e))
  }
}

watch(
  () => [overlays.activeEntry.value?.prefKey, overlays.enabled.value, overlays.reloadToken.value] as const,
  () => void load(),
  { immediate: true },
)

watch(
  () => route.path,
  () => applyActive(),
)

watch(
  () => settingsStore.settings.ui.theme,
  (theme) => handle?.setTheme?.(theme),
)
watch(
  () => settingsStore.settings.ui.language,
  (locale) => handle?.setLocale?.(locale ?? 'zh-CN'),
)
watch(
  () => overlays.position.value,
  (position) => {
    try {
      handle?.setPosition?.(position)
    } catch (e) {
      logger.warn('[ShellOverlay] setPosition failed', e)
    }
  },
)

onMounted(() => {
  disposed = false
  void load()
})

onBeforeUnmount(() => {
  disposed = true
  void unload()
})
</script>

<style scoped>
.shell-overlay-host {
  position: fixed;
  inset: 0;
  z-index: var(--shell-overlay-z, 40);
  pointer-events: none;
}
.shell-overlay-host__instance {
  position: absolute;
  inset: 0;
  pointer-events: none;
}
</style>