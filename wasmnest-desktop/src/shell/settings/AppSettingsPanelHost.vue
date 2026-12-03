<template>
  <div class="app-settings-panel" data-testid="app-settings-panel" :data-app-id="appId">
    <!-- 装载中：不造一个空白卡片，明确告诉用户正在准备应用运行面 -->
    <p v-if="phase === 'loading'" class="app-settings-panel__state">
      {{ t('shell.settings.appPanels.loading') }}
    </p>
    <p v-else-if="phase === 'blocked'" class="app-settings-panel__state app-settings-panel__state--warn">
      {{ blockedText }}
    </p>
    <p v-else-if="phase === 'failed'" class="app-settings-panel__state app-settings-panel__state--err">
      {{ t('shell.settings.appPanels.failed') }}
    </p>
    <div v-show="phase === 'ready'" ref="rootEl" class="app-settings-panel__mount"></div>
  </div>
</template>

<script setup lang="ts">
/**
 * 单个应用的设置面板装载宿主
 *
 * 壳只提供卡片内的挂载点与装载环境（命令 / 存储 / 主题语言 / 浮层快照）。
 * 应用包必须导出 `mountSettings`；未导出 / 装载失败都显性呈现，不静默空白。
 */
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { logger } from '@/utils/frontendLogger'
import {
  appInvoke,
  appStorageDelete,
  appStorageGet,
  appStorageSet,
  ensureChannelToken,
} from '@/utils/appCommands'
import { useSettingsStore } from '@/stores/settings'
import { MOUNT_CONTRACT, mountAppSettings, type MountSettingsHandle } from '../mount/useAppMount'
import { useShellApps } from '../composables/useShellApps'
import { useShellOverlays } from '../composables/useShellOverlays'

const props = defineProps<{ appId: string }>()

const { t } = useI18n()
const appsStore = useShellApps()
const overlays = useShellOverlays()
const settingsStore = useSettingsStore()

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
    logger.warn('[ShellSettings] unmount failed', e)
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
    const app = appsStore.appOf(props.appId)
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
    if (app.state !== 'running' && app.state !== 'degraded') {
      const ok = await appsStore.activate(props.appId)
      if (!ok) {
        if (seq === generation && !disposed) block(appsStore.lastError.value ?? 'activate-failed')
        return
      }
    }
    if (seq !== generation || disposed) return
    await ensureChannelToken(props.appId)
    if (seq !== generation || disposed || !rootEl.value) return
    const instance = await mountAppSettings(rootEl.value, {
      appId: props.appId,
      mountContract: MOUNT_CONTRACT,
      appInvoke: <T = unknown>(command: string, ...args: unknown[]) =>
        appInvoke<T>(props.appId, command, ...args),
      appStorageGet: <T = unknown>(key: string) => appStorageGet<T>(props.appId, key),
      appStorageSet: (key, value) => appStorageSet(props.appId, key, value),
      appStorageDelete: (key) => appStorageDelete(props.appId, key),
      locale: settingsStore.settings.ui.language ?? 'zh-CN',
      theme: settingsStore.settings.ui.theme,
      platform: 'desktop',
      overlay: {
        supported: overlays.activeEntry.value?.appId === props.appId,
        enabled: overlays.enabled.value,
        reason:
          overlays.phase.value === 'failed'
            ? 'load-failed'
            : overlays.enabled.value
              ? undefined
              : 'disabled',
      },
    })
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

watch(
  () => appsStore.appOf(props.appId)?.state,
  (state) => {
    if (state === 'running' || state === 'degraded') {
      void mount()
      return
    }
    void unload()
    if (disposed) return
    block(state === 'error' ? 'app-error' : state === 'approval' ? 'approval' : 'app-stopped')
  },
)

watch(
  () => settingsStore.settings.ui.theme,
  (theme) => handle?.setTheme?.(theme),
)
watch(
  () => settingsStore.settings.ui.language,
  (locale) => handle?.setLocale?.(locale ?? 'zh-CN'),
)

onMounted(() => {
  disposed = false
  void mount()
})

onBeforeUnmount(() => {
  disposed = true
  void unload()
})
</script>

<style scoped>
.app-settings-panel {
  min-height: 48px;
}
.app-settings-panel__mount {
  min-height: 40px;
}
.app-settings-panel__state {
  margin: 4px 0;
  font-size: calc(12px * var(--ui-scale));
  color: var(--text-tertiary);
}
.app-settings-panel__state--warn {
  color: var(--warning-text, var(--text-primary));
}
.app-settings-panel__state--err {
  color: var(--danger-text, var(--text-primary));
}
</style>