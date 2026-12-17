import { describe, it, expect } from 'vitest'
import { readFileSync } from 'node:fs'

/**
 * 应用挂载包路径单一来源锁（2026-10-17 验证 P0-1 / 2026-12-06 用户安装修复）
 *
 * 背景：宿主用 `resource_dir()/resources/plugins/desktop` 扫描内置插件，前端却用
 * `resourceDir()/plugins/desktop` 拼 asset URL——少一层 `resources`，于是每个挂载面
 * 都 404，界面只显示「加载失败」，而后端一切正常（同一份约定写了两遍）。
 * 2026-12-06：zip 安装的应用落用户插件目录（`app_data_dir/plugins`），前端只拿
 * 单一内置根目录 → 重新安装的应用全部挂载失败；目录必须**按 appId** 由宿主解析。
 *
 * 锁的内容：
 * - 前端只能经宿主命令 `plugin_get_asset_dir`（带 appId）取该应用整包目录，源码里
 *   不得再出现 `plugins/desktop` 这类落点字面量（写死就又是两处真源）；
 * - 宿主侧命令必须真实注册且状态已装配（否则命令在运行期是 unknown command）。
 */

const USE_APP_MOUNT = 'src/shell/mount/useAppMount.ts'
const BOOTSTRAP_RS = 'src-tauri/src/bootstrap/run.rs'
const ASSETS_RS = 'src-tauri/src/plugin/app/assets.rs'

describe('应用挂载包路径单一来源锁', () => {
  it('前端经宿主命令按 appId 取目录，不自己拼插件落点', () => {
    const src = readFileSync(USE_APP_MOUNT, 'utf-8')
    expect(src).toContain("invoke<string>('plugin_get_asset_dir', { appId })")
    // 落点字面量只允许存在于宿主（资源装配）；前端出现即说明路径又写了两遍
    expect(src).not.toContain('plugins/desktop')
    expect(src).not.toContain("'plugins'")
    expect(src).not.toContain('resourceDir')
  })

  it('宿主注册命令并装配目录状态（缺一即运行期 unknown command / 无状态）', () => {
    // 命令注册 / 状态装配在 bootstrap（2026-10-25 大文件拆分后自 lib.rs 迁来）
    const bootstrap = readFileSync(BOOTSTRAP_RS, 'utf-8')
    expect(bootstrap).toContain('plugin::app::assets::plugin_get_asset_dir')
    expect(bootstrap).toContain('plugin::app::assets::AppAssetsDir')
    const assets = readFileSync(ASSETS_RS, 'utf-8')
    expect(assets).toContain('pub async fn plugin_get_asset_dir')
    expect(assets).toContain('pub struct AppAssetsDir')
    // 用户安装目录必须与内置目录一起解析 / 放行（漏掉 = 重装应用挂载 404）
    expect(assets).toContain('pub user: PathBuf')
    expect(bootstrap).toContain('user_plugins_dir')
  })
})
