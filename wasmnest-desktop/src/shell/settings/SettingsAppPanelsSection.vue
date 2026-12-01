<template>
  <!-- 应用设置模块区域：每个声明了 contributes.settingsPanel 的应用一张入口卡。
       首设置页只放描述与「打开设置」；面板本体在二级页
       /sys/settings/app-<appId> 渲染（与「外观」「快捷键」同构）。 -->
  <ShellCard
    v-for="entry in panels"
    :key="entry.appId"
    :title="entry.declaration.title || entry.appName"
    :icon="entry.icon || 'gear'"
  >
    <div class="row-sw">
      <div class="lb">
        <b v-if="entry.declaration.description">{{ entry.declaration.description }}</b>
      </div>
      <button
        type="button"
        class="shell-mini"
        data-testid="settings-app-panel-open"
        :data-app-id="entry.appId"
        @click="openPanel(entry.appId)"
      >
        <ShellIcon :name="entry.icon || 'gear'" :size="12" />
        {{ t('shell.settings.appPanels.open') }}
      </button>
    </div>
  </ShellCard>
</template>

<script setup lang="ts">
/**
 * 设置页 — 应用设置模块区域
 *
 * 数据源 = 各应用 manifest `contributes.settingsPanel`（经 manifestFacets 读产物
 * 原文，避开能力仓 contributes 结构丢弃未知字段）。本区域只渲染入口卡，应用面板
 * 的供应商 / 模型等业务设置由二级页装载 `mountSettings`，首设置页不再平铺面板正文。
 */
import { useI18n } from 'vue-i18n'
import { useAppSettingsPanels } from '../composables/useAppSettingsPanels'
import { useShellState } from '../composables/useShellState'
import { appSettingsSub } from '../composables/state'
import ShellCard from '../components/ShellCard.vue'
import ShellIcon from '../components/ShellIcon.vue'

const { t } = useI18n()
const { entries: panels } = useAppSettingsPanels()
const state = useShellState()

/** 进入该应用的设置二级页（同一张设置页卡内切子路由，不另产卡） */
function openPanel(appId: string): void {
  state.openSys('settings', appSettingsSub(appId))
}
</script>
