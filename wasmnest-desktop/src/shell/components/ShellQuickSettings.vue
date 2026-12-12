<template>
  <!-- 常驻 DOM + 类切换，而不是 v-if：WebKitGTK 对「新插入的全屏/浮层」首帧合成
       可能延迟 ~100ms，v-if + Transition 的淡入会在这段延迟里跑完（首帧就直接是
       终态，看起来只是闪一下）。面板先在布局树里（visibility:hidden / opacity 0 /
       上移 18px），打开时只切类，浏览器第一帧就能从起点开始播完整的下滑动画。 -->
  <div
    class="qs-panel shell-quick-root shell-glass"
    :class="{ 'is-open': open }"
    role="dialog"
    :aria-label="t('shell.quickSettings.title')"
    :aria-hidden="!open"
    :inert="!open"
  >
    <!-- 面板头 -->
    <div class="panel-h">
      <span class="t">{{ t('shell.quickSettings.title') }}</span>
      <span class="grow"></span>
      <button class="shell-mini" :aria-label="t('shell.quickSettings.close')" @click="close">
        <ShellIcon name="x" :size="12" />
      </button>
    </div>

    <!-- 快捷开关（深色主题 / 动画 / 防休眠 / 悬浮导航 + 应用悬浮球）。
           2026-10-19 自通知中心拆分：通知面板只保留通知内容，这里单独成面。
           链路加密不在此面：它属 bedcode 的业务设置（应用设置页承载），宿主快捷
           面只留壳自身的通用开关——外加 2026-11-27 起注册投影的应用悬浮球机制
           开关（声明了 contributes.globalOverlay 的应用自动获得磁贴，见磁贴处
           注释；开关的是壳的浮层装载机制，不是应用业务设置，不涉 B1–B6）。 -->
    <div class="panel-in">
      <div class="tiles">
        <button class="tile" :class="{ on: isDark }" :aria-pressed="isDark" @click="toggleTheme">
          <!-- 深浅色切换图标加大一号（用户要求）：区别于其余快捷开关的 15px -->
          <ShellIcon name="theme" :size="20" />
          <span class="tt">
            <b>{{ t('shell.quickSettings.tileTheme') }}</b>
            <span>{{ isDark ? t('shell.quickSettings.on') : t('shell.quickSettings.off') }}</span>
          </span>
        </button>
        <button
          class="tile"
          :class="{ on: animationsEnabled }"
          :aria-pressed="animationsEnabled"
          @click="toggleAnimations"
        >
          <ShellIcon name="bolt" :size="15" />
          <span class="tt">
            <b>{{ t('shell.quickSettings.tileAnim') }}</b>
            <span>{{
              animationsEnabled ? t('shell.quickSettings.on') : t('shell.quickSettings.off')
            }}</span>
          </span>
        </button>
        <button
          class="tile"
          :class="{ on: preventSleep }"
          :aria-pressed="preventSleep"
          @click="togglePreventSleep"
        >
          <ShellIcon name="sleep" :size="15" />
          <span class="tt">
            <b>{{ t('shell.quickSettings.tileSleep') }}</b>
            <span>{{
              preventSleep ? t('shell.quickSettings.on') : t('shell.quickSettings.off')
            }}</span>
          </span>
        </button>
        <!-- 悬浮导航（2026-11-07 用户要求从系统设置「导航」卡上提到快捷面）：
               写的是壳偏好 floatingNav（useShellSettings），与 SysSettingsView 那处
               开关同一真源；打开即由 ShellHost 的 ShellFloatingNav 落地渲染。 -->
        <button
          class="tile"
          :class="{ on: floatingNav }"
          :aria-pressed="floatingNav"
          @click="toggleFloatingNav"
        >
          <ShellIcon name="recents" :size="15" />
          <span class="tt">
            <b>{{ t('shell.quickSettings.tileNav') }}</b>
            <span>{{
              floatingNav ? t('shell.quickSettings.on') : t('shell.quickSettings.off')
            }}</span>
          </span>
        </button>
        <!-- 应用悬浮球开关（注册式投影，2026-11-27）：数据源 = 应用 manifest
               contributes.globalOverlay，由 useShellOverlays 扫描（ui:globalEntry
               权限门控 + enabled/state 过滤）并按 order 仲裁出 activeEntry，壳不
               写死任何应用词汇（图标 / 标题全部来自声明）。开关与设置页「全局悬
               浮」机制行、ShellOverlayHost 三方同一真源（壳偏好
               overlayEnabled[<appId>/<overlayId>]，缺省开）。与设置页同口径：只
               投影当前仲裁赢家，多浮层仲裁扩面时两处同步。 -->
        <button
          v-if="activeEntry"
          class="tile"
          :class="{ on: overlayEnabled }"
          :aria-pressed="overlayEnabled"
          data-testid="quick-settings-overlay-tile"
          @click="setOverlayEnabled(!overlayEnabled)"
        >
          <ShellIcon :name="activeEntry.declaration.glyph || 'gear'" :size="15" />
          <span class="tt">
            <b>{{ activeEntry.declaration.title || activeEntry.appName }}</b>
            <span>{{
              overlayEnabled ? t('shell.quickSettings.on') : t('shell.quickSettings.off')
            }}</span>
          </span>
        </button>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
/**
 * ShellQuickSettings — 快捷设置面板（工具栏锚定下拉；2026-10-19 与通知中心拆分）
 *
 * 快捷开关：深色主题 / 动画 / 防止休眠 / 悬浮导航——即改即存（前两项走 settings
 * store 整表回传，防休眠走 network 分组，悬浮导航走壳偏好 floatingNav 的 deep
 * watch 写穿；useTheme 即时应用）。链路加密不在此面（bedcode 业务设置，应用设置页承载）。
 * 2026-11-27 追加应用悬浮球开关磁贴：按 manifest contributes.globalOverlay 注册
 * 声明投影（useShellOverlays 仲裁），壳不写死应用词汇，与设置页机制行同源。
 * 原本混在通知中心顶部，拆成独立浏览面，由工具栏独立图标（sliders）开合，
 * 与通知 / 多任务互斥（互斥收口在 useShellState）。
 */
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { useSettingsStore } from '@/stores/settings'
import { useTheme } from '@/composables/useTheme'
import { useShellState } from '../composables/useShellState'
import { useShellSettings } from '../composables/useShellSettings'
import { useShellOverlays } from '../composables/useShellOverlays'
import ShellIcon from './ShellIcon.vue'

const { t } = useI18n()
const state = useShellState()
const settingsStore = useSettingsStore()
const { prefs } = useShellSettings()
const { isSystemDark } = useTheme()
const { activeEntry, enabled: overlayEnabled, setEnabled: setOverlayEnabled } = useShellOverlays()

const open = computed(() => state.quickSettingsOpen.value)

const isDark = computed(() =>
  settingsStore.settings.ui.theme === 'dark'
    ? true
    : settingsStore.settings.ui.theme === 'light'
      ? false
      : isSystemDark.value,
)
const animationsEnabled = computed(() => settingsStore.settings.ui.animations_enabled !== false)
const preventSleep = computed(() => settingsStore.settings.network.prevent_sleep ?? false)
const floatingNav = computed(() => prefs.value.floatingNav === true)

function toggleTheme() {
  settingsStore.settings.ui.theme = isDark.value ? 'light' : 'dark'
  void settingsStore.saveSettings({ ui: settingsStore.settings.ui })
}
function toggleAnimations() {
  settingsStore.settings.ui.animations_enabled = !animationsEnabled.value
  void settingsStore.saveSettings({ ui: settingsStore.settings.ui })
}
function togglePreventSleep() {
  settingsStore.settings.network.prevent_sleep = !preventSleep.value
  void settingsStore.saveSettings({ network: settingsStore.settings.network })
}
function toggleFloatingNav() {
  // 壳偏好：deep watch 已在 useShellSettings 内写穿 localStorage，这里只改值
  prefs.value.floatingNav = !floatingNav.value
}

function close() {
  state.quickSettingsOpen.value = false
}
</script>

<style scoped>
.qs-panel {
  position: absolute;
  top: calc(var(--toolbar-h) + 6px);
  right: 8px;
  z-index: var(--z-panel);
  width: 268px;
  display: flex;
  flex-direction: column;
  /* 表面色与背景模糊由 .shell-glass 提供（浮在主屏图块 / 应用内容之上） */
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-sheet);
  box-shadow: var(--shadow-card-hover);
  overflow: hidden;
  transform-origin: top right;
  /* 关闭态（默认）：仍在布局树里，但不绘制 / 不接收指针。
     打开时只切 `.is-open`，浏览器第一帧就能从 -18px / opacity 0 开始播；
     关闭时 visibility 延迟到 200ms 后再隐藏，收起动画完整可见。 */
  opacity: 0;
  transform: translateY(-18px);
  visibility: hidden;
  pointer-events: none;
  transition:
    opacity var(--motion-duration-base) var(--motion-ease),
    transform var(--motion-duration-base) var(--motion-ease),
    visibility 0s linear var(--motion-duration-base);
}
.qs-panel.is-open {
  opacity: 1;
  transform: none;
  visibility: visible;
  pointer-events: auto;
  transition:
    opacity var(--motion-duration-base) var(--motion-ease),
    transform var(--motion-duration-base) var(--motion-ease),
    visibility 0s;
}
.panel-h {
  display: flex;
  align-items: baseline;
  gap: 8px;
  padding: 12px 12px 0;
}
.panel-h .t {
  font-size: calc(14px * var(--ui-scale));
  font-weight: 600;
  letter-spacing: -0.01em;
  color: var(--text-primary);
}
.panel-h .grow {
  flex: 1;
}
.panel-in {
  padding: 12px;
}
.tiles {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 7px;
}
/* 奇数项时最后一块占整行（壳 4 项 + 注册投影的悬浮球项；总项数随注册变化，
   奇数收尾由本规则自动占满整行，网格不破） */
.tiles > :last-child:nth-child(odd) {
  grid-column: span 2;
}
.tile {
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 10px;
  border-radius: var(--radius-button);
  background: var(--bg-sidebar);
  border: 1px solid var(--border);
  text-align: left;
  cursor: pointer;
  transition:
    background-color var(--motion-duration-fast) var(--motion-ease),
    border-color var(--motion-duration-fast) var(--motion-ease);
}
.tile svg {
  color: var(--text-secondary);
  transition: color var(--motion-duration-fast) var(--motion-ease);
}
.tile:hover {
  border-color: var(--border-strong);
  background: var(--bg-hover);
}
/* 「开」的档位：固定黑底 + 反白图文（不随明暗主题反转），
   不画深色描边；颜色不是唯一线索——副标题写着「开 / 关」并由 aria-pressed 宣布。 */
.tile.on {
  background: var(--selection-solid);
  /* 透明边框让黑底铺到边，不再出现一圈主色描边 */
  border-color: transparent;
}
.tile.on svg,
.tile.on .tt b,
.tile.on .tt span {
  color: var(--selection-solid-ink);
}
/* 深色模式开 / 关区分（2026-10-26 用户裁决）：不用边框 / 描边当选中线索
   （近黑暗带上 1px 边框读不清，2026-10-26 先行方案已按用户要求撤掉），
   改用与背景不同的填充色 + 图标色表达——深色档「开」= 信息蓝淡染底 + 蓝图标，
   「关」= 凹陷暗块。浅色档基线不变（固定黑底白字，2026-10-20 裁决），
   深色档同样不反转成白底、不取 --color-primary（深色下会翻浅）。 */
:root.dark .tile.on {
  background: color-mix(in srgb, var(--color-info) 16%, var(--bg-card));
  border-color: transparent;
}
:root.dark .tile.on svg {
  color: var(--color-info);
}
.tile .tt {
  min-width: 0;
}
.tile .tt b {
  display: block;
  font-size: calc(12.5px * var(--ui-scale));
  font-weight: 600;
  color: var(--text-primary);
  white-space: nowrap;
  letter-spacing: -0.005em;
}
.tile .tt span {
  display: block;
  font-size: calc(11.5px * var(--ui-scale));
  color: var(--text-tertiary);
  white-space: nowrap;
}
</style>
