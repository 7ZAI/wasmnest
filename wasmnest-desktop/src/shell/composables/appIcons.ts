/**
 * 应用图标 URL 解析（壳机制面）
 *
 * 图标是**应用包自带的资源**（manifest `icon` 字段，例如 `icon.svg`，由构建脚本随
 * 整包复制到应用目录下），不属于宿主资产——宿主不 import 任何 wasm-app 源码
 * （hostAppBoundaryLock 钉住），因此只能经 asset 协议按路径加载：
 * `<plugin_get_asset_dir(appId)>/<icon 文件>`。
 *
 * 判据与 AppMountSlot 的整包装载同源：目录唯一真源 = 宿主命令
 * `plugin_get_asset_dir`（按 appId 解析内置 / 用户安装目录，前端不拼任何落点）。
 *
 * 失败口径：目录取不到 / 平台不支持（浏览器预览无 asset 协议）→ 返回 undefined，
 * 调用方回退壳内通用图标（ShellAppTile 的 tone + glyph），不显性报错——图标缺失是
 * 装饰性降级，不该拦住任何操作。
 */
import { convertFileSrc } from '@tauri-apps/api/core'
import { invoke } from '@/utils/invoke'
import { logger } from '@/utils/frontendLogger'

/** manifest 未声明 icon 时的约定文件名（构建脚本固定复制 icon.svg） */
const DEFAULT_ICON_FILE = 'icon.svg'

/** appId+文件 → asset URL（同进程内不会变，避免每个图块重复解析） */
const urlCache = new Map<string, string>()

/**
 * 应用整包目录（按 appId 解析并缓存）。
 *
 * **失败不缓存**：首次解析可能早于产物就绪（构建中 / 刚清理 / 安装未完成），重试
 * 必须能重新问宿主，否则一次失败会被钉成「本进程永远没有图标」。
 */
const dirPromises = new Map<string, Promise<string | null>>()

function assetDir(appId: string): Promise<string | null> {
  const cached = dirPromises.get(appId)
  if (cached) return cached
  const pending = invoke<string>('plugin_get_asset_dir', { appId })
    .then((dir) => dir)
    .catch((e) => {
      dirPromises.delete(appId)
      logger.warn('[Shell] app asset dir unavailable, falling back to shell glyphs', e)
      return null
    })
  dirPromises.set(appId, pending)
  return pending
}

/**
 * 宿主读出 SVG 文本 → data URL（应用图标的主通道）
 *
 * 壳前端按 capabilities 没有 fs 权限；且 WebKitGTK 不把自定义 `asset://` 协议下的
 * SVG 交给 `<img>` 渲染（2026-11-14 实机：URL 解析成功，图标却全部回退通用 glyph）。
 * data URL 走 CSP 已放行的 `img-src ... data:`，不依赖 asset 协议的图片解码。
 * 旧宿主没有该命令或资源读不到时，回退到下面的 asset URL 通道。
 */
async function inlineIconSvg(appId: string, file: string): Promise<string | undefined> {
  try {
    const text = await invoke<string>('plugin_get_asset_text', { appId, file })
    if (!/^\s*(<\?xml[^>]*>\s*)?<svg[\s>]/i.test(text)) {
      logger.warn(`[Shell] app icon is not svg: appId=${appId} file=${file}`)
      return undefined
    }
    return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(text)}`
  } catch (e) {
    logger.debug(`[Shell] app icon inline failed: appId=${appId} file=${file}`, e)
    return undefined
  }
}

/**
 * 应用图标 URL（appId 维度缓存）；解析不出来 → undefined。
 *
 * 路径用字符串拼接而不是 `@tauri-apps/api/path` 的 join：join 每次都要过一次 IPC，
 * 而这里只是把宿主给出的应用目录与 `<file>` 接起来；Windows 反斜杠先归一到 `/`
 * （Win32 与 asset 协议都接受正斜杠），避免转义差异导致 404。
 */
export async function appIconUrl(
  appId: string,
  iconFile?: string,
): Promise<string | undefined> {
  if (!appId) return undefined
  const file = iconFile && iconFile.trim() !== '' ? iconFile.trim() : DEFAULT_ICON_FILE
  const key = `${appId}\u0000${file}`
  const hit = urlCache.get(key)
  if (hit) return hit

  const inlined = await inlineIconSvg(appId, file)
  if (inlined) {
    urlCache.set(key, inlined)
    logger.debug(`[Shell] app icon inlined: appId=${appId} file=${file}`)
    return inlined
  }

  const dir = await assetDir(appId)
  if (!dir) {
    logger.warn(`[Shell] app icon: asset dir null, appId=${appId} file=${file}`)
    return undefined
  }
  try {
    const base = dir.replace(/\\/g, '/').replace(/\/+$/, '')
    const url = convertFileSrc(`${base}/${file}`)
    urlCache.set(key, url)
    logger.debug(`[Shell] app icon resolved: appId=${appId} file=${file} -> ${url}`)
    return url
  } catch (e) {
    // 浏览器预览等无 asset 协议的环境：按降级处理（不缓存，Tauri 环境里还有机会）
    logger.warn(`[Shell] app icon url failed: appId=${appId} file=${file}`, e)
    return undefined
  }
}

/**
 * 已缓存的应用图标 URL（同步读）；没解析过 → undefined。
 *
 * 图块重挂载（切回主屏 / 工具栏重渲染）时用它做初值：第一帧就带上真实图标，
 * 不必先画回退 glyph 再换成图标（那一下在切页时很显眼）。
 */
export function cachedAppIconUrl(appId: string, iconFile?: string): string | undefined {
  if (!appId) return undefined
  const file = iconFile && iconFile.trim() !== '' ? iconFile.trim() : DEFAULT_ICON_FILE
  return urlCache.get(`${appId}\u0000${file}`)
}

/** 清空缓存（测试隔离；目录变更时也可用） */
export function clearAppIconCache(): void {
  urlCache.clear()
  dirPromises.clear()
}
