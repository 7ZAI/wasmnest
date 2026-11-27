<template>
  <!-- 应用设置模块区域：每个声明了 contributes.settingsPanel 的应用一张卡。
       壳只提供卡片、悬浮开关与面板装载点；供应商等业务设置由应用面板自绘。 -->
  <ShellCard
    v-for="entry in panels"
    :key="entry.appId"
    :title="entry.declaration.title || entry.appName"
    :icon="entry.icon || 'gear'"
  >
    <p v-if="entry.declaration.description" class="note">
      {{ entry.declaration.description }}
    </p>

    <!-- 全局悬浮：通用机制行（应用声明 globalOverlay 时显示），与导航卡同构 -->
    <div
      v-if="entry.hasOverlay && isOverlayOwner(entry.appId)"
      class="row-sw"
      data-testid="settings-app-overlay-row"
    >
      <div class="lb">
        <b>{{ t('shell.settings.appPanels.overlay.label') }}</b>
        <span class="app-panels__hint">{{ overlayStatusText }}</span>
      </div>
      <div class="app-panels__actions">
        <button
          v-if="phase === 'failed' || phase === 'blocked'"
          type="button"
          class="shell-mini"
          data-testid="settings-app-overlay-retry"
          @click="retry()"
        >
          {{ t('shell.settings.appPanels.overlay.retry') }}
        </button>
        <button
          type="button"
          class="shell-mini"
          :disabled="!enabled"
          data-testid="settings-app-overlay-reset"
          @click="resetPosition()"
        >
          {{ t('shell.settings.appPanels.overlay.reset') }}
        </button>
        <label class="shell-sw">
          <input
            type="checkbox"
            role="switch"
            :checked="enabled"
            :aria-checked="enabled"
            :aria-label="t('shell.settings.appPanels.overlay.label')"
            data-testid="settings-app-overlay-toggle"
            @change="setEnabled(($event.target as HTMLInputElement).checked)"
          />
          <span class="track"></span><span class="knob"></span>
        </label>
      </div>
    </div>

    <AppSettingsPanelHost :app-id="entry.appId" />
  </ShellCard>

</template>

<script setup lang="ts">
/**
 * 设置页 — 应用设置模块区域
 *
 * 数据源 = 各应用 manifest `contributes.settingsPanel`（经 manifestFacets 读产物
 * 原文，避开能力仓 contributes 结构丢弃未知字段）。面板本体由应用包导出
 * `mountSettings`，壳不重复实现供应商 / 模型等产品设置。
 *
 * 全局悬浮开关是通用机制行：只对声明 `contributes.globalOverlay` 的应用显示，
 * 开关与位置写壳偏好（useShellSettings），装载与状态由 ShellOverlayHost 承担。
 */
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { useAppSettingsPanels } from '../composables/useAppSettingsPanels'
import { useShellOverlays } from '../composables/useShellOverlays'
import ShellCard from '../components/ShellCard.vue'
import AppSettingsPanelHost from './AppSettingsPanelHost.vue'

const { t } = useI18n()
const { entries: panels } = useAppSettingsPanels()
const {
  activeEntry,
  enabled,
  phase,
  reason,
  setEnabled,
  resetPosition,
  retry,
} = useShellOverlays()

function isOverlayOwner(appId: string): boolean {
  return activeEntry.value?.appId === appId
}

/** 浮层状态文案：ready / loading / blocked / failed / disabled */
const overlayStatusText = computed(() => {
  switch (phase.value) {
    case 'ready':
      return t('shell.settings.appPanels.overlay.ready')
    case 'loading':
      return t('shell.settings.appPanels.overlay.loading')
    case 'blocked':
      return reason.value === 'approval'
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
</script>

<style scoped>
.app-panels__hint {
  display: block;
  margin-top: 2px;
  font-size: calc(11.5px * var(--ui-scale));
  color: var(--text-tertiary);
}
.app-panels__actions {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-shrink: 0;
}
</style>