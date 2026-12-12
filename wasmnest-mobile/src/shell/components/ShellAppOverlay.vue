<template>
  <!-- 壳级应用悬浮球宿主：全屏安全区，默认不接收指针事件；
       应用在自己的根容器里把浮球设为 pointer-events:auto。 -->
  <div ref="rootEl" class="shell-app-overlay" data-testid="shell-app-overlay"></div>
</template>

<script setup lang="ts">
/**
 * ShellAppOverlay — 移动端全局悬浮球装载点（挂在 App 根，任意页面常驻）
 *
 * 职责只有「机制」：读取 manifest 声明与壳偏好，确保应用激活、取通道令牌、
 * 动态装载应用包的 mountOverlay，并在开关 / 路由 / 语言变化时驱动句柄。
 * 浮球外观、点击行为全部由应用决定。
 */
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { logger } from '@/utils/frontendLogger'
import { SHELL_ROUTE_NAME } from '@/router/routeNames'
import { pluginLoader } from '@/plugin/loader'
import { useShellApps } from '../composables/useShellApps'
import { useShellNavigation } from '../composables/useShellNavigation'
import { useAppOverlays } from '../composables/useAppOverlays'
import { openShellApp } from '../composables/useShellOpen'
import type { MountOverlayHandle } from '@binblink/wasmnest-plugin-sdk-mobile'

const rootEl = ref<HTMLElement | null>(null)
const overlays = useAppOverlays()
const appsStore = useShellApps()
const nav = useShellNavigation()
const router = useRouter()
const { locale } = useI18n()

let hostEl: HTMLElement | null = null
let handle: MountOverlayHandle | null = null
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
    logger.warn('[ShellAppOverlay] unmount failed', e)
  }
}

async function unload(): Promise<void> {
  generation += 1
  await unloadCurrent()
}

async function ensureRunning(appId: string, seq: number): Promise<boolean> {
  const app = appsStore.getApp(appId)
  const block = (nextReason: string): false => {
    if (seq === generation && !disposed) overlays.setPhase('blocked', nextReason)
    return false
  }
  if (!app) return block('app-missing')
  if (app.state === 'running') return true
  if (app.state === 'approval') return block('approval')
  if (app.state === 'error') return block('app-error')
  if (app.state === 'disabled') return block('disabled')
  const ok = await appsStore.launch(appId)
  if (!ok) return block(appsStore.lastError.value ?? 'activate-failed')
  return true
}

/** 浮球在壳外整页路由也常驻：先回壳入口，再由壳统一启动并打开运行面 */
async function openAppFromOverlay(appId: string): Promise<void> {
  if (router.currentRoute.value.name !== SHELL_ROUTE_NAME) {
    await router.push({ name: SHELL_ROUTE_NAME })
  }
  await openShellApp(appId)
}

function isAppForeground(appId: string): boolean {
  const current = nav.current.value
  return current.id === 'app-run' && current.params.appId === appId
}

function applyActive(): void {
  const entry = overlays.activeEntry.value
  if (!entry) return
  const active = !isAppForeground(entry.appId)
  overlays.setSuspended(!active)
  try {
    handle?.setActive?.(active)
  } catch (e) {
    logger.warn('[ShellAppOverlay] setActive failed', e)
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

    hostEl = document.createElement('div')
    hostEl.className = 'shell-app-overlay__instance'
    rootEl.value.appendChild(hostEl)

    const instance = await pluginLoader.mountOverlay(hostEl, entry.appId, {
      api: '1',
      position: overlays.position.value,
      ballSize: entry.declaration.ballSize ?? 52,
      onPositionChange: (position) => overlays.setPosition(position),
      openFullView: () => {
        void openAppFromOverlay(entry.appId)
      },
    })
    if (seq !== generation || disposed) {
      await instance.unmount()
      return
    }
    handle = instance
    overlays.setPhase('ready')
    instance.setTheme?.(
      typeof document !== 'undefined' && document.documentElement.classList.contains('dark')
        ? 'dark'
        : 'light',
    )
    instance.setLocale?.(locale.value)
    applyActive()
    logger.log(`[ShellAppOverlay] ready: ${entry.appId}`)
  } catch (e) {
    if (seq !== generation || disposed) return
    logger.error(`[ShellAppOverlay] mount failed: ${entry.appId}`, e)
    await unloadCurrent()
    if (seq === generation && !disposed) {
      overlays.setPhase('failed', e instanceof Error ? e.message : String(e))
    }
  }
}

const overlayLoadKey = computed(() => {
  const entry = overlays.activeEntry.value
  return `${entry?.prefKey ?? ''}|${overlays.enabled.value ? '1' : '0'}|${overlays.reloadToken.value}`
})

const overlayAppState = computed(() => {
  const entry = overlays.activeEntry.value
  if (!entry) return null
  return appsStore.getApp(entry.appId)?.state ?? 'missing'
})

watch(overlayLoadKey, () => void load(), { immediate: true })

watch(overlayAppState, (state, previous) => {
  if (state === null || previous === null || previous === undefined) return
  if (state === 'running') {
    if (!handle && overlays.enabled.value && overlays.phase.value !== 'loading') void load()
    return
  }
  void unload()
  overlays.setPhase('idle')
})

watch(
  () => nav.current.value,
  () => applyActive(),
  { deep: true },
)

watch(
  () => locale.value,
  (next) => handle?.setLocale?.(next),
)

watch(
  () => overlays.position.value,
  (next) => handle?.setPosition?.(next),
  { deep: true },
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
.shell-app-overlay {
  position: fixed;
  inset: 0;
  z-index: var(--z-float);
  pointer-events: none;
}

.shell-app-overlay__instance {
  position: absolute;
  inset: 0;
  pointer-events: none;
}

/* 指针事件由应用根节点自行声明（浮球按钮 / 展开面板按需
   pointer-events:auto）：外壳不替应用放行整棵后代树，避免应用根是全屏
   透明层时把整屏触摸吞掉。 */
</style>
