import { describe, expect, it } from 'vitest'
import { PLUGIN_SOURCE_ENV, resolvePluginSource } from '../../../scripts/build-plugin-source.mjs'

describe('构建插件产物来源', () => {
  it('本地默认使用工作区源码', () => {
    expect(resolvePluginSource({})).toBe('local')
  })

  it('GitHub Actions 默认使用发布产物', () => {
    expect(resolvePluginSource({ GITHUB_ACTIONS: 'true' })).toBe('published')
  })

  it('显式 local 可在 CI 中覆盖', () => {
    expect(resolvePluginSource({ GITHUB_ACTIONS: 'true', [PLUGIN_SOURCE_ENV]: 'local' })).toBe(
      'local',
    )
  })

  it('显式 published 可在本地覆盖', () => {
    expect(resolvePluginSource({ [PLUGIN_SOURCE_ENV]: 'published' })).toBe('published')
  })

  it('非法值 fail-visible', () => {
    expect(() => resolvePluginSource({ [PLUGIN_SOURCE_ENV]: 'release' })).toThrow(
      /local \/ published/,
    )
  })
})
