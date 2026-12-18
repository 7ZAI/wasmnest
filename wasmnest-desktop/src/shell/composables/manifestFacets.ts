/**
 * app 产物内 manifest 的扩展 facet 读取（壳侧只读缓存）
 *
 * 背景：能力仓 `PluginContributes` 是结构体，未知字段在反序列化时丢弃，因此
 * `plugin_list_with_prefs` 透传的 `contributes` 读不到新增的 `globalOverlay` /
 * `settingsPanel` / `globalEntries[].glyph`。壳经 `plugin_get_asset_text` 读产物内
 * `plugin.json` 原文补齐这三个字段，避免为了纯前端机制改动能力仓契约。
 *
 * 只读、按 appId 缓存（同一进程内应用产物目录不会变）。读取失败只记 warn，
 * 返回 null —— 不阻断设置页 / 浮层其他应用。
 */
import { invoke } from '@/utils/invoke'
import { logger } from '@/utils/frontendLogger'

/** 全局浮层声明（与 SDK `GlobalOverlayContribution` 同形） */
export interface GlobalOverlayFacet {
  id: string
  title?: string
  glyph?: string
  icon?: string
  order?: number
  ballSize?: number
}

/** 应用设置面板声明（与 SDK `SettingsPanelContribution` 同形） */
export interface SettingsPanelFacet {
  id: string
  title?: string
  order?: number
  description?: string
}

/** 单个应用的扩展 facet */
export interface ManifestFacets {
  /** globalEntries 的 id → glyph（顶栏入口图标用） */
  globalEntryGlyphs: Record<string, string>
  globalOverlay?: GlobalOverlayFacet
  settingsPanel?: SettingsPanelFacet
}

const cache = new Map<string, Promise<ManifestFacets | null>>()

/** 单应用在途读取（按 appId 合流）：同一次清单刷新里多个消费方并发取同一 app 只发一次 IPC */
const inflight = new Map<string, Promise<ManifestFacets | null>>()

function asString(value: unknown): string | undefined {
  return typeof value === 'string' && value.trim() !== '' ? value : undefined
}

function asNumber(value: unknown): number | undefined {
  return typeof value === 'number' && Number.isFinite(value) ? value : undefined
}

function parseFacets(raw: unknown): ManifestFacets {
  const result: ManifestFacets = { globalEntryGlyphs: {} }
  if (!raw || typeof raw !== 'object') return result
  const contributes = (raw as { contributes?: unknown }).contributes
  if (!contributes || typeof contributes !== 'object') return result
  const c = contributes as Record<string, unknown>

  if (Array.isArray(c.globalEntries)) {
    for (const entry of c.globalEntries) {
      if (!entry || typeof entry !== 'object') continue
      const item = entry as Record<string, unknown>
      const id = asString(item.id)
      const glyph = asString(item.glyph)
      if (id && glyph) result.globalEntryGlyphs[id] = glyph
    }
  }

  const overlay = c.globalOverlay
  if (overlay && typeof overlay === 'object' && !Array.isArray(overlay)) {
    const o = overlay as Record<string, unknown>
    const id = asString(o.id)
    if (id) {
      result.globalOverlay = {
        id,
        title: asString(o.title),
        glyph: asString(o.glyph),
        icon: asString(o.icon),
        order: asNumber(o.order),
        ballSize: asNumber(o.ballSize),
      }
    }
  }

  const panel = c.settingsPanel
  if (panel && typeof panel === 'object' && !Array.isArray(panel)) {
    const p = panel as Record<string, unknown>
    const id = asString(p.id)
    if (id) {
      result.settingsPanel = {
        id,
        title: asString(p.title),
        order: asNumber(p.order),
        description: asString(p.description),
      }
    }
  }

  return result
}

/** 读取某应用的扩展 facet（带缓存；失败 warn 并返回 null） */
export function loadManifestFacets(appId: string): Promise<ManifestFacets | null> {
  const cached = cache.get(appId)
  if (cached) return cached
  const running = inflight.get(appId)
  if (running) return running
  const pending = (async () => {
    try {
      const text = await invoke<string>('plugin_get_asset_text', { appId, file: 'plugin.json' })
      return parseFacets(JSON.parse(text))
    } catch (e) {
      logger.warn(`[ManifestFacets] read failed: appId=${appId}`, e)
      return null
    }
  })()
  inflight.set(appId, pending)
  cache.set(appId, pending)
  void pending.then((facets) => {
    // 失败不缓存（下次可重试）；成功留在 cache
    if (!facets && cache.get(appId) === pending) cache.delete(appId)
    if (inflight.get(appId) === pending) inflight.delete(appId)
  })
  return pending
}

/**
 * 批量预取一批应用的 facet（清单落地后一次铺开）。
 *
 * 多个壳消费方（浮层 / 全局入口 / 应用设置面板）都在清单变化时扫描全部应用，
 * 各自 `Promise.all(loadManifestFacets)` 会让同一个 appId 并发重复请求；
 * 这里收口成单一入口并借助在途合流 / 缓存，重复调用无额外 IPC。
 */
export function prefetchManifestFacets(appIds: readonly string[]): Promise<void> {
  return Promise.all(appIds.map((appId) => loadManifestFacets(appId))).then(() => undefined)
}

/** 清掉缓存（应用升级 / 重装后调用；正常情况下进程内产物不变） */
export function invalidateManifestFacets(appId?: string): void {
  if (appId) {
    cache.delete(appId)
    inflight.delete(appId)
  } else {
    cache.clear()
    inflight.clear()
  }
}