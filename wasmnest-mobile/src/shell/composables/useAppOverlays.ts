/**
 * 壳级应用悬浮球：声明解析 / 开关 / 位置 / 装载状态
 *
 * 壳只做机制：读取应用 manifest 的 `contributes.globalOverlay`，按启用状态、
 * `ui:globalEntry` 权限与 order 装载应用导出的 `mountOverlay`。浮球外观与点击
 * 行为归应用；壳负责开关、位置持久化与打开应用运行面。
 */
import { computed, ref, watch } from 'vue'
import { logger } from '@/utils/frontendLogger'
import { useShellApps } from './useShellApps'
import type { ShellApp, ShellGlobalOverlay } from '../types'

export type AppOverlayPhase =
  'idle' | 'disabled' | 'blocked' | 'loading' | 'ready' | 'failed' | 'hidden'

export interface AppOverlayEntry {
  appId: string
  appName: string
  declaration: ShellGlobalOverlay
  prefKey: string
}

export interface AppOverlayPosition {
  x: number
  y: number
}

interface AppOverlayPrefs {
  enabled: Record<string, boolean>
  positions: Record<string, AppOverlayPosition>
}

const STORAGE_KEY = 'wasmnest.shell-app-overlays.v1'
export const APP_OVERLAY_POSITION_DEFAULT: AppOverlayPosition = { x: 1, y: 1 }

function normalizePosition(value: unknown): AppOverlayPosition {
  const pos = (value ?? {}) as Partial<AppOverlayPosition>
  return {
    x: typeof pos.x === 'number' && Number.isFinite(pos.x) ? Math.min(1, Math.max(0, pos.x)) : 1,
    y: typeof pos.y === 'number' && Number.isFinite(pos.y) ? Math.min(1, Math.max(0, pos.y)) : 1,
  }
}

function loadPrefs(): AppOverlayPrefs {
  const fallback: AppOverlayPrefs = { enabled: {}, positions: {} }
  try {
    const raw = localStorage.getItem(STORAGE_KEY)
    if (!raw) return fallback
    const parsed = JSON.parse(raw) as Partial<AppOverlayPrefs>
    const enabled: Record<string, boolean> = {}
    if (parsed.enabled && typeof parsed.enabled === 'object') {
      for (const [key, value] of Object.entries(parsed.enabled)) {
        if (typeof value === 'boolean') enabled[key] = value
      }
    }
    const positions: Record<string, AppOverlayPosition> = {}
    if (parsed.positions && typeof parsed.positions === 'object') {
      for (const [key, value] of Object.entries(parsed.positions)) {
        positions[key] = normalizePosition(value)
      }
    }
    return { enabled, positions }
  } catch (e) {
    logger.warn('[Shell] app overlay prefs unreadable; falling back to defaults', e)
    return fallback
  }
}

const prefs = ref<AppOverlayPrefs>(loadPrefs())
watch(
  prefs,
  (value) => {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(value))
    } catch (e) {
      logger.warn('[Shell] app overlay prefs not persisted', e)
    }
  },
  { deep: true },
)

const appsStore = useShellApps()
const entries = ref<AppOverlayEntry[]>([])
const phase = ref<AppOverlayPhase>('idle')
const reason = ref<string | null>(null)
const suspended = ref(false)
const reloadToken = ref(0)

function prefKey(appId: string, overlayId: string): string {
  return `${appId}/${overlayId}`
}

function hasGlobalEntryPermission(app: ShellApp): boolean {
  return app.permissions.some((item) => item.key === 'ui:globalEntry' && item.granted)
}

function refreshEntries(): void {
  const next: AppOverlayEntry[] = []
  for (const app of appsStore.apps.value) {
    const declaration = app.contributions.globalOverlay
    if (!declaration) continue
    if (app.state === 'disabled' || app.state === 'error') continue
    if (!hasGlobalEntryPermission(app)) continue
    next.push({
      appId: app.id,
      appName: app.name,
      declaration,
      prefKey: prefKey(app.id, declaration.id),
    })
  }
  next.sort((a, b) => (a.declaration.order ?? 100) - (b.declaration.order ?? 100))
  entries.value = next
}

watch(() => appsStore.apps.value, refreshEntries, { immediate: true })

/** 本期只装载 order 最小的浮球；其余抑制（留给后续多浮层仲裁） */
const activeEntry = computed<AppOverlayEntry | null>(() => entries.value[0] ?? null)

const enabled = computed<boolean>(() => {
  const entry = activeEntry.value
  if (!entry) return false
  return prefs.value.enabled[entry.prefKey] !== false
})

const position = computed<AppOverlayPosition>(() => {
  const entry = activeEntry.value
  if (!entry) return { ...APP_OVERLAY_POSITION_DEFAULT }
  return normalizePosition(prefs.value.positions[entry.prefKey])
})


/** 指定声明键的开关状态（设置页按当前应用的声明读写，不受多浮层仲裁影响） */
function isEnabledFor(key: string): boolean {
  return prefs.value.enabled[key] !== false
}

function setEnabledFor(key: string, value: boolean): void {
  if (!key) return
  prefs.value = {
    ...prefs.value,
    enabled: { ...prefs.value.enabled, [key]: value },
  }
}

function setPosition(next: AppOverlayPosition): void {
  const entry = activeEntry.value
  if (!entry) return
  prefs.value = {
    ...prefs.value,
    positions: { ...prefs.value.positions, [entry.prefKey]: normalizePosition(next) },
  }
}

function resetPosition(): void {
  const entry = activeEntry.value
  if (!entry) return
  const next = { ...prefs.value.positions }
  delete next[entry.prefKey]
  prefs.value = { ...prefs.value, positions: next }
}

function setPhase(next: AppOverlayPhase, nextReason: string | null = null): void {
  phase.value = next
  reason.value = nextReason
}

function setSuspended(value: boolean): void {
  suspended.value = value
}

function retry(): void {
  reloadToken.value += 1
}

export function useAppOverlays() {
  return {
    entries,
    activeEntry,
    enabled,
    position,
    phase,
    reason,
    suspended,
    reloadToken,
    isEnabledFor,
    setEnabledFor,
    setPosition,
    resetPosition,
    setPhase,
    setSuspended,
    retry,
    refreshEntries,
  }
}
