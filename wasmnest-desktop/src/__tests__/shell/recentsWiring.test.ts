import { beforeEach, afterEach, describe, expect, it, vi } from 'vitest'
import { mount, flushPromises, type VueWrapper } from '@vue/test-utils'
import { nextTick, onMounted, ref } from 'vue'
import type { Ref } from 'vue'
import { existsSync, readFileSync } from 'node:fs'

/**
 * 多任务接线锁（2026-10-17 用户裁决的回归锁）——挂载行为断言
 *
 * 需求演进：
 * - 主屏**不再**展示「正在运行」区域；
 * - 打开过 / 后台运行的应用由**标题栏导航区的「多任务」入口**承载（紧贴「返回」右侧），
 *   形态是**全屏切换层**（安卓 recents：虚化背景 + 运行中应用的大卡片），不是小浮层面板。
 *
 * 这类改动的典型失败形态是「三处只改了两处」：组件写了但工具栏没入口 / 入口点了没层
 * 可开 / 主屏卡片带忘了删 / 全屏层被壳根的 overflow 裁成小窗——界面看起来正常，功能
 * 其实半截。
 *
 * 改造说明（issue #23 / codemap §8.1 首批，#12 样板）：原锁 81 处 `toContain` 逐调用点
 * 逐函数名点名（`:style="bandStyle"`、`state.toggleRecents()`、SVG path 源码……），
 * 合法重排装配顺序 / 重命名局部变量 / 改文案即红。现收敛为：
 * - 装配语义全部改挂载行为断言：主屏无运行区（ShellHome）、工具栏入口与导航顺序
 *   （ShellToolbar）、全屏层开合与动作转发（ShellTaskSwitcher）、图标接线
 *   （ShellIcon / ShellAppTile，经 appIcons 真实解析链）；
 * - **多任务开关状态收敛**以联合挂载证明：工具栏入口与全屏层共享 useShellState 的
 *   同一 `recentsOpen`，点入口 → 层开、关层 → 入口态跟随（不再逐函数名点名）；
 * - 装配点只留 **1 条轻量接线锁**（ShellHost 模板真的挂 `<ShellTaskSwitcher />`，
 *   同 shellExtensionWiring 口径：组件测试全绿而装配缺失的场景无运行时覆盖）；
 * - 退役面（ShellRecentsPanel 小浮层 / ShellCommandPalette 命令面板）保留 fail-visible
 *   存在性扫描（退役面纪律：回接即违规）；
 * - 卡片尺寸 / 几何的纯函数面由 recentsLayout.test.ts 承载（方向 / 常量 / 轨道），
 *   组件侧只断言解算结果真的注入 DOM（末行居中、溢出滚动）。
 */

const mocks = vi.hoisted(() => ({
  /** 壳状态共享桩：工具栏 / 全屏层 / 主屏挂同一份（状态收敛的载体） */
  state: null as unknown as Record<string, unknown>,
  appsStore: null as unknown as Record<string, unknown>,
  /** 挂载层 API 桩：飞行落地后把实例交给最终容器（槽 / 卡片） */
  returnAppSurfaceToSlot: vi.fn(() => true),
  /** 挂载层 API 桩：层开合时槽内实例的视觉淡出 / 恢复 */
  veilAppSurfaceSlot: vi.fn(),
  hasAppSurface: vi.fn((_appId: string) => true),
  /** 缩放飞行桩：同步落地（回调立刻执行），测试只关心「谁飞、落地交给谁」 */
  flyAppSurfaceToPreview: vi.fn((_appId: string, _box: unknown, onArrive?: () => void) => {
    onArrive?.()
    return true
  }),
  flyAppSurfaceToSlot: vi.fn((_appId: string, onArrive?: () => void) => {
    onArrive?.()
    return true
  }),
  detachAppBundle: vi.fn((_appId: string) => true),
}))

vi.mock('@/shell/composables/useShellState', () => ({
  useShellState: () => mocks.state,
}))

vi.mock('@/shell/mount/useAppMount', () => ({
  returnAppSurfaceToSlot: mocks.returnAppSurfaceToSlot,
  veilAppSurfaceSlot: mocks.veilAppSurfaceSlot,
  hasAppSurface: mocks.hasAppSurface,
  flyAppSurfaceToPreview: mocks.flyAppSurfaceToPreview,
  flyAppSurfaceToSlot: mocks.flyAppSurfaceToSlot,
  detachAppBundle: mocks.detachAppBundle,
  presentAppSurfaceInPreview: vi.fn(() => false),
  fitAppSurfacePreview: vi.fn(() => false),
  leaveAppSurfacePreview: vi.fn(() => false),
  // 应用区比例（卡片形状来源）：返回 0 = 还没量到 → 组件回默认 16:10
  appViewportAspect: vi.fn(() => 0),
}))

vi.mock('@/shell/composables/useShellApps', async () => {
  // isServiceKind 用真实口径（AGENTS §2：basic-service / internal-business 不产多任务卡）
  const isServiceKind = (kind?: string) => kind === 'basic-service' || kind === 'internal-business'
  return { useShellApps: () => mocks.appsStore, isServiceKind }
})

vi.mock('@/shell/composables/appIcons', () => ({
  appIconUrl: vi.fn(),
  cachedAppIconUrl: vi.fn(() => undefined),
  clearAppIconCache: vi.fn(),
}))

vi.mock('@/stores/settings', () => ({
  useSettingsStore: () => ({ settings: { ui: { theme: 'dark' } }, saveSettings: vi.fn() }),
}))

vi.mock('@/composables/useTheme', () => ({
  useTheme: () => ({
    isSystemDark: ref(false),
    // 组件统一经 useTheme().isDark 判深浅（与 currentThemeIsDark 同判据）
    isDark: ref(true),
  }),
}))

vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => null }))

vi.mock('vue-i18n', async (importOriginal) => {
  const actual = await importOriginal<typeof import('vue-i18n')>()
  return { ...actual, useI18n: () => ({ t: (key: string) => key }) }
})

import ShellHome from '@/shell/components/ShellHome.vue'
import ShellToolbar from '@/shell/components/ShellToolbar.vue'
import ShellTaskSwitcher from '@/shell/components/ShellTaskSwitcher.vue'
import ShellIcon from '@/shell/components/ShellIcon.vue'
import ShellAppTile from '@/shell/components/ShellAppTile.vue'
import { appIconUrl } from '@/shell/composables/appIcons'
import type { ShellAppEntry } from '@/shell/composables/useShellApps'

const HOME = 'src/shell/components/ShellHome.vue'
const TOOLBAR = 'src/shell/components/ShellToolbar.vue'
const HOST = 'src/shell/ShellHost.vue'

/** 去注释（注释里提到被删除的类名 / key 不算真实用法）——仅退役面扫描使用 */
function stripComments(src: string): string {
  return src
    .replace(/<!--[\s\S]*?-->/g, '')
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .replace(/^\s*\/\/.*$/gm, '')
}

/** 投影条目夹具（只给多任务 / 主屏消费的字段，其余无关者置缺省） */
function entry(overrides: Partial<ShellAppEntry>): ShellAppEntry {
  return {
    id: 'com.wasmnest.test.app',
    pluginId: 'com.wasmnest.test.app',
    name: 'App',
    version: '1.0.0',
    icon: 'grid',
    tone: 'system',
    state: 'dormant',
    pluginState: 'loaded',
    source: 'builtin',
    permissions: [],
    enabled: true,
    autostart: false,
    ...overrides,
  } as ShellAppEntry
}

const box = <T>(v: T) => ({ value: v }) as { value: T }

/** 后台卡 key → 标题（i18n mock 返回 key，标题用假名好断言） */
const cardTitleOf = (key: string) => (key.startsWith('app:') ? '后台应用甲' : '系统设置页')

beforeEach(() => {
  mocks.state = {
    screen: ref('home'),
    activeCard: ref(null as string | null),
    cards: ref([] as string[]),
    recentsOpen: ref(false),
    panelOpen: ref(false),
    quickSettingsOpen: ref(false),
    dialog: ref(null),
    ctxMenu: ref(null),
    homeQ: ref(''),
    notifCountTotal: ref(0),
    notifPulse: ref(0),
    cardTitleOf,
    hasAppSession: () => false,
    openApp: vi.fn(),
    openSys: vi.fn(),
    goBack: vi.fn(),
    canGoBack: ref(false),
    goHome: vi.fn(),
    toggleRecents: vi.fn(),
    toggleQuickSettings: vi.fn(),
    activateCard: vi.fn(),
    closeCard: vi.fn(),
    stopAllCards: vi.fn(),
  }
  mocks.appsStore = {
    plugins: ref([] as ShellAppEntry[]),
    displayStates: ref({} as Record<string, string>),
    tones: ref({} as Record<string, string>),
    appOf: () => undefined,
    isActivating: () => false,
  }
  vi.mocked(appIconUrl).mockReset()
  deferredAtMount.length = 0
  mocks.returnAppSurfaceToSlot.mockClear()
  mocks.veilAppSurfaceSlot.mockClear()
  mocks.hasAppSurface.mockReset().mockReturnValue(true)
  mocks.flyAppSurfaceToPreview.mockClear()
  mocks.flyAppSurfaceToSlot.mockClear()
  mocks.detachAppBundle.mockClear()
})

afterEach(() => {
  // 卸载组件（而不是只清 body）：层有入场节奏计时器，卸载路径负责清掉
  switcherWrap?.unmount()
  switcherWrap = null
  document.body.innerHTML = ''
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
  document.documentElement.removeAttribute('style')
})

// ==================== 被测组件的挂载器 ====================

const TILE_STUB = {
  props: ['icon', 'pluginId', 'iconFile', 'tone', 'size'],
  template:
    '<span class="tile-stub" :data-plugin-id="pluginId ?? \'\'" :data-icon-file="iconFile ?? \'\'"></span>',
}
/** 卡片桩**挂载那一刻**看到的 `deferred`（首帧就要对，见 `markOrigin`） */
const deferredAtMount: Array<[string, boolean]> = []
const PREVIEW_STUB = {
  props: ['appId', 'icon', 'iconFile', 'tone', 'deferred'],
  template:
    '<div class="surface-stub" :data-app-id="appId" :data-deferred="deferred ? \'true\' : \'false\'"><div class="app-live-surface"></div></div>',
  setup(props: { appId: string; deferred?: boolean }) {
    onMounted(() => deferredAtMount.push([props.appId, props.deferred === true]))
    return {}
  },
}

function mountHome() {
  return mount(ShellHome, {
    global: { stubs: { ShellAppTile: TILE_STUB, ShellIcon: true } },
    attachTo: document.body,
  })
}

function mountToolbar() {
  return mount(ShellToolbar, { attachTo: document.body })
}

/** 全屏层 Teleport 到 body：统一从 document.body 查（找不到即失败） */
function q(selector: string): HTMLElement {
  const node = document.body.querySelector(selector)
  expect(node, `找不到 ${selector}（全屏层没渲染？）`).toBeTruthy()
  return node as HTMLElement
}

/** 全屏层组件实例：卸载时必须走 unmount（清掉入场节奏计时器等句柄） */
let switcherWrap: VueWrapper | null = null

function mountSwitcher() {
  const wrapper = mount(ShellTaskSwitcher, {
    global: { stubs: { ShellAppTile: TILE_STUB, AppSurfaceTile: PREVIEW_STUB } },
    attachTo: document.body,
  })
  switcherWrap = wrapper
  return wrapper
}

/** 在真实 DOM 上派发点击（冒泡给根节点的委托处理器） */
async function click(selector: string): Promise<void> {
  q(selector).dispatchEvent(new MouseEvent('click', { bubbles: true }))
  await nextTick()
}

/** 壳的动效 token（测试环境不加载 shell.css）：给了才有「逐帧淡出」，否则直接收 */
function setMotionTokens(): void {
  document.documentElement.style.setProperty('--motion-duration-fast', '130ms')
  document.documentElement.style.setProperty('--motion-ease', 'cubic-bezier(0.23, 1, 0.32, 1)')
}

/**
 * 逐帧驱动（层的淡入淡出由 `layerFade` 逐帧写 opacity）：接管 rAF 与 performance.now，
 * `frame(ms)` 推进一帧并执行当帧回调。afterEach 统一还原。
 */
function stubFrames(): { frame: (ms?: number) => void } {
  let nextId = 1
  let clock = 0
  const pending = new Map<number, FrameRequestCallback>()
  vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
    const id = nextId++
    pending.set(id, cb)
    return id
  })
  vi.stubGlobal('cancelAnimationFrame', (id: number) => {
    pending.delete(id)
  })
  vi.spyOn(performance, 'now').mockImplementation(() => clock)
  return {
    frame: (ms = 16) => {
      clock += ms
      const due = [...pending.values()]
      pending.clear()
      for (const cb of due) cb(clock)
    },
  }
}

// ==================== 主屏 ====================

describe('主屏不再展示运行区（挂载行为）', () => {
  it('后台有卡也不在主屏铺开：运行面只在多任务全屏层，主屏只留应用/服务/系统网格', () => {
    mocks.state.cards.value = ['app:com.wasmnest.test.app', 'sys:settings']
    mocks.appsStore.plugins.value = [
      entry({ id: 'com.wasmnest.test.app', pluginId: 'com.wasmnest.test.app', name: 'DemoApp' }),
    ]

    const wrapper = mountHome()

    // 反例守卫：主屏网格还在（别把主屏删空）
    expect(wrapper.text()).toContain('shell.home.appsTitle')
    expect(wrapper.text()).toContain('DemoApp')
    expect(wrapper.text()).toContain('shell.home.sysTitle')
    // 运行区不在：后台卡的标题与多任务层的标题都不出现在主屏
    expect(wrapper.text()).not.toContain('后台应用甲')
    expect(wrapper.text()).not.toContain('系统设置页')
    expect(wrapper.text()).not.toContain('shell.recents.title')
  })

  it('主屏应用图块拿到应用 id（图标还原为应用自带那张，不是哈希 glyph）', () => {
    mocks.appsStore.plugins.value = [
      entry({ id: 'com.wasmnest.test.app', pluginId: 'com.wasmnest.test.app', name: 'DemoApp' }),
    ]

    const wrapper = mountHome()

    const tile = wrapper.find('.tile-stub')
    expect(tile.exists()).toBe(true)
    expect(tile.attributes('data-plugin-id')).toBe('com.wasmnest.test.app')
  })
})

// ==================== 工具栏多任务入口 ====================

describe('标题栏多任务入口（导航区，紧贴「返回」右侧）', () => {
  it('导航区顺序 = 返回 → 多任务 → 主屏，入口有 recents 图标', () => {
    const wrapper = mountToolbar()

    const nav = wrapper.find('nav[aria-label="导航"]')
    expect(nav.exists()).toBe(true)
    const labels = nav.findAll('button').map((b) => b.attributes('aria-label'))
    expect(labels).toEqual(['shell.nav.back', 'shell.nav.tasksTitle', 'shell.nav.home'])
    // 入口用 recents 图标（移动端多任务同视觉）
    expect(nav.findAll('button')[1]!.find('svg').exists()).toBe(true)
  })

  it('入口是共享状态的开合器：点击走 useShellState.toggleRecents，不持本地开关', async () => {
    const wrapper = mountToolbar()

    await wrapper.findAll('nav button')[1]!.trigger('click')

    expect(mocks.state.toggleRecents).toHaveBeenCalledTimes(1)
  })

  it('有后台应用时入口显示数量徽标，无卡时不显示', async () => {
    mountToolbar()
    expect(q('nav[aria-label="导航"]').querySelector('.tb-n')).toBeNull()

    mocks.state.cards.value = ['app:a', 'app:b']
    await nextTick()

    const badge = q('nav[aria-label="导航"]').querySelector('.tb-n')
    expect(badge?.textContent?.trim()).toBe('2')
  })
})

// ==================== 状态收敛 + 全屏层（联合挂载） ====================

describe('多任务开关状态收敛在 useShellState（工具栏 ↔ 全屏层共享同一 ref）', () => {
  /** toggleRecents 的真实语义（useShellState.test.ts 已单测全量互斥；这里只取翻转） */
  function shareRealToggle(): void {
    mocks.state.toggleRecents = (open?: boolean) => {
      const r = mocks.state.recentsOpen as Ref<boolean>
      r.value = open ?? !r.value
    }
  }

  it('点工具栏入口 → 全屏层以 dialog 形态出现在 body；关层 → 入口态跟随回弹', async () => {
    shareRealToggle()
    const toolbar = mountToolbar()
    mountSwitcher()
    expect(document.body.querySelector('.ts-root')).toBeNull()

    // 入口开层
    await toolbar.findAll('nav button')[1]!.trigger('click')
    await nextTick()
    const layer = q('.ts-root')
    expect(layer.getAttribute('role')).toBe('dialog')
    expect(layer.getAttribute('aria-modal')).toBe('true')
    // 入口 on 态（同一 ref 驱动）
    const tasksBtn = toolbar.findAll('nav button')[1]!
    expect(tasksBtn.classes()).toContain('on')

    // 层内关闭 → 层收 + 入口态回弹（同一 ref，两处消费）
    await click('.ts-close')
    await nextTick()
    expect(document.body.querySelector('.ts-root')).toBeNull()
    expect(tasksBtn.classes()).not.toContain('on')
  })

  it('全屏层动作走唯一实现：单关 / 全关 / 激活分别转发 closeCard / stopAllCards / activateCard', async () => {
    mocks.state.recentsOpen.value = true
    mocks.state.cards.value = ['app:com.wasmnest.test.app']
    mocks.appsStore.appOf = vi.fn(() =>
      entry({ id: 'com.wasmnest.test.app', pluginId: 'com.wasmnest.test.app', name: 'DemoApp' }),
    )
    mountSwitcher()

    // 单关：只移除这一张，全屏层留下
    await click('.ts-card-x')
    expect(mocks.state.closeCard).toHaveBeenCalledWith('app:com.wasmnest.test.app')
    // 全关：头部「全部关闭」一键清场
    await click('.shell-mini.danger')
    expect(mocks.state.stopAllCards).toHaveBeenCalledTimes(1)
    // 激活：点卡片本体切回应用
    await click('.ts-card-main')
    expect(mocks.state.activateCard).toHaveBeenCalledWith('app:com.wasmnest.test.app')
    // 反例守卫：层没有自己拼路由 / 直调生命周期命令（那些是 useShellState 的职责）
    expect(mocks.state.openApp).not.toHaveBeenCalled()
    expect(mocks.state.goHome).not.toHaveBeenCalled()
  })

  it('Esc 收起全屏层（模态层的键盘退出）', async () => {
    mocks.state.recentsOpen.value = true
    mocks.state.cards.value = ['sys:settings']
    mountSwitcher()
    expect(q('.ts-root')).toBeTruthy()

    q('.ts-root').dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))
    await nextTick()

    expect((mocks.state.recentsOpen as Ref<boolean>).value).toBe(false)
    expect(document.body.querySelector('.ts-root')).toBeNull()
  })
})

// ==================== 全屏层卡片形态（信息条 / 预览面 / 末行居中） ====================

describe('全屏层卡片装配（挂载 DOM 断言）', () => {
  it('信息条在缩略区之前且以应用图标打头；app 卡缩略区挂应用预览面、系统页卡保持 glyph', () => {
    mocks.state.recentsOpen.value = true
    mocks.state.cards.value = ['app:com.wasmnest.test.app', 'sys:settings']
    mocks.appsStore.appOf = vi.fn(() =>
      entry({
        id: 'com.wasmnest.test.app',
        pluginId: 'com.wasmnest.test.app',
        name: 'DemoApp',
        iconFile: 'icon.svg',
      }),
    )
    mountSwitcher()

    const cards = Array.from(document.body.querySelectorAll('.ts-card'))
    expect(cards).toHaveLength(2)
    const [appCard, sysCard] = cards

    // 信息条在缩略区之前，且第一个视觉元素是应用图标
    expect(appCard!.children[0]!.classList.contains('ts-meta')).toBe(true)
    expect(appCard!.children[1]!.classList.contains('ts-thumb')).toBe(true)
    expect(appCard!.querySelector('.ts-meta .tile-stub')).toBeTruthy()
    expect(appCard!.querySelector('.ts-meta .tile-stub')!.getAttribute('data-plugin-id')).toBe(
      'com.wasmnest.test.app',
    )
    // app 卡缩略区：真实实例容器（2026-10-30 起不再挂应用自绘预览面）
    const surface = appCard!.querySelector('.surface-stub')
    expect(surface?.getAttribute('data-app-id')).toBe('com.wasmnest.test.app')
    // 系统页卡没有实例：保持 glyph 分支，不塞实例容器
    expect(sysCard!.querySelector('.ts-thumb .glyph-box')).toBeTruthy()
    expect(sysCard!.querySelector('.surface-stub')).toBeNull()
  })

  it('预览容器不在打开按钮内部（单一覆盖层动作，避免嵌套交互元素）', () => {
    mocks.state.recentsOpen.value = true
    mocks.state.cards.value = ['app:com.wasmnest.test.app']
    mocks.appsStore.appOf = vi.fn(() =>
      entry({ id: 'com.wasmnest.test.app', pluginId: 'com.wasmnest.test.app', name: 'DemoApp' }),
    )
    mountSwitcher()

    const card = q('.ts-card')
    const openBtn = card.querySelector<HTMLButtonElement>('button.ts-card-main')
    expect(openBtn, '唯一打开动作按钮在场').toBeTruthy()
    // 打开按钮必须是自闭合空按钮：视觉层（预览面 / 信息条 / 缩略区）都不得嵌进去
    expect(openBtn!.childElementCount).toBe(0)
    expect(openBtn!.querySelector('.surface-stub, .ts-thumb, .ts-meta')).toBeNull()
  })

  it('点卡切到别的应用：目标实例从自己的卡缩放飞回挂载槽，落地后交给槽', async () => {
    mocks.state.recentsOpen.value = true
    mocks.state.cards.value = ['app:a', 'app:b']
    mocks.state.activeCard.value = 'app:a'
    mocks.appsStore.appOf = vi.fn((id: string) =>
      entry({ id, pluginId: id, name: id, icon: 'grid' }),
    )
    // 真实 activateCard 语义：切 activeCard + 收层
    mocks.state.activateCard = vi.fn((key: string) => {
      ;(mocks.state.activeCard as Ref<string | null>).value = key
      ;(mocks.state.recentsOpen as Ref<boolean>).value = false
    })
    mountSwitcher()

    const mains = document.body.querySelectorAll<HTMLButtonElement>('.ts-card-main')
    expect(mains).toHaveLength(2)
    mains[1]!.dispatchEvent(new MouseEvent('click', { bubbles: true }))
    await nextTick()

    expect(mocks.state.activateCard).toHaveBeenCalledWith('app:b')
    expect(mocks.flyAppSurfaceToSlot).toHaveBeenCalledWith('b', expect.any(Function))
    expect(mocks.flyAppSurfaceToSlot, '原前台页留在卡里随层淡出').not.toHaveBeenCalledWith(
      'a',
      expect.anything(),
    )
    expect(mocks.returnAppSurfaceToSlot).toHaveBeenCalledWith('b')
    expect(mocks.returnAppSurfaceToSlot).not.toHaveBeenCalledWith('a')
  })

  it('层入场：前台实例原地缩放到卡片位置（deferred），全程不搬进卡片', async () => {
    mocks.state.recentsOpen.value = false
    mocks.state.cards.value = ['app:a', 'sys:x']
    mocks.state.activeCard.value = 'app:a'
    mocks.appsStore.appOf = vi.fn((id: string) => entry({ id, pluginId: id, name: id }))
    mountSwitcher()
    await nextTick()

    mocks.state.recentsOpen.value = true
    await nextTick()

    const surface = document.body.querySelector('.surface-stub')!
    expect(surface.getAttribute('data-deferred'), '前台卡暂缓接手，等飞行落地').toBe('true')

    // 飞行落点 = 卡片缩略区的实测矩形（happy-dom 不做布局，手工给）
    const box = surface.querySelector<HTMLElement>('.app-live-surface')!
    box.getBoundingClientRect = () =>
      ({ left: 100, top: 50, width: 640, height: 400 }) as DOMRect

    // 层淡入在两次 rAF 后才起跑，飞行与它同帧
    await new Promise<void>((resolve) =>
      requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
    )
    await nextTick()

    expect(mocks.flyAppSurfaceToPreview).toHaveBeenCalledWith(
      'a',
      { left: 100, top: 50, width: 640, height: 400 },
      expect.any(Function),
    )
    expect(
      surface.getAttribute('data-deferred'),
      '落地后实例仍停在槽里（卡片位置）：搬进卡片会让缩略区空白几帧',
    ).toBe('true')
  })

  it('前台卡在**首帧**就是 deferred：晚一拍设置，卡片会把还在槽里的前台实例搬走', async () => {
    mocks.state.recentsOpen.value = false
    mocks.state.cards.value = ['app:a', 'app:b']
    mocks.state.activeCard.value = 'app:a'
    mocks.appsStore.appOf = vi.fn((id: string) => entry({ id, pluginId: id, name: id }))
    mountSwitcher()
    await nextTick()

    mocks.state.recentsOpen.value = true
    await nextTick()

    // 回归（2026-12-13 实机录屏）：前台标记若等 post watcher 才设，首帧挂载的卡片
    // `deferred=false`，`onMounted` 就把前台实例搬进缩略区——整页在入场准备期间消失，
    // 之后卡片里只剩品牌占位。卡片带量过尺寸之后（第二次起打开）每次都中招。
    expect(deferredAtMount, '首帧挂载时前台卡就要暂缓接手').toContainEqual(['a', true])
    expect(deferredAtMount).toContainEqual(['b', false])
  })

  it('槽里没有卡片的实例（服务型应用 / 主屏）：开层时与层同节奏淡出，收起时恢复', async () => {
    mocks.state.recentsOpen.value = false
    mocks.state.cards.value = ['app:a']
    mocks.state.activeCard.value = null
    mocks.appsStore.appOf = vi.fn((id: string) => entry({ id, pluginId: id, name: id }))
    mountSwitcher()
    await nextTick()

    mocks.state.recentsOpen.value = true
    await nextTick()
    expect(mocks.veilAppSurfaceSlot).toHaveBeenLastCalledWith(true)

    mocks.state.recentsOpen.value = false
    await nextTick()
    expect(mocks.veilAppSurfaceSlot).toHaveBeenLastCalledWith(false)
  })

  it('服务型应用（没有卡）收起：不飞、不抬槽，交给 veil 恢复和层淡出让位', async () => {
    mocks.state.recentsOpen.value = false
    mocks.state.cards.value = []
    mocks.state.activeCard.value = 'app:svc'
    mocks.appsStore.appOf = vi.fn((id: string) => entry({ id, pluginId: id, name: id }))
    mountSwitcher()
    await nextTick()

    mocks.state.recentsOpen.value = true
    await nextTick()
    expect(mocks.veilAppSurfaceSlot).toHaveBeenLastCalledWith(true)

    mocks.state.recentsOpen.value = false
    await nextTick()
    expect(mocks.veilAppSurfaceSlot).toHaveBeenLastCalledWith(false)
    expect(mocks.flyAppSurfaceToSlot, '没有卡的服务型应用不走飞行').not.toHaveBeenCalled()
  })

  it('有卡片的前台应用：实例飞进自己的卡，槽里不留东西（不再走槽内淡出）', async () => {
    mocks.state.recentsOpen.value = false
    mocks.state.cards.value = ['app:a']
    mocks.state.activeCard.value = 'app:a'
    mocks.appsStore.appOf = vi.fn((id: string) => entry({ id, pluginId: id, name: id }))
    mountSwitcher()
    await nextTick()

    mocks.state.recentsOpen.value = true
    await nextTick()

    expect(mocks.veilAppSurfaceSlot).not.toHaveBeenCalledWith(true)
  })

  it('「运行中」不再用 chip 重复（后台卡默认就是在跑）；异常态仍提示', async () => {
    mocks.state.recentsOpen.value = true
    mocks.state.cards.value = ['app:com.wasmnest.test.app']
    mocks.appsStore.appOf = vi.fn(() =>
      entry({ id: 'com.wasmnest.test.app', pluginId: 'com.wasmnest.test.app', name: 'DemoApp' }),
    )

    // running：无 chip
    mocks.appsStore.displayStates.value = { 'com.wasmnest.test.app': 'running' }
    const running = mountSwitcher()
    expect(document.body.querySelector('.ts-card .shell-chip')).toBeNull()
    running.unmount()
    document.body.innerHTML = ''

    // 降级：chip 在场（需要用户注意的状态才显示）
    mocks.appsStore.displayStates.value = { 'com.wasmnest.test.app': 'degraded' }
    mountSwitcher()
    expect(document.body.querySelector('.ts-card .shell-chip')).toBeTruthy()
  })

  it('卡宽解算真的注入 DOM：末行不满 3 张显式居中（6 半轨），超过 2 行整带滚动', () => {
    mocks.state.recentsOpen.value = true
    // 7 张 = 2 整行 + 末行 1 张（正中，行 3 列 3 起跨 2 轨）+ 超过 2 行 → is-scrolling
    mocks.state.cards.value = Array.from({ length: 7 }, (_, i) => `app:a${i}`)
    mountSwitcher()

    const band = q('.ts-cards')
    expect(band.classList.contains('is-scrolling')).toBe(true)
    const cards = Array.from(document.body.querySelectorAll('.ts-card'))
    // 整行满 3 张交给 CSS 自动排布（不写行列）
    expect(cards[0]!.style.gridColumn).toBe('')
    // 末行单卡由 recentsCardPlacement 注入显式位置（正中）
    expect(cards[6]!.style.gridColumn).toBe('3 / span 2')
    expect(cards[6]!.style.gridRow).toBe('3')
  })
})

// ==================== 收起时的实例去向 ====================

describe('多任务收起：该回槽的实例缩放飞回挂载槽（2026-10-30 真实实例卡片）', () => {
  /** 前台实例在打开多任务时飞进了卡片：普通收起必须飞回，否则应用“消失” */
  function originFixture(cards: string[]): void {
    mocks.state.recentsOpen.value = true
    mocks.state.activeCard.value = 'app:com.wasmnest.test.app'
    mocks.state.cards.value = cards
    mocks.appsStore.appOf = vi.fn((id: string) => entry({ id, pluginId: id, name: id }))
  }

  it('普通收起（Esc / 点空白）：原前台实例飞回挂载槽', async () => {
    originFixture(['app:com.wasmnest.test.app', 'sys:settings'])
    mountSwitcher()
    await nextTick()

    mocks.state.recentsOpen.value = false
    await nextTick()

    expect(mocks.flyAppSurfaceToSlot).toHaveBeenCalledWith(
      'com.wasmnest.test.app',
      expect.any(Function),
    )
    expect(mocks.returnAppSurfaceToSlot).toHaveBeenCalledWith('com.wasmnest.test.app')
  })

  it('切到别的应用：目标实例飞回槽，原前台实例留在卡里随层淡出', async () => {
    originFixture(['app:com.wasmnest.test.app', 'app:com.wasmnest.other'])
    mocks.state.activateCard = vi.fn((key: string) => {
      ;(mocks.state.activeCard as Ref<string | null>).value = key
      ;(mocks.state.recentsOpen as Ref<boolean>).value = false
    })
    mountSwitcher()
    await nextTick()

    const mains = document.body.querySelectorAll<HTMLButtonElement>('.ts-card-main')
    mains[1]!.dispatchEvent(new MouseEvent('click', { bubbles: true }))
    await nextTick()
    expect(mocks.state.activateCard).toHaveBeenCalledWith('app:com.wasmnest.other')

    expect(mocks.flyAppSurfaceToSlot).toHaveBeenCalledWith(
      'com.wasmnest.other',
      expect.any(Function),
    )
    expect(mocks.returnAppSurfaceToSlot).toHaveBeenCalledWith('com.wasmnest.other')
    expect(mocks.returnAppSurfaceToSlot).not.toHaveBeenCalledWith('com.wasmnest.test.app')
  })

  it('切回同一张卡：仍要飞回（appId 没变，挂载槽不会自己 re-attach）', async () => {
    originFixture(['app:com.wasmnest.test.app'])
    mountSwitcher()
    await nextTick()

    await click('.ts-card-main')
    mocks.state.recentsOpen.value = false
    await nextTick()

    expect(mocks.returnAppSurfaceToSlot).toHaveBeenCalledWith('com.wasmnest.test.app')
  })

  it('目标应用还没有实例（首次装载）：原前台页先飞回槽顶位，装载期不露壁纸', async () => {
    originFixture(['app:com.wasmnest.test.app', 'app:com.wasmnest.other'])
    mocks.hasAppSurface.mockImplementation((id: string) => id === 'com.wasmnest.test.app')
    mocks.state.activateCard = vi.fn((key: string) => {
      ;(mocks.state.activeCard as Ref<string | null>).value = key
      ;(mocks.state.recentsOpen as Ref<boolean>).value = false
    })
    mountSwitcher()
    await nextTick()

    const mains = document.body.querySelectorAll<HTMLButtonElement>('.ts-card-main')
    mains[1]!.dispatchEvent(new MouseEvent('click', { bubbles: true }))
    await nextTick()

    expect(mocks.flyAppSurfaceToSlot).toHaveBeenCalledWith(
      'com.wasmnest.test.app',
      expect.any(Function),
    )
    expect(mocks.returnAppSurfaceToSlot).toHaveBeenCalledWith('com.wasmnest.test.app')
  })

  it('回主屏 / 系统页：槽不需要实例，原前台页留在卡里随层淡出', async () => {
    originFixture(['app:com.wasmnest.test.app', 'sys:settings'])
    mountSwitcher()
    await nextTick()

    mocks.state.activeCard.value = 'sys:settings'
    mocks.state.recentsOpen.value = false
    await nextTick()

    expect(mocks.flyAppSurfaceToSlot).not.toHaveBeenCalled()
    expect(mocks.returnAppSurfaceToSlot).not.toHaveBeenCalled()
  })

  it('飞行途中用户又切走（落地时槽已不需要它）：实例回后台，不塞回槽', async () => {
    originFixture(['app:com.wasmnest.test.app'])
    mountSwitcher()
    await nextTick()

    let land: (() => void) | undefined
    mocks.flyAppSurfaceToSlot.mockImplementationOnce((_id: string, onArrive?: () => void) => {
      land = onArrive
      return true
    })

    mocks.state.recentsOpen.value = false
    await nextTick()
    expect(land, '起飞时必须给出落地回调').toBeTypeOf('function')

    mocks.state.activeCard.value = null
    land!()

    expect(mocks.returnAppSurfaceToSlot).not.toHaveBeenCalled()
    expect(mocks.detachAppBundle).toHaveBeenCalledWith('com.wasmnest.test.app')
  })
})

// ==================== 层的进出场：淡出期间卡片保持挂载 ====================

describe('多任务层离场：淡出期间卡片内容不消失', () => {
  /**
   * 回归（2026-12-13）：层的离场若交给 <Transition>，Vue 会在**离场开始时**就卸载
   * 层内的卡片组件（先卸动态子节点，再播过渡）——卡片里的实例被立刻摘走，缩略区在
   * 淡出期间变成空盒。层必须保持挂载到淡出结束。
   */
  it('淡出中卡片仍在（不卸载），淡出走完才卸载层', async () => {
    const frames = stubFrames()
    setMotionTokens()
    mocks.state.recentsOpen.value = true
    mocks.state.activeCard.value = 'app:a'
    mocks.state.cards.value = ['app:a', 'app:b']
    mocks.appsStore.appOf = vi.fn((id: string) => entry({ id, pluginId: id, name: id }))
    mountSwitcher()
    await nextTick()
    expect(document.body.querySelectorAll('.surface-stub')).toHaveLength(2)

    mocks.state.recentsOpen.value = false
    await nextTick()

    const root = q('.ts-root')
    expect(root.classList.contains('is-leaving'), '进入离场态').toBe(true)
    expect(document.body.querySelectorAll('.surface-stub'), '淡出期间卡片保持挂载').toHaveLength(2)

    // 逐帧淡出（layerFade）：没走完层还在
    frames.frame(16)
    frames.frame(16)
    await nextTick()
    expect(document.body.querySelector('.ts-root'), '淡出没走完不卸载').not.toBeNull()
    expect(Number.parseFloat(root.querySelector<HTMLElement>('.ts-inner')!.style.opacity)).toBeLessThan(1)

    frames.frame(200)
    await nextTick()
    expect(document.body.querySelector('.ts-root'), '淡出结束后卸载').toBeNull()
  })

  it('淡出途中重新打开：层不卸载，停在槽里的原前台页不被摘走（交给它自己的卡片）', async () => {
    const frames = stubFrames()
    setMotionTokens()
    mocks.state.recentsOpen.value = false
    mocks.state.cards.value = ['app:a', 'app:b']
    mocks.state.activeCard.value = 'app:a'
    mocks.appsStore.appOf = vi.fn((id: string) => entry({ id, pluginId: id, name: id }))
    mountSwitcher()
    await nextTick()

    // 打开 → 揭示（两次 rAF）→ 前台页原地缩放落地（停在槽里，卡片位置）
    mocks.state.recentsOpen.value = true
    await nextTick()
    document
      .querySelector('.surface-stub')!
      .querySelector<HTMLElement>('.app-live-surface')!
      .getBoundingClientRect = () => ({ left: 100, top: 50, width: 640, height: 400 }) as DOMRect
    frames.frame()
    frames.frame()
    await nextTick()
    expect(mocks.flyAppSurfaceToPreview).toHaveBeenCalledTimes(1)

    // 回主屏后收起（没有实例要飞回槽：原前台页仍停在卡片位置）
    mocks.state.activeCard.value = null
    mocks.state.recentsOpen.value = false
    await nextTick()
    expect(q('.ts-root').classList.contains('is-leaving'), '进入离场态').toBe(true)
    frames.frame(16)
    await nextTick()

    // 淡出没结束就再打开
    mocks.state.recentsOpen.value = true
    await nextTick()

    expect(q('.ts-root').classList.contains('is-leaving'), '层接着淡入，不卸载').toBe(false)
    expect(
      mocks.detachAppBundle,
      '原前台页还停在槽里（卡片位置）：摘走会让它的卡片空成品牌占位',
    ).not.toHaveBeenCalled()
  })
})

// ==================== 图标接线 ====================

describe('图标接线（应用图标经 asset 协议解析，失败回退 glyph）', () => {
  it('ShellIcon 图标表定义了 recents（否则入口按钮空白）', () => {
    const wrapper = mount(ShellIcon, { props: { name: 'recents', size: 15 } })
    const dList = wrapper.findAll('path').map((p) => p.attributes('d'))
    expect(dList.length).toBeGreaterThan(0)
    expect(dList.every((d) => d.length > 0)).toBe(true)
  })

  it('ShellAppTile 应用自带图标（appIconUrl 解析链）→ img；解析失败 → 回退壳 glyph', async () => {
    vi.mocked(appIconUrl).mockResolvedValue('asset://localhost/plugins/desktop/com.x/icon.svg')
    const ok = mount(ShellAppTile, {
      props: { icon: 'grid', pluginId: 'com.x', iconFile: 'icon.svg', size: 52 },
      attachTo: document.body,
    })
    await flushPromises()
    expect(appIconUrl).toHaveBeenCalledWith('com.x', 'icon.svg')
    const img = ok.find('img.logo')
    expect(img.exists()).toBe(true)
    expect(img.attributes('src')).toBe('asset://localhost/plugins/desktop/com.x/icon.svg')
    ok.unmount()
    document.body.innerHTML = ''

    // 解析不出来（未声明 / 文件缺失 / 无 asset 协议）→ 回退壳内通用图标，不是空块
    vi.mocked(appIconUrl).mockResolvedValue(undefined)
    const fallback = mount(ShellAppTile, {
      props: { icon: 'grid', pluginId: 'com.x', iconFile: 'icon.svg', size: 52 },
      attachTo: document.body,
    })
    await flushPromises()
    expect(fallback.find('img.logo').exists()).toBe(false)
    expect(fallback.find('svg').exists()).toBe(true)
    fallback.unmount()
  })
})

// ==================== 装配点（唯一文本接线锁 + 退役面） ====================

describe('装配点', () => {
  it('ShellHost 真的挂了全屏多任务层（入口有对象可开；组件测试测不出装配缺失，唯一接线锁）', () => {
    expect(stripComments(readFileSync(HOST, 'utf-8'))).toContain('<ShellTaskSwitcher />')
  })

  it('旧的小浮层面板保持退役（全屏切换层替代；回接即违规）', () => {
    expect(existsSync('src/shell/components/ShellRecentsPanel.vue')).toBe(false)
    expect(existsSync('src/shell/components/ShellTaskSwitcher.vue')).toBe(true)
  })

  it('命令面板保持退役（工具栏搜索入口按用户裁决移除）', () => {
    expect(existsSync('src/shell/components/ShellCommandPalette.vue')).toBe(false)
    for (const path of [HOST, TOOLBAR, 'src/shell/composables/useShellState.ts']) {
      const code = stripComments(readFileSync(path, 'utf-8'))
      expect(code, `${path} 不得回接命令面板`).not.toContain('ShellCommandPalette')
      expect(code).not.toContain('paletteOpen')
    }
    // 反例守卫（行为面）：多任务入口必须还在（别把导航区删空）
    const toolbar = mountToolbar()
    expect(toolbar.findAll('nav[aria-label="导航"] button')).toHaveLength(3)
    toolbar.unmount()
  })
})
