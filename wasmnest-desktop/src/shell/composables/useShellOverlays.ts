/**
 * 壳级全局浮层：声明解析 / 开关 / 位置 / 状态
 *
 * 壳只做机制：读取应用 manifest 的 `contributes.globalOverlay`，按启用状态、
 * 权限、排序装载应用包导出的 `mountOverlay`。浮层长什么样、开合语义都归应用。
 *
 * 状态是模块级单例：`ShellOverlayHost` 负责真实装载并回写 phase，设置页的
 * 「应用设置」模块只读同一份状态（开关 / 位置 / 装载原因）。
 */
import { computed, ref, watch } from 'vue'
import { useShellApps } from './useShellApps'
import { normalizeOverlayPos, overlayPrefKey, useShellSettings } from './useShellSettings'
import { loadManifestFacets, type GlobalOverlayFacet } from './manifestFacets'

/** 浮层装载阶段（壳视角） */
export type ShellOverlayPhase =
  | 'idle'
  | 'disabled'
  | 'blocked'
  | 'loading'
  | 'ready'
  | 'failed'
  | 'hidden'

/** 一个可装载的浮层声明（按 order 排序后的视图条目） */
export interface ShellOverlayEntry {
  appId: string
  appName: string
  declaration: GlobalOverlayFacet
  /** 壳偏好键 `<appId>/<overlayId>` */
  prefKey: string
}

const appsStore = useShellApps()
const { prefs } = useShellSettings()

const entries = ref<ShellOverlayEntry[]>([])
const phase = ref<ShellOverlayPhase>('idle')
/** 失败 / 阻塞原因（壳 i18n key 或后端错误码；设置卡展示用） */
const reason = ref<string | null>(null)
/** 当前是否被暂停（当前路由属主 = 浮层应用 / 壳不可见） */
const suspended = ref(false)
/** 手动重试信号：设置卡在 blocked / failed 后点「重试」时递增 */
const reloadToken = ref(0)

let scanSeq = 0

/** 扫描清单 + manifest facet，得到按 order 升序的浮层声明 */
async function refreshEntries(): Promise<void> {
  const seq = ++scanSeq
  const plugins = appsStore.plugins.value
  const resolved = await Promise.all(
    plugins.map(async (plugin) => ({ plugin, facets: await loadManifestFacets(plugin.pluginId) })),
  )
  if (seq !== scanSeq) return

  const next: ShellOverlayEntry[] = []
  for (const { plugin, facets } of resolved) {
    const declaration = facets?.globalOverlay
    if (!declaration) continue
    // 停用 / 上次激活失败的应用不提供浮层（与 globalEntries 同一可见性口径）
    if (plugin.enabled === false || plugin.state === 'error') continue
    if (!plugin.permissions.includes('ui:globalEntry')) continue
    next.push({
      appId: plugin.pluginId,
      appName: plugin.name,
      declaration,
      prefKey: overlayPrefKey(plugin.pluginId, declaration.id),
    })
  }
  next.sort((a, b) => (a.declaration.order ?? 100) - (b.declaration.order ?? 100))
  entries.value = next
}

watch(() => appsStore.plugins.value, () => void refreshEntries(), { immediate: true })

/** 本期只装载 order 最小的浮层；其余抑制（不报错，留给后续多浮层仲裁） */
const activeEntry = computed<ShellOverlayEntry | null>(() => entries.value[0] ?? null)

/** 开关（缺省开启；键按应用 / 声明 id 隔离） */
const enabled = computed<boolean>(() => {
  const entry = activeEntry.value
  if (!entry) return false
  return prefs.value.overlayEnabled?.[entry.prefKey] !== false
})

/** 当前浮层位置（归一化比例；缺省右下） */
const position = computed<{ x: number; y: number }>(() => {
  const entry = activeEntry.value
  if (!entry) return { x: 1, y: 1 }
  return normalizeOverlayPos(prefs.value.overlayPositions?.[entry.prefKey])
})

/** 当前是否处于可显示状态（开关开 + 有声明 + 未被路由接管） */
const visible = computed(
  () => enabled.value && activeEntry.value !== null && !suspended.value && phase.value === 'ready',
)

function setEnabled(value: boolean): void {
  const entry = activeEntry.value
  if (!entry) return
  prefs.value.overlayEnabled = {
    ...(prefs.value.overlayEnabled ?? {}),
    [entry.prefKey]: value,
  }
}

function setPosition(next: { x: number; y: number }): void {
  const entry = activeEntry.value
  if (!entry) return
  prefs.value.overlayPositions = {
    ...(prefs.value.overlayPositions ?? {}),
    [entry.prefKey]: normalizeOverlayPos(next),
  }
}

/** 位置重置为右下（不改开关） */
function resetPosition(): void {
  const entry = activeEntry.value
  if (!entry) return
  const next = { ...(prefs.value.overlayPositions ?? {}) }
  delete next[entry.prefKey]
  prefs.value.overlayPositions = next
}

function setPhase(next: ShellOverlayPhase, nextReason: string | null = null): void {
  phase.value = next
  reason.value = nextReason
}

function setSuspended(value: boolean): void {
  suspended.value = value
}

/** 触发 ShellOverlayHost 重新走激活 / 装载流程 */
function retry(): void {
  reloadToken.value += 1
}

export function useShellOverlays() {
  return {
    entries,
    activeEntry,
    enabled,
    position,
    phase,
    reason,
    suspended,
    visible,
    reloadToken,
    setEnabled,
    setPosition,
    resetPosition,
    setPhase,
    setSuspended,
    retry,
    refreshEntries,
  }
}