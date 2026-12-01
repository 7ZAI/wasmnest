<template>
  <!-- 应用设置二级页（/sys/settings/app-<appId>）：与「外观」「快捷键」同构。
       首设置页只留入口卡；全局悬浮开关（壳级通用机制）与应用自绘面板都在本页。 -->
  <ShellCard v-if="!ready" :title="t('shell.settings.appPanels.title')" icon="gear">
    <p class="note">{{ t('shell.settings.appPanels.loading') }}</p>
  </ShellCard>

  <ShellCard v-else-if="!entry" :title="t('shell.settings.appPanels.title')" icon="gear">
    <p class="note">{{ t('shell.settings.appPanels.missing') }}</p>
  </ShellCard>

  <template v-else>
    <!-- 全局悬浮：通用机制行（应用声明 globalOverlay 时显示），与导航卡同构 -->
    <ShellCard
      v-if="entry.hasOverlay && isOverlayOwner(entry.appId)"
      :title="t('shell.settings.appPanels.overlay.label')"
      icon="layers"
    >
      <div class="row-sw" data-testid="settings-app-overlay-row">
        <div class="lb">
          <span class="sys-app-settings__hint">{{ overlayStatusText }}</span>
        </div>
        <div class="sys-app-settings__actions">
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
    </ShellCard>

    <!-- 应用自绘面板：供应商 / 模型 / 对话等业务设置，壳只提供装载环境 -->
    <ShellCard :title="t('shell.settings.appPanels.title')" icon="gear">
      <AppSettingsPanelHost :app-id="appId" />
    </ShellCard>
  </template>
</template>

<script setup lang="ts">
/**
 * SysAppSettingsView — 设置页应用面板二级页
 *
 * 页头（应用名 / 描述 / 返回设置）由 ShellCardScreen 提供；页体只有两张卡：
 * 壳级「全局悬浮球」通用机制行（仅声明 globalOverlay 的应用显示）与
 * `AppSettingsPanelHost` 装载的应用自绘面板。面板条目缺失时显性呈现，不静默空白。
 */
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { useAppSettingsPanels } from '../composables/useAppSettingsPanels'
import { useShellOverlays } from '../composables/useShellOverlays'
import ShellCard from '../components/ShellCard.vue'
import AppSettingsPanelHost from '../settings/AppSettingsPanelHost.vue'

const props = defineProps<{ appId: string }>()

const { t } = useI18n()
const { entries, ready } = useAppSettingsPanels()
const { activeEntry, enabled, phase, reason, setEnabled, resetPosition, retry } = useShellOverlays()

const entry = computed(() => entries.value.find((item) => item.appId === props.appId) ?? null)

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
.sys-app-settings__hint {
  display: block;
  font-size: calc(11.5px * var(--ui-scale));
  color: var(--text-tertiary);
}
.sys-app-settings__actions {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-shrink: 0;
}
</style>
