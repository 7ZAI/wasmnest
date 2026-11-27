/**
 * 设置二级页布局锁：页头固定、内容区独立滚动（源码扫描型）
 * -----------------------------------------------------------------------------
 * SettingsSubPage 用于宿主设置分类页与插件注册的设置路由页（如文件传输设置），
 * 这些都是 standalone 路由——不经 ShellView 的 100dvh 容器。根容器若退回 h-full，
 * 在 App.vue 的 min-height 祖先下会解析成 auto，整页文档滚动会把页头带进状态栏
 * 安全区（真机反馈）。这里把布局和滚动约束钉住，防止后续改动悄悄回退。
 */
import { describe, it, expect } from 'vitest'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'

const source = readFileSync(join(process.cwd(), 'src/components/SettingsSubPage.vue'), 'utf8')

/** 取根容器（第一个 settings-subpage div）的 class 字面量 */
function rootClass(): string {
  const match = source.match(/<div class="([^"]*settings-subpage[^"]*)"/)
  if (!match) throw new Error('SettingsSubPage 根容器缺失')
  return match[1]
}

describe('SettingsSubPage 布局（standalone 路由页头固定）', () => {
  it('根容器自持视口高并裁掉溢出，不用无界父节点下的 h-full', () => {
    const cls = rootClass()
    expect(cls).toContain('h-[100dvh]')
    expect(cls).toContain('overflow-hidden')
    expect(cls).not.toContain('h-full')
  })

  it('只有内容区滚动，并锁住惯性滚动不外溢到页头/整页', () => {
    const scrollClass = source.match(/class="([^"]*overflow-y-auto[^"]*)"/)?.[1] ?? ''
    expect(scrollClass).toContain('overflow-y-auto')
    expect(scrollClass).toContain('overscroll-contain')
    // 底部安全区仍由内边距承接，且手势导航下 raw bottom=0 时要用插件的计算值兜底
    expect(source).toMatch(/paddingBottom: `max\(\$\{bottomInset\}px, var\(--safe-area-bottom-computed, 0px\)\)`/)
  })
})
