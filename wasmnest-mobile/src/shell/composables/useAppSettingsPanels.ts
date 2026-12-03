/**
 * 设置页「应用设置」模块区域：声明解析
 *
 * 只识别 manifest `contributes.settingsPanel` 的应用；壳负责入口与动态装载
 * 应用包导出的 `mountSettings`，面板内容的业务语义完全归应用。
 */
import { computed } from 'vue'
import { useShellApps } from './useShellApps'
import type { ShellSettingsPanel } from '../types'

/** 一个应用设置入口 */
export interface ShellAppSettingsPanelEntry {
  appId: string
  appName: string
  icon?: string
  iconUrl?: string
  declaration: ShellSettingsPanel
}

export function useAppSettingsPanels() {
  const { apps } = useShellApps()

  const entries = computed<ShellAppSettingsPanelEntry[]>(() => {
    const list: ShellAppSettingsPanelEntry[] = []
    for (const app of apps.value) {
      const declaration = app.contributions.settingsPanel
      if (!declaration) continue
      if (app.state === 'disabled') continue
      list.push({
        appId: app.id,
        appName: app.name,
        icon: app.icon,
        iconUrl: app.iconUrl,
        declaration,
      })
    }
    return list.sort(
      (a, b) =>
        (a.declaration.order ?? 100) - (b.declaration.order ?? 100) ||
        a.appName.localeCompare(b.appName, 'zh-Hans-CN'),
    )
  })

  return { entries }
}
