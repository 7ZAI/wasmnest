<template>
  <SettingsSubPage :title="title">
    <div class="px-4 py-4 space-y-5">
      <!-- 全局悬浮球：壳级通用机制行（应用声明 globalOverlay 且为本期实际装载者时显示） -->
      <section v-if="overlayEntry && isOverlayOwner" class="space-y-2">
        <h2 class="settings-section-title">
          {{ t('shell.settings.appPanels.overlay.label') }}
        </h2>
        <div class="settings-group">
          <div class="settings-row">
            <span class="settings-label settings-row-label">{{ overlayStatusText }}</span>
            <div class="flex items-center gap-2">
              <button
                type="button"
                class="rounded-[8px] border border-[var(--mobile-border)] px-3 py-1.5 text-[var(--font-size-sm)] text-[var(--mobile-text-secondary)] min-h-[var(--mobile-touch-target-min)] transition-colors duration-200 active:bg-[var(--mobile-accent-muted)] disabled:opacity-40"
                :disabled="!overlayEnabled"
                data-testid="settings-app-overlay-reset"
                @click="resetPosition"
              >
                {{ t('shell.settings.appPanels.overlay.reset') }}
              </button>
              <Toggle
                :model-value="overlayEnabled"
                :aria-label="t('shell.settings.appPanels.overlay.label')"
                data-testid="settings-app-overlay-toggle"
                @update:model-value="setEnabled"
              />
            </div>
          </div>
          <p class="px-3 pb-3 text-[var(--font-size-sm)] text-[var(--mobile-text-secondary)]">
            {{ t('shell.settings.appPanels.overlay.hint') }}
          </p>
        </div>
      </section>

      <AppSettingsPanelHost :app-id="appId" />
    </div>
  </SettingsSubPage>
</template>

<script setup lang="ts">
import { computed, onUnmounted } from 'vue'
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import SettingsSubPage from '@/components/SettingsSubPage.vue'
import AppSettingsPanelHost from '@/shell/components/AppSettingsPanelHost.vue'
import Toggle from '@/shell/components/ui/Toggle.vue'
import { useShellApps } from '@/shell/composables/useShellApps'
import { useAppOverlays } from '@/shell/composables/useAppOverlays'
import { createPluginAppSource } from '@/shell/adapters/pluginAppSource'
import { getShellRegistry } from '@/shell/registry'
import type { Disposable } from '@/shell/types'

const route = useRoute()
const { t } = useI18n()
const { getApp } = useShellApps()
const overlays = useAppOverlays()

// 设置二级页是独立路由：ShellView 已卸载并注销数据源，而面板装载需要先激活
// 应用（未运行时走 launch → 预授权 + activate）。这里按壳同一模式临时注册
// 数据源，页面离开即注销；重复注册同一 id 由壳约定为「后注册者生效」。
const registry = getShellRegistry()
const sourceDisposable: Disposable = registry.registerSource(createPluginAppSource())
onUnmounted(() => sourceDisposable.dispose())

const appId = computed(() => String(route.params.appId ?? ''))
const title = computed(() => getApp(appId.value)?.name || t('shell.settings.appPanels.title'))

const overlayEntry = computed(
  () => overlays.entries.value.find((entry) => entry.appId === appId.value) ?? null,
)
/**
 * 本期只装载 order 最小的浮球声明；非属主的应用即使声明了浮层也看不到
 * 装载状态，开关 / 位置操作会落到属主条目。设置行只在属主应用页显示，
 * 与桌面端「应用设置」的归属守卫同口径。
 */
const isOverlayOwner = computed(() => overlays.activeEntry.value?.appId === appId.value)
const overlayEnabled = computed(() =>
  overlayEntry.value ? overlays.isEnabledFor(overlayEntry.value.prefKey) : false,
)

const overlayStatusText = computed(() => {
  switch (overlays.phase.value) {
    case 'ready':
      return t('shell.settings.appPanels.overlay.ready')
    case 'loading':
      return t('shell.settings.appPanels.overlay.loading')
    case 'blocked':
      return overlays.reason.value === 'approval'
        ? t('shell.settings.appPanels.overlay.blockedApproval')
        : t('shell.settings.appPanels.overlay.blocked')
    case 'failed':
      return t('shell.settings.appPanels.overlay.failed')
    case 'disabled':
      return t('shell.settings.appPanels.overlay.disabled')
    default:
      return t('shell.settings.appPanels.overlay.idle')
  }
})

function setEnabled(value: boolean): void {
  const entry = overlayEntry.value
  if (entry) overlays.setEnabledFor(entry.prefKey, value)
}

function resetPosition(): void {
  overlays.resetPosition()
}
</script>
