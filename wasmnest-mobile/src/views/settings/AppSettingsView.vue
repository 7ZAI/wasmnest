<template>
  <SettingsSubPage :title="title">
    <div class="px-4 py-4">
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
import { useShellApps } from '@/shell/composables/useShellApps'
import { createPluginAppSource } from '@/shell/adapters/pluginAppSource'
import { getShellRegistry } from '@/shell/registry'
import type { Disposable } from '@/shell/types'

const route = useRoute()
const { t } = useI18n()
const { getApp } = useShellApps()

// 设置二级页是独立路由：ShellView 已卸载并注销数据源，而面板装载需要先激活
// 应用（未运行时走 launch → 预授权 + activate）。这里按壳同一模式临时注册
// 数据源，页面离开即注销；重复注册同一 id 由壳约定为「后注册者生效」。
const registry = getShellRegistry()
const sourceDisposable: Disposable = registry.registerSource(createPluginAppSource())
onUnmounted(() => sourceDisposable.dispose())

const appId = computed(() => String(route.params.appId ?? ''))
const title = computed(() => getApp(appId.value)?.name || t('shell.settings.appPanels.title'))
</script>
