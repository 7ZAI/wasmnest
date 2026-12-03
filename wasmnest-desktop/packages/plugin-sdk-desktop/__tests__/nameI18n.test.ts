import { describe, it, expectTypeOf } from 'vitest'
import type { PluginInfo, PluginManifest } from '../src/types'

describe('本地化展示名类型', () => {
  it('manifest 与插件信息都暴露可选 nameI18n', () => {
    expectTypeOf<PluginManifest>().toHaveProperty('nameI18n').toEqualTypeOf<
      Record<string, string> | undefined
    >()
    expectTypeOf<PluginInfo>().toHaveProperty('nameI18n').toEqualTypeOf<
      Record<string, string> | undefined
    >()
  })
})
