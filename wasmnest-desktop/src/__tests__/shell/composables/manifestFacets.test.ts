/**
 * manifest 扩展 facet 读取（globalOverlay / settingsPanel / globalEntries[].glyph）
 *
 * 壳经产物内 plugin.json 原文补齐，避免依赖能力仓 contributes 结构新增字段。
 */
import { beforeEach, describe, expect, it, vi } from 'vitest'

const text = vi.hoisted(() => ({ value: '', error: null as Error | null }))

vi.mock('@/utils/invoke', () => ({
  invoke: vi.fn(async () => {
    if (text.error) throw text.error
    return text.value
  }),
}))
vi.mock('@/utils/frontendLogger', () => ({
  logger: { warn: vi.fn(), error: vi.fn(), log: vi.fn() },
}))

import { invalidateManifestFacets, loadManifestFacets } from '@/shell/composables/manifestFacets'

beforeEach(() => {
  invalidateManifestFacets()
  text.error = null
  text.value = JSON.stringify({
    contributes: {
      globalEntries: [{ id: 'nest', title: 'Nest', glyph: 'ai' }],
      globalOverlay: {
        id: 'nest',
        title: 'Nest',
        glyph: 'ai',
        icon: 'icon.svg',
        order: 100,
        ballSize: 52,
      },
      settingsPanel: {
        id: 'nest',
        title: 'Nest AI 助手',
        description: '悬浮球与供应商',
        order: 100,
      },
    },
  })
})

describe('loadManifestFacets', () => {
  it('解析 globalEntries glyph / globalOverlay / settingsPanel', async () => {
    const facets = await loadManifestFacets('com.wasmnest.assistant')
    expect(facets?.globalEntryGlyphs).toEqual({ nest: 'ai' })
    expect(facets?.globalOverlay).toMatchObject({
      id: 'nest',
      glyph: 'ai',
      order: 100,
      ballSize: 52,
    })
    expect(facets?.settingsPanel).toMatchObject({
      id: 'nest',
      title: 'Nest AI 助手',
      order: 100,
    })
  })

  it('缺声明时返回空结果（不猜默认浮层 / 面板）', async () => {
    text.value = JSON.stringify({ contributes: {} })
    const facets = await loadManifestFacets('com.wasmnest.plain')
    expect(facets).toEqual({ globalEntryGlyphs: {} })
  })

  it('产物原文损坏时只返回 null，不阻断设置页', async () => {
    text.value = 'not-json'
    await expect(loadManifestFacets('com.wasmnest.broken')).resolves.toBeNull()
  })

  it('读取失败不写入缓存，恢复后可重试', async () => {
    text.error = new Error('temporarily unavailable')
    await expect(loadManifestFacets('com.wasmnest.retry')).resolves.toBeNull()
    text.error = null
    await expect(loadManifestFacets('com.wasmnest.retry')).resolves.toMatchObject({
      globalOverlay: { id: 'nest' },
    })
  })
})