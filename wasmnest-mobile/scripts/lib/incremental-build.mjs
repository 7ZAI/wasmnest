/**
 * 移动端插件增量构建规划
 *
 * 输入是扫描到的插件工程与上一次成功构建的指纹缓存，输出每个插件本轮需要
 * 重建的半面（前端 / 后端）：
 *   - 产物缺失 / 无缓存基线 / 内容指纹变化 → 对应半面需要重建；
 *   - 两边都没变且产物在场 → skip；
 *   - 仅后端变化但 `dist/` 不在场 → 升级为全量（SDK CLI 复制产物会读 dist）。
 *
 * 规划是纯函数（可注入指纹计算 / exists），不触发任何构建；构建执行与缓存写回
 * 由 `scripts/plugin-build.js` 负责。
 */
import { existsSync } from 'node:fs'
import { join } from 'node:path'
import { computePluginFingerprint, loadBuildCache } from '../../../scripts/build-fingerprint.mjs'

/**
 * @param {{
 *   candidates: Array<{group: string, name: string, pluginRoot: string, manifest: object}>,
 *   resourcesDir: string,
 *   cacheFile: string,
 *   sdkRoot: string,
 *   desktopSdkRoot: string,
 *   force?: boolean,
 *   rustOnly?: boolean,
 *   fingerprintsFor?: Function,
 *   exists?: Function,
 * }} options
 */
export function planPluginBuilds({
  candidates,
  resourcesDir,
  cacheFile,
  sdkRoot,
  desktopSdkRoot,
  force = false,
  rustOnly = false,
  fingerprintsFor = computePluginFingerprint,
  exists = existsSync,
}) {
  const cache = loadBuildCache(cacheFile)
  const plans = []

  for (const candidate of candidates) {
    const { pluginRoot, manifest } = candidate
    const hasBackend =
      Boolean(manifest.rustLibrary) &&
      (manifest.pluginType === undefined ||
        manifest.pluginType === 'full' ||
        manifest.pluginType === 'backend')
    const fingerprint = fingerprintsFor({
      appRoot: pluginRoot,
      end: 'mobile',
      sdkRoot,
      desktopSdkRoot,
    })
    const cached = cache.plugins?.[manifest.id]
    const frontendArtifact = join(resourcesDir, manifest.id, manifest.main || 'index.js')
    const backendArtifact = hasBackend
      ? join(resourcesDir, manifest.id, `${manifest.rustLibrary}.wasm`)
      : null

    let needsFrontend =
      force || !exists(frontendArtifact) || !cached || cached.frontend !== fingerprint.frontend
    let needsBackend =
      hasBackend &&
      (force || !exists(backendArtifact) || !cached || cached.backend !== fingerprint.backend)

    if (rustOnly) {
      needsFrontend = false
      needsBackend = hasBackend
    }

    if (
      needsBackend &&
      !needsFrontend &&
      !exists(join(pluginRoot, 'dist', manifest.main || 'index.js'))
    ) {
      needsFrontend = true
    }

    plans.push({
      ...candidate,
      fingerprint,
      cached,
      hasBackend,
      needsFrontend,
      needsBackend,
      skip: !needsFrontend && !needsBackend,
    })
  }

  return { plans, cache }
}
