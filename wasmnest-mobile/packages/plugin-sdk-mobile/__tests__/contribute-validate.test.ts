/**
 * `contributes.globalOverlay` 校验回归
 *
 * 壳级全局浮球与 `globalEntries` 共用 `ui:globalEntry` 权限词；声明了浮层却
 * 没有权限时壳永不装载，构建期必须先拦。图标名（glyph）的词表属于各端壳，
 * 这里只钉「非空字符串」形态，避免跨端误杀移动壳自有图标。
 */
import { describe, expect, it } from 'vitest'
import {
  validateContributions,
  validateGlobalOverlay,
} from '../bin/contribute-validate.js'

function manifest(patch: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    id: 'com.example.overlay',
    name: 'Overlay Fixture',
    version: '0.0.1',
    platform: 'mobile',
    main: 'index.js',
    pluginType: 'full',
    rustLibrary: 'wasmnest_plugin_overlay_fixture',
    permissions: ['ui:globalEntry'],
    contributes: {
      globalOverlay: {
        id: 'nest',
        title: 'Nest',
        glyph: 'sparkles',
        order: 10,
        ballSize: 52,
      },
    },
    ...patch,
  }
}

describe('validateGlobalOverlay', () => {
  it('合法声明零错误（与索引入口一致）', () => {
    expect(validateGlobalOverlay(manifest())).toEqual([])
    expect(validateContributions(manifest())).toEqual([])
  })

  it('未声明 / null 视为未声明，不报错', () => {
    expect(validateGlobalOverlay({ contributes: {} })).toEqual([])
    expect(validateGlobalOverlay({ contributes: { globalOverlay: null } })).toEqual([])
  })

  it('形态非法（数组 / 字符串）即拒，不降级成未声明', () => {
    for (const bad of [[], 'nest', 42]) {
      const errors = validateGlobalOverlay({
        contributes: { globalOverlay: bad },
        permissions: ['ui:globalEntry'],
      })
      expect(errors.length, `globalOverlay=${JSON.stringify(bad)} 必须被拒`).toBe(1)
      expect(errors[0]).toContain('globalOverlay')
    }
  })

  it('缺非空 id / title 即拒', () => {
    for (const [patch, label] of [
      [{ id: '' }, 'id'],
      [{ id: '   ' }, 'id'],
      [{ title: '' }, 'title'],
      [{ title: 1 }, 'title'],
    ] as const) {
      const errors = validateGlobalOverlay(manifest({ contributes: { globalOverlay: patch } }))
      expect(errors.some((e) => e.includes(label)), `应点名 ${label}`).toBe(true)
    }
  })

  it('glyph 非字符串 / 空串即拒；缺省合法', () => {
    const ok = validateGlobalOverlay(
      manifest({ contributes: { globalOverlay: { id: 'nest', title: 'Nest' } } }),
    )
    expect(ok).toEqual([])

    for (const glyph of ['', 1, {}]) {
      const errors = validateGlobalOverlay(
        manifest({ contributes: { globalOverlay: { id: 'nest', title: 'Nest', glyph } } }),
      )
      expect(errors.some((e) => e.includes('glyph'))).toBe(true)
    }
  })

  it('order 非有限数 / ballSize 非正数即拒', () => {
    const order = validateGlobalOverlay(
      manifest({
        contributes: { globalOverlay: { id: 'nest', title: 'Nest', order: 'first' } },
      }),
    )
    expect(order.some((e) => e.includes('order'))).toBe(true)

    for (const ballSize of [0, -1, Number.NaN, '52']) {
      const errors = validateGlobalOverlay(
        manifest({
          contributes: { globalOverlay: { id: 'nest', title: 'Nest', ballSize } },
        }),
      )
      expect(errors.some((e) => e.includes('ballSize')), `ballSize=${ballSize}`).toBe(true)
    }
  })

  it('缺 ui:globalEntry 权限即拒（与桌面同权限词）', () => {
    const errors = validateContributions(manifest({ permissions: [] }))
    expect(errors).toHaveLength(1)
    expect(errors[0]).toContain('ui:globalEntry')
  })
})