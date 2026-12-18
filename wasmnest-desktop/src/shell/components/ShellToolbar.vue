<template>
  <header
    class="shell-toolbar flex items-center gap-2 px-2 pl-3 select-none shrink-0"
    data-tauri-drag-region
  >
    <!-- 品牌 + 当前位置（role=status 播报当前位置，不播报裸指标——spec-c §2） -->
    <div class="flex items-center gap-2 min-w-0 shrink-0" data-tauri-drag-region>
      <!-- 品牌标志：与应用图标（src-tauri/icons/icon.svg）逐字同源——品牌 ink 斜向
           渐变底 + 编织 W（小尺寸走实心态）。品牌固定色，不跟主题反色。 -->
      <svg
        class="w-[19px] h-[19px] shrink-0"
        viewBox="0 0 100 100"
        aria-hidden="true"
      >
        <defs>
          <linearGradient id="shell-toolbar-logo-bg" x1="0%" y1="0%" x2="100%" y2="100%">
            <stop offset="0%" stop-color="#16181C" />
            <stop offset="100%" stop-color="#08090B" />
          </linearGradient>
        </defs>
        <rect width="100" height="100" rx="22.5" fill="url(#shell-toolbar-logo-bg)" />
        <g transform="translate(15.855,17.193) scale(0.68289)">
          <polygon points="4.54,22.28 26.06,92.71 32.32,59.81 19.46,17.72" fill="#FF9E2C" />
          <polygon points="24.22,90.61 51.10,56.86 51.10,34.38 29.84,61.08" fill="#F5F7F9" />
          <polygon points="48.90,56.86 75.78,90.61 70.16,61.08 48.90,34.38" fill="#F5F7F9" />
          <polygon points="73.94,92.71 95.46,22.28 80.54,17.72 67.68,59.81" fill="#F5F7F9" />
        </g>
      </svg>
      <b
        class="text-[calc(13px*var(--ui-scale))] font-semibold tracking-tight text-[var(--text-primary)]"
        >WasmNest</b
      >
      <span
        class="tb-where text-[calc(11px*var(--ui-scale))] text-[var(--text-tertiary)] whitespace-nowrap overflow-hidden text-ellipsis min-w-0"
        :class="{ 'sr-only': !hasWhere }"
        role="status"
        aria-atomic="true"
      >
        {{ where }}
      </span>
    </div>

    <!-- 导航（桌面端常驻：用户 2026-10-19 裁决取消显隐设置；Esc 仍等效返回） -->
    <nav class="flex items-center gap-0.5 ml-2.5 shrink-0" aria-label="导航">
      <button
        class="tb-btn"
        :disabled="!state.canGoBack.value"
        :title="t('shell.nav.backTitle')"
        :aria-label="t('shell.nav.back')"
        @click="state.goBack()"
      >
        <ShellIcon name="back" :size="15" />
        {{ t('shell.nav.back') }}
      </button>
      <!-- 多任务：紧贴「返回」右侧（导航区），全屏切换层由它开合 -->
      <button
        class="tb-btn"
        :class="{ on: state.recentsOpen.value }"
        :title="t('shell.nav.tasksTitle', { count: state.cards.value.length })"
        :aria-label="t('shell.nav.tasksTitle', { count: state.cards.value.length })"
        @click="state.toggleRecents()"
      >
        <ShellIcon name="recents" :size="15" />
        {{ t('shell.nav.tasks') }}
        <span v-if="state.cards.value.length > 0" class="tb-n">
          {{ state.cards.value.length }}
        </span>
      </button>
      <button
        class="tb-btn"
        :class="{ on: state.screen.value === 'home' }"
        :aria-current="state.screen.value === 'home' ? 'page' : undefined"
        :title="t('shell.nav.homeTitle')"
        :aria-label="t('shell.nav.home')"
        @click="state.goHome()"
      >
        <ShellIcon name="home" :size="15" />
        {{ t('shell.nav.home') }}
      </button>
    </nav>

    <!-- 全局入口（manifest contributes.globalEntries + ui:globalEntry 门控；票 04） -->
    <div class="flex items-center gap-0.5 global-entries shrink-0">
      <button
        v-for="entry in globalEntries"
        :key="entry.appId + '/' + entry.entryId"
        class="tb-btn"
        :title="entry.title"
        :aria-label="entry.title"
        @click="openEntry(entry.appId)"
      >
        <ShellIcon v-if="entry.glyph" :name="entry.glyph" :size="15" />
        <ShellAppTile
          v-else
          icon="grid"
          :plugin-id="entry.appId"
          :icon-file="entry.iconFile"
          :size="18"
          decorative
          clickable
        />
        <span class="tb-entry-label">{{ entry.title }}</span>
      </button>
    </div>
    <!-- 全局入口 + 窗口控制 -->
    <div class="flex items-center gap-0.5 ml-auto shrink-0">
      <button
        class="tb-btn"
        :class="{ on: state.panelOpen.value }"
        :aria-pressed="state.panelOpen.value"
        data-shell-panel-trigger
        :title="t('shell.toolbar.notifsTitle', { count: state.notifCountTotal.value })"
        :aria-label="t('shell.toolbar.notifs', { count: state.notifCountTotal.value })"
        @click="toggleNotifs"
      >
        <span class="bell-ic" :class="{ ring: bellRinging }" aria-hidden="true">
          <ShellIcon name="bell" :size="15" />
        </span>
        <span v-if="state.notifCountTotal.value > 0" class="bdg">
          {{ state.notifCountTotal.value }}
        </span>
      </button>
      <!-- 快捷设置：独立图标入口（2026-10-19 与通知中心拆分；sliders 区分于
           gear/系统设置）。开合互斥收口在 state.toggleQuickSettings。 -->
      <button
        class="tb-btn"
        :class="{ on: state.quickSettingsOpen.value }"
        :aria-pressed="state.quickSettingsOpen.value"
        data-shell-quick-trigger
        :title="t('shell.toolbar.quickSettings')"
        :aria-label="t('shell.toolbar.quickSettings')"
        @click="state.toggleQuickSettings()"
      >
        <ShellIcon name="sliders" :size="15" />
      </button>
      <!-- 主题切换：图标反映**当前**主题（深色=月亮 / 浅色=太阳），文案给点击后的动作 -->
      <button
        class="tb-btn"
        :title="themeActionLabel"
        :aria-label="themeActionLabel"
        @click="toggleTheme"
      >
        <ShellIcon :name="isDark ? 'theme' : 'sun'" :size="15" />
      </button>
      <span class="tb-sep mx-[5px]" aria-hidden="true"></span>
      <button
        class="tb-win"
        :title="t('shell.toolbar.minimize')"
        :aria-label="t('shell.toolbar.minimize')"
        @click="minimize"
      >
        <ShellIcon name="minus" :size="13" />
      </button>
      <button
        class="tb-win"
        :title="t('shell.toolbar.maximize')"
        :aria-label="t('shell.toolbar.maximize')"
        @click="toggleMaximize"
      >
        <ShellIcon name="square" :size="11" />
      </button>
      <button
        class="tb-win close"
        :title="t('shell.toolbar.close')"
        :aria-label="t('shell.toolbar.close')"
        @click="requestClose"
      >
        <ShellIcon name="x" :size="13" />
      </button>
    </div>
  </header>
</template>

<script setup lang="ts">
/**
 * ShellToolbar — 壳顶部工具栏
 *
 * 结构（spec-c §1 布局）：品牌 · 当前位置 │ 返回/主屏（可隐藏）│ 多任务 · 通知 · 主题 │ 窗口控制。
 * 窗口控制与 TitleBar 同源（getCurrentWindow）；关闭统一触发宿主 CloseRequested
 * 守卫裁决（有应用运行 → 退出确认；无应用运行 → 按偏好询问 / 直接退出 / 后台运行）。
 */
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { useSettingsStore } from '@/stores/settings'
import { useTheme } from '@/composables/useTheme'
import { useShellState } from '../composables/useShellState'
import { useGlobalEntries } from '../composables/useGlobalEntries'
import ShellAppTile from './ShellAppTile.vue'
import ShellIcon from './ShellIcon.vue'

const { t } = useI18n()
const state = useShellState()
const settingsStore = useSettingsStore()
/** 当前生效暗色（system 跟随系统偏好）：与壳其余处共用 `useTheme().isDark` 唯一判据 */
const { isDark } = useTheme()
const { entries: globalEntries } = useGlobalEntries()

// 窗口控制：Tauri 环境取真窗口；浏览器预览（无 __TAURI_INTERNALS__）时降级空操作，
// 工具栏不因窗口 API 缺失而整体挂掉（TitleBar 同源 API，此处显式兜底）
const appWindow = (() => {
  try {
    return getCurrentWindow()
  } catch {
    return null
  }
})()
const isMaximized = ref(false)

/** 当前所在位置（role=status 播报） */
const where = computed(() =>
  state.screen.value === 'card' && state.activeCard.value
    ? state.cardTitleOf(state.activeCard.value)
    : t('shell.home.where'),
)

/** 位置标签只在系统页可见：主屏时右侧「主屏」导航键已经点明位置，
    品牌旁再写一遍同一个词是纯重复。role=status 区域保留（视觉隐藏在 .sr-only 里，
    读屏仍会播报当前位置变化）。 */
const hasWhere = computed(() => state.screen.value === 'card')

/**
 * 主题按钮文案：说「点一下会变成什么」。
 *
 * 与图标互补——图标画的是**当前**状态（深色=月亮 / 浅色=太阳），文案给动作方向；
 * 两者都跟着 isDark 变，避免"图标永远一个月亮、看不出深浅"的哑按钮。
 */
const themeActionLabel = computed(() =>
  isDark.value ? t('shell.toolbar.themeToLight') : t('shell.toolbar.themeToDark'),
)

function toggleTheme() {
  settingsStore.settings.ui.theme = isDark.value ? 'light' : 'dark'
  // 只回传改动的字段（saveSettings 做深合并）；useTheme watch 会即时应用
  void settingsStore.saveSettings({ ui: { theme: settingsStore.settings.ui.theme } })
}

/**
 * 通知中心开合：与多任务 / 快捷设置互斥（两个都是占满视野的浏览面，同时开只会
 * 互相遮挡；打开一个即收起另一个；互斥的另一半在 toggleRecents / toggleQuickSettings）。
 */
function toggleNotifs() {
  state.panelOpen.value = !state.panelOpen.value
  if (state.panelOpen.value) {
    state.recentsOpen.value = false
    state.quickSettingsOpen.value = false
  }
}

// ==================== 新通知到达：铃铛提醒动效 ====================

/** 摆动时长（ms）——须与 .bell-ic.ring 的 animation 时长对齐（就一局，即停） */
const BELL_RING_MS = 850
const bellRinging = ref(false)
let bellRingTimer: ReturnType<typeof setTimeout> | null = null

/**
 * 新通知到达（notifPulse 自增）→ 铃铛晃一局有界摆动后自然收停。
 * 正在晃时再到的通知并入同一局：耗时窗口内的连发合并成一次提醒，不连续狂抖。
 * 全局「动画」开关（html.anim-disabled）与系统减弱动态（shell.css 降级规则）
 * 会把动画压成瞬时，此处无需再判。装饰性动效必须有界、连续动效只留给
 * loading 指示（ui-ux-pro-max · ux · Continuous Animation）。
 */
watch(state.notifPulse, () => {
  if (bellRinging.value) return
  bellRinging.value = true
  if (bellRingTimer) clearTimeout(bellRingTimer)
  bellRingTimer = setTimeout(() => {
    bellRinging.value = false
    bellRingTimer = null
  }, BELL_RING_MS)
})

onUnmounted(() => {
  if (bellRingTimer) clearTimeout(bellRingTimer)
})

async function checkMaximized() {
  if (!appWindow) return
  try {
    isMaximized.value = await appWindow.isMaximized()
  } catch {
    /* 非 Tauri 环境（浏览器预览）时静默 */
  }
}

/**
 * resize 合帧：拖边框缩放时 DOM resize 逐帧触发，而最大化态只会在手势结束时变化。
 *
 * 此前是每个 resize 事件就发一次 `plugin:window|is_maximized` IPC（高刷鼠标下
 * ~60 次/s，与 Rust 主线程争用）。现在只留尾部一次；`toggleMaximize` 后的短延时
 * 主动查询不受影响（它走 setTimeout，不经过这里）。
 */
const RESIZE_SETTLE_MS = 150
let resizeTimer: ReturnType<typeof setTimeout> | null = null

function onWindowResize() {
  if (resizeTimer) clearTimeout(resizeTimer)
  resizeTimer = setTimeout(() => {
    resizeTimer = null
    void checkMaximized()
  }, RESIZE_SETTLE_MS)
}

async function minimize() {
  if (!appWindow) return
  try {
    await appWindow.minimize()
  } catch {
    /* 预览环境忽略 */
  }
}

async function toggleMaximize() {
  if (!appWindow) return
  try {
    await appWindow.toggleMaximize()
    setTimeout(checkMaximized, 100)
  } catch {
    /* 预览环境忽略 */
  }
}

/** 关窗：交给宿主关闭守卫统一裁决（无应用时按偏好询问 / 直接退出 / 后台运行） */
async function requestClose() {
  if (!appWindow) {
    // 浏览器预览没有宿主窗口守卫，保留壳内退出确认面作为降级
    state.dialog.value = 'exit'
    return
  }
  try {
    await appWindow.close()
  } catch {
    /* 预览环境忽略 */
  }
}

/** 打开全局入口对应的应用（openApp 收口：preauthorize → activate → 进全屏） */
function openEntry(appId: string) {
  void state.openApp(appId)
}

/** 壳内快捷键 Ctrl/Cmd+Shift+A：打开第一个全局入口（票 04；不引入 Tauri 全局快捷键插件） */
function onKeyDown(e: KeyboardEvent) {
  if ((e.ctrlKey || e.metaKey) && e.shiftKey && (e.key === 'A' || e.key === 'a')) {
    e.preventDefault()
    const first = globalEntries.value[0]
    if (first) openEntry(first.appId)
  }
}

onMounted(checkMaximized)
window.addEventListener('resize', onWindowResize)
window.addEventListener('keydown', onKeyDown)
onUnmounted(() => {
  window.removeEventListener('resize', onWindowResize)
  window.removeEventListener('keydown', onKeyDown)
  if (resizeTimer) clearTimeout(resizeTimer)
})
</script>

<style scoped>
.shell-toolbar {
  height: var(--toolbar-h);
  background: var(--bg-card);
  border-bottom: 1px solid var(--border);
  position: relative;
  z-index: var(--z-chrome);
  -webkit-app-region: drag;
}
/* 壁纸开启时工具栏轻透：它是一行普通 flex chrome，背后只有壳根壁纸，
   透出色相就够；不加 backdrop-filter——模糊柔和渐变看不出来，只多一层合成。 */
.shell-wall .shell-toolbar {
  background: var(--bg-veil);
}
.tb-btn,
.tb-win {
  -webkit-app-region: no-drag;
}
.tb-btn {
  min-width: 32px;
  height: 28px;
  padding: 0 7px;
  border-radius: var(--radius-button);
  color: var(--text-secondary);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  font-size: calc(12px * var(--ui-scale));
  position: relative;
  transition:
    background-color var(--motion-duration-fast) var(--motion-ease),
    color var(--motion-duration-fast) var(--motion-ease);
}
.tb-btn:hover {
  background: var(--bg-hover);
  color: var(--text-primary);
}
/* 按下反馈用一层比 hover 更实的底色（不位移：工具栏按钮挨着窗口控制，
   位移会让整条工具栏看起来在抖） */
.tb-btn:active:not(:disabled) {
  background: var(--border);
}
.tb-btn:disabled {
  opacity: 0.35;
  cursor: default;
}
.tb-btn:disabled:hover {
  background: none;
  color: var(--text-secondary);
}
/* 当前面（主屏 / 通知 / 快捷设置）：实底而不是 12% 主色淡染——
   淡染在浅色主题下几乎与卡片底同色，开合状态看不出来 */
.tb-btn.on {
  background: var(--bg-hover);
  color: var(--text-primary);
}
/* 新通知到达的铃铛提醒：一圈带阻尼的摆动（只晃铃铛本体，徽标与按钮稳定不动；
   transform 合成，无布局抖动）。悬挂轴取铃铛头部（origin 偏上 10%），读作铃铛
   被敲响而不是整颗被扭动。时长与脚本 BELL_RING_MS 对齐，播完即停不循环。 */
.bell-ic {
  display: inline-flex;
  transform-origin: 50% 10%;
}
.bell-ic.ring {
  animation: bell-ring 0.85s ease-in-out;
}
@keyframes bell-ring {
  0% {
    transform: rotate(0deg);
  }
  14% {
    transform: rotate(10deg);
  }
  30% {
    transform: rotate(-9deg);
  }
  47% {
    transform: rotate(7deg);
  }
  63% {
    transform: rotate(-5deg);
  }
  78% {
    transform: rotate(3deg);
  }
  90% {
    transform: rotate(-1.5deg);
  }
  100% {
    transform: rotate(0deg);
  }
}
.tb-btn .bdg {
  position: absolute;
  top: -1px;
  right: -1px;
  min-width: 15px;
  height: 15px;
  padding: 0 3px;
  border-radius: 8px;
  background: var(--color-danger);
  color: var(--color-primary-contrast);
  font-size: calc(9.5px * var(--ui-scale));
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  display: flex;
  align-items: center;
  justify-content: center;
  /* 2px 卡片色外圈：徽标压在 bell 图标肩上，没有外圈时与图标笔画糊在一起 */
  box-shadow: 0 0 0 2px var(--bg-card);
}
.tb-sep {
  width: 1px;
  height: 18px;
  background: var(--border-strong);
  flex-shrink: 0;
}
/* 导航按钮内的计数（多任务：有后台应用时显示，位置在文字之后而非压在字上） */
.tb-n {
  min-width: 15px;
  height: 15px;
  padding: 0 4px;
  border-radius: 8px;
  background: var(--color-primary-light);
  color: var(--text-secondary);
  font-size: calc(9.5px * var(--ui-scale));
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  display: inline-flex;
  align-items: center;
  justify-content: center;
}
.tb-win {
  width: 34px;
  height: 28px;
  border-radius: var(--radius-button);
  color: var(--text-secondary);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  transition:
    background-color var(--motion-duration-fast) var(--motion-ease),
    color var(--motion-duration-fast) var(--motion-ease);
  -webkit-app-region: no-drag;
}
.tb-win:hover {
  background: var(--bg-hover);
  color: var(--text-primary);
}
.tb-win:active {
  background: var(--border);
}
.tb-win.close:hover {
  background: var(--color-danger);
  color: var(--color-primary-contrast);
}
.tb-win.close:active {
  filter: brightness(0.92);
}
/* 全局入口标签（工具栏尾部）：与 tb-btn 同口径，收窄字号避免拥挤 */
.tb-entry-label {
  font-size: calc(11px * var(--ui-scale));
  white-space: nowrap;
}
/* 全局入口容器：紧凑排列，不占窗口控制区 */
.global-entries {
  margin-right: 4px;
}
/* 全局入口为空时不占位（flex 容器零宽度） */
.global-entries:empty {
  display: none;
}
</style>
