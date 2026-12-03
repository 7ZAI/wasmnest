/**
 * 构建插件产物来源解析
 *
 * 本地构建默认使用当前工作区的 app / server 源码（构建前按内容指纹增量更新）；
 * GitHub Actions 发布构建默认使用 vendor 阶段铺进 resources 的已发布成品。
 * `WASMNEST_BUILD_PLUGIN_SOURCE=local|published` 可显式覆盖。
 */

export const PLUGIN_SOURCE_ENV = 'WASMNEST_BUILD_PLUGIN_SOURCE'

/**
 * @param {Record<string, string | undefined>} [env]
 * @returns {'local' | 'published'}
 */
export function resolvePluginSource(env = process.env) {
  const explicit = env[PLUGIN_SOURCE_ENV]
  if (explicit !== undefined && explicit !== '') {
    if (explicit !== 'local' && explicit !== 'published') {
      throw new Error(`${PLUGIN_SOURCE_ENV} 只接受 local / published，收到：${explicit}`)
    }
    return explicit
  }
  return env.GITHUB_ACTIONS === 'true' ? 'published' : 'local'
}
