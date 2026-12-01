/**
 * 宿主设置页「应用设置」模块区域：声明解析
 *
 * 只识别 manifest `contributes.settingsPanel` 的应用；壳负责卡片容器与动态装载
 * 应用包导出的 `mountSettings`，面板内容的业务语义完全归应用。
 */
import { computed, ref, watch } from 'vue'
import { useShellApps } from './useShellApps'
import { loadManifestFacets, type SettingsPanelFacet } from './manifestFacets'

/** 一个应用设置模块条目 */
export interface ShellAppSettingsPanelEntry {
  appId: string
  appName: string
  icon?: string
  iconFile?: string
  declaration: SettingsPanelFacet
  /** 该应用是否同时声明了全局浮层（卡片内展示悬浮开关行） */
  hasOverlay: boolean
}

const appsStore = useShellApps()
const entries = ref<ShellAppSettingsPanelEntry[]>([])
/** 首次扫描是否完成（深链进入应用设置页时区分「扫描中」与「确实没有面板」） */
const ready = ref(false)
let scanSeq = 0

async function refreshSettingsPanels(): Promise<void> {
  const seq = ++scanSeq
  const plugins = appsStore.plugins.value
  const resolved = await Promise.all(
    plugins.map(async (plugin) => ({ plugin, facets: await loadManifestFacets(plugin.pluginId) })),
  )
  if (seq !== scanSeq) return

  const next: ShellAppSettingsPanelEntry[] = []
  for (const { plugin, facets } of resolved) {
    const declaration = facets?.settingsPanel
    if (!declaration) continue
    if (plugin.enabled === false) continue
    next.push({
      appId: plugin.pluginId,
      appName: plugin.name,
      icon: plugin.icon,
      iconFile: plugin.iconFile,
      declaration,
      hasOverlay: Boolean(facets?.globalOverlay),
    })
  }
  next.sort((a, b) => (a.declaration.order ?? 100) - (b.declaration.order ?? 100))
  entries.value = next
  ready.value = true
}

watch(
  () => appsStore.plugins.value,
  () => void refreshSettingsPanels(),
  { immediate: true },
)

/** 已排序的应用设置模块列表 */
const orderedEntries = computed(() => entries.value)

export function useAppSettingsPanels() {
  return { entries: orderedEntries, ready, refreshSettingsPanels }
}
