/**
 * 快捷设置面板磁贴行为契约（桌面）
 *
 * 被测：`src/shell/components/ShellQuickSettings.vue`
 *
 * | 契约 | 来源 | 规则 | 预期 |
 * |---|---|---|---|
 * | Q-1 | 悬浮导航磁贴（2026-11-07 用户要求上提到快捷面） | 开 / 关两态都可点 | on 类与 aria-pressed 跟随 |
 * | Q-2 | 同一真源 | 磁贴直写壳偏好 floatingNav（不另设副本） | prefs.floatingNav 翻转 |
 * | Q-3 | 即时生效 | ref 是响应式真源，ShellFloatingNav 立刻读 | 写后立即可见 |
 * | Q-4 | 主题磁贴仍走 settings store | 不因新增磁贴改道 | saveSettings 收到 ui 组 |
 * | Q-5 | 关闭面板 | 面板头按钮收面 | quickSettingsOpen 置 false |
 * | Q-6 | 应用悬浮球磁贴（2026-11-27 注册式投影） | 内容按 manifest `contributes.globalOverlay` 声明投影，壳不写死应用词汇 | 图标 / 标题来自声明；无 title 回退应用名 |
 * | Q-7 | 同一真源 | 点击只走 useShellOverlays.setEnabled（与设置页机制行 / ShellOverlayHost 同源） | setEnabled 收到翻转值；组件不直写 prefs.overlayEnabled |
 * | Q-8 | fail-visible | 无注册浮层（activeEntry 空）时磁贴不渲染 | 磁贴不存在，壳 4 项索引不变 |
 * | 锁 | 防写死（Seam 3） | 快捷面板磁贴内容禁止应用词汇字面量 | 源码无 com.wasmnest.* / assistant / nest |
 */
import { describe, it, expect, beforeEach, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { computed, ref } from 'vue'
import { readFileSync } from 'node:fs'
import type { Ref } from 'vue'

/** useShellOverlays 投影条目的最小夹具形状（与 ShellOverlayEntry 同构子集） */
interface OverlayEntryFixture {
  appId: string
  appName: string
  declaration: { id: string; title?: string; glyph?: string; order?: number }
  prefKey: string
}

const prefs = ref<{
  floatingNav?: boolean
  floatingNavPos?: { x: number; y: number }
  overlayEnabled?: Record<string, boolean>
}>({
  floatingNav: false,
  floatingNavPos: { x: 0.5, y: 1 },
})
const quickSettingsOpen = ref(true)
const saveSettings = vi.fn(async () => {})

// 注册投影夹具：默认无注册浮层（activeEntry=null），既有 4 磁贴用例索引不变
const overlayActiveEntry = ref<OverlayEntryFixture | null>(null)
const overlayEnabled = ref(false)
const overlaySetEnabled = vi.fn((value: boolean) => {
  overlayEnabled.value = value
})

const uiSettings = { theme: 'light', animations_enabled: true }
const networkSettings = { prevent_sleep: false }
const settings = { ui: uiSettings, network: networkSettings }

vi.mock('vue-i18n', async (importOriginal) => {
  const actual = await importOriginal<typeof import('vue-i18n')>()
  return { ...actual, useI18n: () => ({ t: (key: string) => key }) }
})
vi.mock('@/stores/settings', () => ({
  useSettingsStore: () => ({ settings, saveSettings }),
}))
vi.mock('@/composables/useTheme', () => ({
  useTheme: () => ({
    isSystemDark: ref(false),
    // 组件统一经 useTheme().isDark 判深浅（与 currentThemeIsDark 同判据）
    isDark: computed(() => settings.ui.theme === 'dark'),
  }),
}))
vi.mock('@/shell/composables/useShellState', () => ({
  useShellState: () => ({ quickSettingsOpen }),
}))
vi.mock('@/shell/composables/useShellSettings', () => ({
  useShellSettings: () => ({ prefs }),
}))
vi.mock('@/shell/composables/useShellOverlays', () => ({
  useShellOverlays: () => ({
    activeEntry: overlayActiveEntry,
    enabled: overlayEnabled,
    setEnabled: overlaySetEnabled,
  }),
}))

import ShellQuickSettings from '@/shell/components/ShellQuickSettings.vue'

/** 按 aria-pressed 找磁贴：顺序 = 主题 / 动画 / 防休眠 / 悬浮导航（+ 注册投影的悬浮球） */
function tileAt(wrapper: ReturnType<typeof mount>, index: number) {
  return wrapper.findAll('button.tile')[index]
}

function overlayTile(wrapper: ReturnType<typeof mount>) {
  return wrapper.find('[data-testid="quick-settings-overlay-tile"]')
}

beforeEach(() => {
  prefs.value = { floatingNav: false, floatingNavPos: { x: 0.5, y: 1 } }
  quickSettingsOpen.value = true
  settings.ui.theme = 'light'
  settings.ui.animations_enabled = true
  settings.network.prevent_sleep = false
  saveSettings.mockClear()
  overlayActiveEntry.value = null
  overlayEnabled.value = false
  overlaySetEnabled.mockClear()
})

describe('Q-1/Q-2 悬浮导航磁贴', () => {
  it('默认关：无 on 类、aria-pressed=false', () => {
    const wrapper = mount(ShellQuickSettings)
    const nav = tileAt(wrapper, 3)
    expect(nav.classes()).not.toContain('on')
    expect(nav.attributes('aria-pressed')).toBe('false')
  })

  it('点击后直写壳偏好 floatingNav=true（on 类与 aria-pressed 跟随）', async () => {
    const wrapper = mount(ShellQuickSettings)
    await tileAt(wrapper, 3).trigger('click')
    expect(prefs.value.floatingNav).toBe(true)
    expect(tileAt(wrapper, 3).classes()).toContain('on')
    expect(tileAt(wrapper, 3).attributes('aria-pressed')).toBe('true')
    // 壳偏好不经 settings store（写穿在 useShellSettings 的 watch 里）
    expect(saveSettings).not.toHaveBeenCalled()
  })

  it('偏好已是开：再点置 false（不新增字段副本）', async () => {
    prefs.value = { ...prefs.value, floatingNav: true }
    const wrapper = mount(ShellQuickSettings)
    await tileAt(wrapper, 3).trigger('click')
    expect(prefs.value.floatingNav).toBe(false)
    expect(Object.keys(prefs.value).sort()).toEqual(['floatingNav', 'floatingNavPos'])
  })
})

describe('Q-4/Q-5 既有磁贴与收面不受影响', () => {
  it('主题磁贴仍回传 ui 分组', async () => {
    const wrapper = mount(ShellQuickSettings)
    await tileAt(wrapper, 0).trigger('click')
    expect(settings.ui.theme).toBe('dark')
    // 只回传改动的字段（saveSettings 深合并补齐其余 ui 字段）
    expect(saveSettings).toHaveBeenCalledWith({ ui: { theme: 'dark' } })
  })

  it('关闭按钮把 quickSettingsOpen 置 false', async () => {
    const wrapper = mount(ShellQuickSettings)
    await wrapper.find('.panel-h button').trigger('click')
    expect(quickSettingsOpen.value).toBe(false)
  })
})

describe('Q-6/Q-7/Q-8 应用悬浮球磁贴（注册投影）', () => {
  it('Q-8 默认无注册浮层：磁贴不渲染，壳 4 项索引不变', () => {
    const wrapper = mount(ShellQuickSettings)
    expect(overlayTile(wrapper).exists()).toBe(false)
    expect(wrapper.findAll('button.tile')).toHaveLength(4)
  })

  it('Q-6 有注册浮层：按声明投影渲染（title/glyph 来自声明，态随 enabled）', () => {
    overlayActiveEntry.value = {
      appId: 'com.example.demo',
      appName: 'Demo App',
      declaration: { id: 'ball', title: 'Demo Ball', glyph: 'ai', order: 100 },
      prefKey: 'com.example.demo/ball',
    }
    overlayEnabled.value = true
    const wrapper = mount(ShellQuickSettings)
    const tile = overlayTile(wrapper)
    expect(tile.exists()).toBe(true)
    expect(tile.text()).toContain('Demo Ball')
    expect(tile.classes()).toContain('on')
    expect(tile.attributes('aria-pressed')).toBe('true')
    expect(overlayTile(wrapper).find('svg').exists()).toBe(true)
  })

  it('Q-6 声明无 title：回退应用名（仍不出现壳内应用词汇）', () => {
    overlayActiveEntry.value = {
      appId: 'com.example.demo',
      appName: 'Demo App',
      declaration: { id: 'ball', glyph: 'ai', order: 100 },
      prefKey: 'com.example.demo/ball',
    }
    const wrapper = mount(ShellQuickSettings)
    expect(overlayTile(wrapper).text()).toContain('Demo App')
    expect(overlayTile(wrapper).attributes('aria-pressed')).toBe('false')
  })

  it('Q-7 点击只走 setEnabled（与设置页 / 装载点同一真源），组件不直写 prefs', async () => {
    overlayActiveEntry.value = {
      appId: 'com.example.demo',
      appName: 'Demo App',
      declaration: { id: 'ball', title: 'Demo Ball', glyph: 'ai', order: 100 },
      prefKey: 'com.example.demo/ball',
    }
    const wrapper = mount(ShellQuickSettings)
    await overlayTile(wrapper).trigger('click')
    expect(overlaySetEnabled).toHaveBeenCalledTimes(1)
    expect(overlaySetEnabled).toHaveBeenCalledWith(true)
    expect(overlayEnabled.value).toBe(true)
    // 开关写穿在 useShellOverlays（壳偏好 overlayEnabled），组件本身不碰 prefs
    expect(prefs.value.overlayEnabled).toBeUndefined()
    expect(saveSettings).not.toHaveBeenCalled()
  })
})

describe('锁：快捷面板磁贴只来自注册投影（防写死，Seam 3）', () => {
  const QUICK = 'src/shell/components/ShellQuickSettings.vue'
  const read = (path: string): string => readFileSync(path, 'utf-8')

  it('组件源码不得出现应用 id / 应用名字面量', () => {
    const src = read(QUICK)
    expect(src, '磁贴内容必须投影自 manifest 声明，禁止写死应用 id').not.toMatch(
      /com\.wasmnest\./i,
    )
    expect(src, '禁止写死 assistant 应用名').not.toMatch(/\bassistant\b/i)
    expect(src, '禁止写死 Nest 应用名').not.toMatch(/\bnest\b/i)
  })
})
