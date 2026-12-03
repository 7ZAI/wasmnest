<template>
  <div class="app-settings-panel" data-testid="app-settings-panel" :data-app-id="appId">
    <p v-if="phase === 'loading'" class="shell-type-caption text-[var(--mobile-text-secondary)]">
      {{ t('shell.settings.appPanels.loading') }}
    </p>
    <p v-else-if="phase === 'blocked'" class="shell-type-caption text-[var(--mobile-warning)]">
      {{ blockedText }}
    </p>
    <p v-else-if="phase === 'failed'" class="shell-type-caption text-[var(--mobile-danger-color)]">
      {{ t('shell.settings.appPanels.failed') }}
    </p>
    <div v-show="phase === 'ready'" ref="rootEl" class="app-settings-panel__mount"></div>
  </div>
</template>

<script setup lang="ts">
/**
 * 单个应用的设置面板装载宿主
 *
 * 壳只提供挂载点与装载环境；应用包必须导出 `mountSettings`。装载前先确保
 * 应用已激活（面板命令与主界面同一权限），未导出 / 装载失败显性呈现。
 */
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { logger } from '@/utils/frontendLogger'
import { pluginLoader } from '@/plugin/loader'
import { useShellApps } from '../composables/useShellApps'
import type { MountSettingsHandle } from '@binblink/wasmnest-plugin-sdk-mobile'

const props = defineProps<{ appId: string }>()

const { t } = useI18n()
const appsStore = useShellApps()

const rootEl = ref<HTMLElement | null>(null)
const phase = ref<'loading' | 'ready' | 'blocked' | 'failed'>('loading')
const blockedReason = ref<string | null>(null)
let handle: MountSettingsHandle | null = null
let disposed = false
let generation = 0

const blockedText = computed(() => {
  if (blockedReason.value === 'approval') return t('shell.settings.appPanels.blockedApproval')
  if (blockedReason.value === 'app-error') return t('shell.settings.appPanels.blockedError')
  return t('shell.settings.appPanels.blocked')
})

async function unload(): Promise<void> {
  generation += 1
  const current = handle
  handle = null
  if (!current) return
  try {
    await current.unmount()
  } catch (e) {
    logger.warn('[ShellSettings] unmount app settings failed', e)
  }
}

function block(reason: string): void {
  blockedReason.value = reason
  phase.value = 'blocked'
}

async function mount(): Promise<void> {
  const seq = generation + 1
  await unload()
  if (seq !== generation || disposed) return
  phase.value = 'loading'
  blockedReason.value = null
  try {
    const app = appsStore.getApp(props.appId)
    if (!app) {
      if (seq === generation && !disposed) block('app-missing')
      return
    }
    if (app.state === 'approval') {
      if (seq === generation && !disposed) block('approval')
      return
    }
    if (app.state === 'error') {
      if (seq === generation && !disposed) block('app-error')
      return
    }
    if (app.state !== 'running') {
      const ok = await appsStore.launch(props.appId)
      if (!ok) {
        if (seq === generation && !disposed) block(appsStore.lastError.value ?? 'activate-failed')
        return
      }
    }
    if (seq !== generation || disposed || !rootEl.value) return
    // 挂载容器由 v-show 控制显隐（loading / failed 时 display:none）。若在隐藏
    // 容器里 createApp().mount()，Android WebView 会保留隐藏期的合成层，显示后
    // 出现文字重复绘制、控件错位（真机/模拟器均复现）。先临时让容器可见再挂载；
    // phase 保持 loading（装载文案在场），成功后由 v-show 切 ready，失败切 failed。
    rootEl.value.style.display = 'block'
    await nextTick()
    if (seq !== generation || disposed || !rootEl.value) return
    const instance = await pluginLoader.mountSettings(rootEl.value, props.appId)
    if (seq !== generation || disposed) {
      await instance.unmount()
      return
    }
    handle = instance
    phase.value = 'ready'
  } catch (e) {
    if (seq !== generation || disposed) return
    logger.error(`[ShellSettings] mount app settings failed: ${props.appId}`, e)
    phase.value = 'failed'
  }
}

onMounted(() => {
  void mount()
})

watch(
  () => props.appId,
  () => void mount(),
)

// 直达路由时应用清单可能晚于组件挂载；清单到达后重试一次「应用不存在」阻断
watch(
  () => appsStore.apps.value.length,
  () => {
    if (phase.value === 'blocked' && blockedReason.value === 'app-missing') {
      void mount()
    }
  },
)

onBeforeUnmount(() => {
  disposed = true
  void unload()
})
</script>

<style scoped>
.app-settings-panel {
  min-height: 60px;
}

.app-settings-panel__mount {
  display: block;
}
</style>
