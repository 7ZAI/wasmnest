// @vitest-environment node
/**
 * dev-shell 样式与桌面宿主真源漂移锁
 *
 * dev-shell/src/styles/style.css 是宿主壳样式（src/style.css）的发布副本：
 * dev-shell 随 npm 包分发，不能反向 import 宿主 src（发布物内路径不存在），
 * 故保留副本。本锁钉死两者内容一致——宿主样式变更时必须同步副本，否则红。
 * （Seam 3：改副本不同步 / 改真源不同步都会在这里爆。）
 *
 * Tailwind v4 起入口用 `@config` 指向各自的 JS 配置：宿主在仓库根、副本在
 * dev-shell 根，相对层级必然不同（`../` vs `../../`）。这是唯一允许的差异：
 * 比对前把 `@config` 行归一化，并单独断言两侧各自指向自己的配置——若副本改了
 * 别的任何一行（token、兼容层、注释）仍然红。
 *
 * 纯 node 文本比对锁：模块顶层 fileURLToPath(new URL(...)) 在包 vitest 配置的
 * happy-dom 默认环境下报「The URL must be of scheme file」，故显式声明 node。
 */
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

const HOST_STYLE = fileURLToPath(new URL('../../../../../src/style.css', import.meta.url))
const DEV_SHELL_STYLE = fileURLToPath(new URL('../../src/styles/style.css', import.meta.url))

/** 归一化 `@config` 目标（只保留指令本身），用于比对除路径外的全部内容 */
function stripConfigPath(css: string): string {
  return css.replace(/^@config\s+"[^"]+";$/m, '@config "<tailwind.config.js>";')
}

describe('设计 token 与宿主一致', () => {
  it('should_matchHostSource_when_ShellCssCompared（dev-shell style.css 副本随宿主真源同步）', () => {
    const host = readFileSync(HOST_STYLE, 'utf-8')
    const devShell = readFileSync(DEV_SHELL_STYLE, 'utf-8')

    expect(stripConfigPath(devShell)).toBe(stripConfigPath(host))
  })

  it('should_pointToOwnConfig_when_ConfigDirectiveCompared（副本 @config 指向 dev-shell 自己的配置）', () => {
    const host = readFileSync(HOST_STYLE, 'utf-8')
    const devShell = readFileSync(DEV_SHELL_STYLE, 'utf-8')

    expect(host).toContain('@config "../tailwind.config.js";')
    expect(devShell).toContain('@config "../../tailwind.config.js";')
  })
})
