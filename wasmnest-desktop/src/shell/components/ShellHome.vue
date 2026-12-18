<template>
  <!-- 主屏：应用网格 + 系统网格；壁纸由 ShellHost 壳根统一铺（所有宿主面共用），
       主屏自身保持透明。打开过 / 后台运行的面不在这里铺开（见工具栏「多任务」面板）。
       服务入口 2026-11-20 起收敛到「服务管理」系统页，主屏不再铺服务宫格。 -->
  <section
    class="home-scroll"
    :class="{ 'home-entrance': playEntrance && q.trim() === '' }"
    :aria-label="t('shell.home.aria')"
  >
    <h1 class="sr-only">{{ t('shell.home.aria') }}</h1>
    <!-- type-to-search 提示（spec-c 已知边界：IME 合成中的 CJK 非本路径，由隐藏 input 承接）。
         悬在主屏顶部居中（与图块列无关，只是搜索态的高位提示）。 -->
    <div v-if="q.trim() !== ''" class="qhint shell-fade-in" role="status" aria-live="polite">
      <ShellIcon name="search" :size="13" />
      <span class="q font-semibold">{{ q }}</span>
      <span class="n"
        >{{ filterApps.length + matchedSys.length }}
        {{ t('shell.home.matches') }}</span
      >
      <kbd class="k">Enter</kbd>
    </div>

    <div class="home-col">
      <!-- 这里不再有「正在运行」卡片带：打开过 / 后台运行的应用统一收进工具栏的
           多任务全屏层（ShellTaskSwitcher），主屏只留应用 / 系统网格。 -->

      <!-- ======== 应用网格 ======== -->
      <section class="home-sec">
        <div class="sec-h">
          <h2 class="t">{{ t('shell.home.appsTitle') }}</h2>
          <span class="n">{{ apps.length }}</span>
        </div>
        <div class="appgrid" role="list" :aria-label="t('shell.home.appsTitle')">
          <div
            v-for="tile in tiles"
            :key="tile.id"
            class="appicon"
            :class="{ 'is-activating': tile.activating }"
            role="listitem"
            tabindex="0"
            :aria-busy="tile.activating ? 'true' : undefined"
            :aria-label="tile.ariaLabel"
            @click="onTileClick(tile.id)"
            @keydown.enter="onTileClick(tile.id)"
            @pointerdown="lp.down($event, tile.id)"
            @pointermove="lp.move"
            @pointerup="lp.up"
            @pointercancel="lp.cancel"
            @contextmenu.prevent="onCtx(tile.id, $event)"
          >
            <span class="glyph-wrap">
              <ShellAppTile
                :icon="tile.icon"
                :plugin-id="tile.id"
                :icon-file="tile.iconFile"
                :tone="tile.tone"
                :size="64"
                class="icon-hover"
              />
              <span v-if="tile.approval" class="bdg-approval">!</span>
              <!-- 绿点 = 真实运行 + 当前会话（或显式自启）；纯后台实例不画点
                   （判据单表：state.ts#appDotState） -->
              <span v-else-if="tile.dot" class="sdot" :class="tile.dot"></span>
              <!-- 启动中：图块上叠一圈轻量进度环。激活可能包含 WASM 首次编译，
                   不能让点击后长期没有任何界面反馈（视觉状态由 aria-busy 同步）。 -->
              <span v-if="tile.activating" class="tile-busy" aria-hidden="true">
                <span class="tile-busy-ring"></span>
              </span>
            </span>
            <span class="nm truncate">{{ tile.name }}</span>
          </div>
          <div v-if="!tiles.length" class="note" style="grid-column: 1 / -1; padding: 14px 2px">
            {{ emptyAppsHint }}
          </div>
        </div>
      </section>

      <!-- ======== 系统网格 ======== -->
      <section v-if="matchedSys.length" class="home-sec">
        <div class="sec-h">
          <h2 class="t">{{ t('shell.home.sysTitle') }}</h2>
          <span class="n">{{ matchedSys.length }}</span>
        </div>
        <div class="appgrid" role="list" :aria-label="t('shell.home.sysTitle')">
          <div
            v-for="sys in matchedSys"
            :key="sys.id"
            class="appicon"
            role="listitem"
            tabindex="0"
            :aria-label="t(sys.nameKey)"
            @click="state.openSys(sys.id)"
            @keydown.enter="state.openSys(sys.id)"
          >
            <span class="glyph-wrap">
              <span class="glyph-box tone-system icon-hover" style="width: 64px; height: 64px">
                <ShellIcon :name="sys.icon" :size="28" :stroke-width="1.55" />
              </span>
            </span>
            <span class="nm truncate">{{ t(sys.nameKey) }}</span>
          </div>
        </div>
      </section>
    </div>
  </section>
</template>

<script lang="ts">
/**
 * 本次应用会话是否已播过图块入场。
 * 必须放普通 `<script>`（模块作用域）：`<script setup>` 顶层绑定是每个实例的，
 * 路由重挂后会复位，错峰入场就会在每次「回家」时重播。
 */
let homeEntrancePlayed = false
</script>

<script setup lang="ts">
/**
 * ShellHome — 主屏（spec-c）：应用网格 + 系统网格 + type-to-search（服务入口已收敛到系统页）。
 *
 * 归属（AGENTS §5.1）：注册表投影的纯呈现，无业务编排；打开动作委托 useShellState
 * （dormant 即点即启 / approval 进审批屏卡）。**打开过 / 后台运行的面不在这里**：
 * 用户裁决（2026-10-17）把「正在运行」区从主屏撤掉，改由工具栏多任务全屏层承载。
 * 停用的应用也从这里缺席（启用 = 主屏入口可见性，2026-10-21 裁决；恢复入口
 * 在应用管理页，语义真源 = 宿主 lifecycle.rs `ENABLED_KEY_PREFIX` 文档）。
 * 应用图标支持长按（鼠标 / 触屏同径，2026-10-28）弹操作菜单——与右键菜单
 * 同一覆层，用户安装应用的「卸载」随之在主屏可达。
 */
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { SYS_PAGES, appDotState, chipMetaOf, type AppTone } from '../composables/state'
import { useLongPress } from '../composables/useLongPress'
import { useShellState } from '../composables/useShellState'
import { isServiceKind, useShellApps } from '../composables/useShellApps'
import ShellIcon from './ShellIcon.vue'
import ShellAppTile from './ShellAppTile.vue'

const { t } = useI18n()
const state = useShellState()
const appsStore = useShellApps()

/**
 * 图块错峰入场只在本次应用会话的第一次主屏出现时播。
 * 主屏随路由重挂（ShellHost 的 `v-if="isHome"`），若每次回主屏都重播，
 * 320ms 动画 + 最多 210ms 延迟会变成每次「回家」的等待成本（主屏是几十次/天
 * 的高频面）。模块级标记跨重挂保留；搜索是键盘高频动作，一旦开始就不再补播。
 */
const playEntrance = ref(!homeEntrancePlayed)
homeEntrancePlayed = true

const q = computed(() => state.homeQ.value)
watch(q, (value) => {
  if (value.trim() !== '') playEntrance.value = false
})
/** 搜索匹配：名称 / id（均小写包含） */
const matchQ = (s: string) => s.toLowerCase().includes(q.value.toLowerCase())

/**
 * 主屏可见应用（启用 = 主屏入口可见性，用户裁决 2026-10-21）：
 * 停用（`plugin.enabled.{id}` = false）的应用从应用网格与搜索结果统一隐藏
 * （恢复入口在「应用管理」页）；运行中的实例不在此隐藏——它们由多任务层呈现。
 * 宿主系统级服务（L1/L2）也从应用网格隐藏：它们只住在「服务管理」页，
 * 主屏不再为它们单独铺一宫格（2026-11-20 用户裁决）。
 */
const filterApps = computed(() => {
  const visible = appsStore.plugins.value.filter((a) => a.enabled && !isServiceKind(a.kind))
  if (!q.value) return visible
  return visible.filter((a) => matchQ(a.name) || matchQ(a.id))
})

/** 系统区条目：宿主系统页（SYS_PAGES），按搜索词过滤 */
const matchedSys = computed(() =>
  q.value ? SYS_PAGES.filter((s) => matchQ(t(s.nameKey)) || matchQ(s.id)) : SYS_PAGES,
)

const apps = filterApps

/**
 * 主屏图块展示模型：每个应用预计算一次（激活态 / 审批徽标 / 状态点 / chip 文案），
 * 模板里不再对同一图块反复 `isActivating()` + `displayStates[...]` + `hasAppSession()`
 * 查找（原先每块每渲染 4~5 次数组/对象查找）。
 */
interface HomeTile {
  id: string
  name: string
  icon: string
  iconFile?: string
  tone: AppTone | 'system'
  activating: boolean
  approval: boolean
  dot: 'running' | 'degraded' | null
  ariaLabel: string
}

const tiles = computed<HomeTile[]>(() => {
  const displayStates = appsStore.displayStates.value
  const tones = appsStore.tones.value
  return apps.value.map((app) => {
    const activating = appsStore.isActivating(app.id)
    const displayState = displayStates[app.id] ?? 'dormant'
    const chip = chipMeta(displayState)
    const dot = appDotState(displayState, {
      hasSession: state.hasAppSession(app.id),
      autostart: app.autostart,
    })
    return {
      id: app.id,
      name: app.name,
      icon: app.icon,
      iconFile: app.iconFile,
      tone: tones[app.id] ?? 'system',
      activating,
      approval: displayState === 'approval',
      dot,
      ariaLabel: activating
        ? `${app.name}，${t('shell.apps.loading')}`
        : `${app.name}，${chip.text}`,
    }
  })
})

/** 空网格文案：搜索无匹配 → noApps；无搜索但业务应用全被停用 → noneEnabled
    （入口在应用管理可恢复）；连业务应用都没有 → noApps，
    不误报「应用入口已全部停用」。 */
const emptyAppsHint = computed(() => {
  if (q.value) return t('shell.home.noApps', { q: q.value })
  const businessCount = appsStore.plugins.value.filter((a) => !isServiceKind(a.kind)).length
  return businessCount
    ? t('shell.home.noneEnabled')
    : t('shell.home.noApps', { q: '' })
})

/** chip 展示（展示态 → 文案 i18n + 样式类；单表真源 = state.ts `CHIP_META`） */
function chipMeta(st: string): { text: string; cls: string } {
  const meta = chipMetaOf(st)
  return meta ? { text: t(meta.textKey), cls: meta.cls } : { text: st, cls: '' }
}

/** 右键菜单 */
function onCtx(appId: string, e: MouseEvent) {
  lp.cancel() // 右键先行：撤销可能按压中的长按计时，避免菜单打开后计时又触发
  state.ctxMenu.value = { appId, x: e.clientX, y: e.clientY }
}

/**
 * 长按手势（鼠标 / 触屏同径）：按住图标弹操作菜单（与右键菜单同一覆层，
 * 卸载入口随之可达）。触发后吞掉紧随的一次 click——长按不是打开。
 */
const lp = useLongPress<string>((appId, x, y) => {
  state.ctxMenu.value = { appId, x, y }
})

/** 图标点击：启动中忽略重复点击；长按触发后的那次 click 不打开应用 */
function onTileClick(appId: string) {
  if (appsStore.isActivating(appId)) return
  if (lp.consumeClick()) return
  void state.openApp(appId)
}
</script>

<style scoped>
/* 主屏构图：内容贴顶、左对齐（用户 2026-10-19 裁决：主屏不要垂直/水平居中，
   还原为「920px 一栏、从左上角铺起」的桌面形态）。容器只做宽度上限，不再用
   `margin: auto` 把整块推到屏幕正中。 */
.home-scroll {
  position: absolute;
  inset: 0;
  overflow-y: auto;
  padding: 18px 20px 20px;
  gap: 22px;
  display: flex;
  flex-direction: column;
}
.home-col {
  width: min(920px, 100%);
  margin: 0 auto;
  display: flex;
  flex-direction: column;
  gap: 22px;
}
.home-sec {
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.sec-h {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 2px;
}
/* 分区标题取显示级字号（15px × ui-scale）：与 12.5px 的图块名拉开 1.2 档，
   标题才像标题。计数跟在标题后、按基线对齐，数字用等宽数位（tabular-nums）。 */
.sec-h .t {
  font-size: var(--font-size-h2);
  font-weight: 600;
  line-height: 1.2;
  letter-spacing: -0.01em;
  color: var(--text-primary);
}
.sec-h .n {
  font-size: calc(11.5px * var(--ui-scale));
  color: var(--text-tertiary);
  font-variant-numeric: tabular-nums;
}
.sec-h .grow {
  flex: 1;
}

/* 图标网格：自适应多列（auto-fill）+ 从左往右铺，行内不居中——图块从容器左端起排，
   与阅读方向一致（居中排布会让 4 个应用悬在屏幕正中）。
   最小列宽 104px（原 88px）：图块已放大到 64px、名称 13px × ui-scale，
   88px 轨道在 ui-scale > 1 时会把「File Transfer」截成省略号。 */
.appgrid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(104px, 1fr));
  gap: 8px 4px;
  align-content: start;
}
.appicon {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 10px;
  padding: 12px 6px 11px;
  border-radius: 12px;
  cursor: pointer;
  position: relative;
  background: none;
  transition:
    background-color var(--motion-duration-fast) var(--motion-ease),
    transform var(--motion-duration-fast) var(--motion-ease);
}
/* 入场：图块自下浮起 + 淡入，逐个错 30ms（只定义 from，填充模式 backwards——
   动画结束后 transform 回到元素自身，:active 的按压缩放才不会被填充态压住）。
   只在首次主屏挂载时由 .home-entrance 开启，重访 / 搜索中直接落终态。 */
.home-entrance .appicon {
  animation: shell-tile-in var(--motion-duration-slow) var(--motion-ease) backwards;
}
.home-entrance .appicon:nth-child(2) {
  animation-delay: 30ms;
}
.home-entrance .appicon:nth-child(3) {
  animation-delay: 60ms;
}
.home-entrance .appicon:nth-child(4) {
  animation-delay: 90ms;
}
.home-entrance .appicon:nth-child(5) {
  animation-delay: 120ms;
}
.home-entrance .appicon:nth-child(6) {
  animation-delay: 150ms;
}
.home-entrance .appicon:nth-child(7) {
  animation-delay: 180ms;
}
.home-entrance .appicon:nth-child(8) {
  animation-delay: 210ms;
}

@keyframes shell-tile-in {
  from {
    opacity: 0;
    transform: translateY(10px);
  }
}
.appicon:hover {
  background: var(--bg-hover);
}
.appicon:focus-visible {
  outline: var(--focus-ring-width) solid var(--focus-ring-color);
  outline-offset: -2px;
}
.appicon:active {
  transform: scale(0.955);
}
.appicon .glyph-wrap {
  position: relative;
}
/* 启动中：半透明底压暗图标，中心画进度环。环只动 transform（合成层），
   不触发布局；reduce-motion 下保留慢速旋转——它是「仍在进行」的状态指示，
   停掉会让用户以为界面卡死（全局降级规则只压一次性入场动效）。 */
.appicon.is-activating {
  cursor: progress;
}
.tile-busy {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: 14px;
  background: color-mix(in srgb, var(--bg-card) 52%, transparent);
}
.tile-busy-ring {
  width: 22px;
  height: 22px;
  border-radius: 50%;
  border: 2px solid color-mix(in srgb, var(--color-primary) 24%, transparent);
  border-top-color: var(--color-primary);
  animation: tile-busy-spin 0.8s linear infinite;
}
@keyframes tile-busy-spin {
  to {
    transform: rotate(360deg);
  }
}
@media (prefers-reduced-motion: reduce) {
  .tile-busy-ring {
    animation-duration: 3s !important;
    animation-iteration-count: infinite !important;
  }
}
/* 状态点 / 审批徽标压在图标右上角：外圈用半透明卡片色而不是页面色——
   主屏底下是壁纸，实色外圈会在彩色壁纸上留下一圈「贴纸」边。 */
.appicon .sdot {
  position: absolute;
  top: -1px;
  right: -1px;
  box-shadow: 0 0 0 2px color-mix(in srgb, var(--bg-card) 55%, transparent);
}
.appicon .bdg-approval {
  position: absolute;
  top: -3px;
  right: -3px;
  min-width: 15px;
  height: 15px;
  border-radius: 8px;
  background: var(--color-danger);
  color: var(--color-primary-contrast);
  font-size: calc(9px * var(--ui-scale));
  font-weight: 700;
  display: flex;
  align-items: center;
  justify-content: center;
  box-shadow: 0 0 0 2px color-mix(in srgb, var(--bg-card) 55%, transparent);
}
.appicon .nm {
  font-size: calc(13px * var(--ui-scale));
  font-weight: 500;
  letter-spacing: -0.005em;
  color: var(--text-primary);
  max-width: 100%;
}
.appgrid .note {
  text-align: center;
  font-size: calc(12px * var(--ui-scale));
  color: var(--text-secondary);
}
.icon-hover {
  transition:
    transform var(--motion-duration-base) var(--motion-ease),
    box-shadow var(--motion-duration-base) var(--motion-ease);
}
.appicon:hover .icon-hover {
  transform: translateY(-2px);
  box-shadow: var(--shadow-card-hover);
}

/* type-to-search 提示 */
.qhint {
  position: absolute;
  top: 14px;
  left: 50%;
  transform: translateX(-50%);
  z-index: 5;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 7px 10px 7px 13px;
  border-radius: 999px;
  background: var(--bg-card);
  border: 1px solid var(--border-strong);
  box-shadow: var(--shadow-card-hover);
  font-size: calc(12px * var(--ui-scale));
  color: var(--text-primary);
  white-space: nowrap;
}
.qhint .n {
  color: var(--text-tertiary);
  font-size: calc(11px * var(--ui-scale));
}
.qhint .k {
  font-family: var(--font-mono);
  font-size: calc(9.5px * var(--ui-scale));
  line-height: 1;
  padding: 4px 5px;
  border-radius: 5px;
  border: 1px solid var(--border);
  background: var(--bg-sidebar);
  color: var(--text-secondary);
}
</style>
