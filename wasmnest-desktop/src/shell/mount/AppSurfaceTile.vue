<template>
  <!-- 多任务卡片缩略区：真实实例的当前页面 + 品牌卡 fallback。
       实例容器由宿主挂载层搬进来（等比缩放），实例在场就显示真实画面，
       缺失（装载失败 / 已停用）则停在 fallback。 -->
  <div class="app-live" :data-live-state="phase" :data-app-id="appId">
    <!-- 不能挂 tone-* 类：tone 类带 1px 边框，渐变背景会在边框环里按
         background-origin（padding-box）重绘，卡片底部会露出渐变起点色的细线。
         品牌渐变统一走 fallbackStyle 的 inline background。 -->
    <div
      class="app-live-fallback"
      :class="{ 'is-hidden': phase === 'live' }"
      :style="fallbackStyle"
    >
      <ShellAppTile :icon="icon" :plugin-id="appId" :icon-file="iconFile" :tone="tone" :size="92" />
    </div>
    <!-- 实例容器挂载点：装饰层，永远不可交互 / 不可聚焦 / 不进无障碍树
         （挂载层还会给实例容器本身加 inert；这里只是兜底） -->
    <div ref="surfaceEl" class="app-live-surface" inert aria-hidden="true"></div>
  </div>
</template>

<script setup lang="ts">
/**
 * AppSurfaceTile — 多任务卡片里的真实应用实例（2026-10-30 用户裁决）
 *
 * 卡片展示的是**保活实例本身**：挂载层把 `.app-instance-host` 搬进本组件的容器，
 * 按实例上次实测的整幅尺寸等比缩放（布局不重排、终端不 resize、滚动 / 输入 /
 * 打开的弹层原样），不是截图、不是 DOM 克隆、不是应用自绘的预览面。
 *
 * 本组件只负责：给容器、请求搬运、容器尺寸变化时重算缩放、卸载时把实例摘回后台。
 * 实例缺失（装载失败 / 已被停用）→ 停在品牌卡 fallback，不空白、不报错。
 *
 * 前台应用的实例不从这里「搬」：多任务层入场时它从挂载槽缩放飞进本卡
 * （`deferred`），落地后本组件才接手——见 `appSurfaceFlight.ts`。
 *
 * 已知边界：应用若把弹层 Teleport 到 body，不在缩放容器内（与多任务层同层），
 * 可能盖在卡片之上；普通 fixed / absolute 弹层会被 transform 包含块留在卡片里。
 */
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import {
  fitAppSurfacePreview,
  isAppSurfaceFlying,
  leaveAppSurfacePreview,
  presentAppSurfaceInPreview,
} from '@/shell/mount/useAppMount'
import ShellAppTile from '../components/ShellAppTile.vue'
import type { AppTone } from '../composables/state'

const props = withDefaults(
  defineProps<{
    /** 应用 id（= 插件 id）；实例按它从表面注册表取 */
    appId: string
    /** 回退图标：壳内 glyph 名（应用自带图标不可用时显示） */
    icon: string
    /** manifest.icon 里的文件名（缺省 icon.svg） */
    iconFile?: string
    tone: AppTone | 'system'
    /**
     * 缩略区尺寸（px，可选）：由 `recentsLayout` 的解算结果给出。
     *
     * 首帧按它算缩放，避免卡片带还没写成 `--ts-card-w` 时先按兜底三等分缩一次再跳。
     * 但它不是唯一依据：实例容器自己的尺寸仍在变（窗口缩放 / 卡片数变化 / 字号档位
     * 动了信息条高度），所以 ResizeObserver 必须常驻，尺寸变化时**以 DOM 实测为准**
     * 重新校正。0 / 缺省 → 直接量容器。
     */
    thumbWidth?: number
    thumbHeight?: number
    /**
     * 暂缓搬运：这张卡是打开多任务层时的前台应用，实例在挂载槽里**原地缩放**到本卡
     * 位置（`flyAppSurfaceToPreview`），全程不搬进卡片。卡片只显示品牌卡占位，被停靠
     * 在上面的实例盖住——重新挂载会让整页 / 缩略区空白几帧（实机录屏里的闪烁）。
     */
    deferred?: boolean
  }>(),
  {
    deferred: false,
  },
)

/** 缩略区品牌渐变底：tone 档 → 语义色 token（与 shell.css 的 tone-* 同源） */
const TONE_ACCENTS: Record<AppTone | 'system', string> = {
  primary: 'var(--color-primary)',
  info: 'var(--color-info)',
  success: 'var(--color-success)',
  warning: 'var(--color-warning)',
  mix: 'var(--color-info)',
  system: 'var(--color-info)',
}

/** fallback 品牌渐变（沿用多任务卡既有观感：主题色 → 14% 混入侧栏底色 → 侧栏底色） */
const fallbackStyle = computed<Record<string, string>>(() => {
  const accent = TONE_ACCENTS[props.tone] ?? TONE_ACCENTS.system
  return {
    background: `linear-gradient(160deg, ${accent} 0%, color-mix(in srgb, ${accent} 14%, var(--bg-sidebar)) 55%, var(--bg-sidebar) 100%)`,
  }
})

type LivePhase = 'fallback' | 'live'

const phase = ref<LivePhase>('fallback')
const surfaceEl = ref<HTMLElement | null>(null)

/** 解算给的缩略区尺寸；0 / 缺省 → 回退到量容器 */
function solvedBox(): { width: number; height: number } | null {
  const width = props.thumbWidth ?? 0
  const height = props.thumbHeight ?? 0
  return width > 0 && height > 0 ? { width, height } : null
}

/**
 * 现在允许搬实例吗？
 *
 * - `deferred` = 实例正从挂载槽飞进本卡（多任务层入场）：卡片先占位，落地后接手；
 * - 实例正在飞行（别的卡 → 槽的缩放飞行）：缩略区里的实例刚被飞行层接走，卡片此刻
 *   去要人会把飞行中的实例**拽回卡片**（落地前页面突然缩回卡片大小）。飞行归飞行层
 *   管，卡片不抢。
 */
function canPresent(): boolean {
  return props.deferred !== true && !isAppSurfaceFlying(props.appId)
}

/** 重算缩放：优先用解算尺寸（首帧即准），没有就让它量容器 */
function fit(): void {
  if (phase.value !== 'live') return
  const box = solvedBox()
  if (box) fitAppSurfacePreview(props.appId, box)
  else fitAppSurfacePreview(props.appId)
}

/** 卡片尺寸随窗口 / 卡片数变化：容器尺寸变了就重算缩放（实例布局尺寸不变） */
let observer: ResizeObserver | null = null

function observeSurface(): void {
  const box = surfaceEl.value
  if (!box || typeof ResizeObserver === 'undefined') return
  // 解算尺寸只保证**首帧**：它来自卡片带的测量结果，而卡片盒子的真实尺寸还会因
  // 窗口缩放 / 卡片增减 / 字号档位（信息条高度）变化。观察器必须常驻，并用 DOM
  // 实测值重算（fit() 走解算值，观察器走实测值）——否则首帧算错一次就永久错下去。
  observer = new ResizeObserver(() => fitAppSurfacePreview(props.appId))
  observer.observe(box)
}

/**
 * 盯着挂载点的子节点：实例在 / 不在，是缩略区显示真实画面还是品牌卡的唯一事实。
 *
 * 实例离开卡片不只有「点卡切换」一条路径（停用、路由变化、并发换应用、缩放飞回
 * 挂载槽都会），只靠调用方标记漏掉任何一条，卡片就会留下一个白块（用户看到的
 * 「残影」）。移除 → 立刻回品牌卡；加入 → 真实画面（隐藏品牌卡）。
 */
let hostObserver: MutationObserver | null = null

function observeSurfaceHosts(): void {
  const box = surfaceEl.value
  if (!box || typeof MutationObserver === 'undefined') return
  hostObserver = new MutationObserver(() => {
    const hasHost = box.childElementCount > 0
    if (hasHost) {
      phase.value = 'live'
      return
    }
    if (phase.value === 'live') phase.value = 'fallback'
  })
  hostObserver.observe(box, { childList: true })
}

/** 解算尺寸已就绪再搬实例：品牌卡先占位，避免先按兜底尺寸缩一次再跳 */
function presentWithSolvedBox(): boolean {
  if (!canPresent()) return false
  const box = surfaceEl.value
  const solved = solvedBox()
  if (!box || !solved) return false
  if (!presentAppSurfaceInPreview(props.appId, box, solved)) return false
  phase.value = 'live'
  observeSurface()
  return true
}

/** 兜底：卡片带量不到解算尺寸时，让注册表按容器 DOM 实测 */
function presentWithMeasuredBox(): boolean {
  if (!canPresent()) return phase.value === 'live'
  const box = surfaceEl.value
  if (!box || phase.value === 'live') return phase.value === 'live'
  if (!presentAppSurfaceInPreview(props.appId, box)) return false
  phase.value = 'live'
  observeSurface()
  return true
}

/**
 * 打开多任务时卡片带会先量一次尺寸，`thumbWidth/Height` 在同一轮渲染里随后写回。
 * 首帧若直接按兜底尺寸搬实例，等解算值到达还要再缩一次，缩略内容会跟着跳。
 * 因此解算值没到之前只显示品牌卡，下一帧再兜底量容器。
 */
let fallbackRaf = 0

/** 解算值可能晚一帧：先按解算值搬，拿不到再让下一帧按容器实测兜底 */
function presentWhenPossible(): void {
  if (presentWithSolvedBox()) return
  if (fallbackRaf !== 0) return
  fallbackRaf = requestAnimationFrame(() => {
    fallbackRaf = 0
    if (phase.value === 'live' || !canPresent()) return
    if (!presentWithSolvedBox()) presentWithMeasuredBox()
  })
}

onMounted(() => {
  observeSurfaceHosts()
  if (!surfaceEl.value) return
  if (props.deferred === true) return
  presentWhenPossible()
})

// 卡片数 / 窗口尺寸变化 → 解算结果变化 → 重算缩放（不必等 ResizeObserver）
watch(
  () => [props.thumbWidth, props.thumbHeight] as const,
  () => {
    if (phase.value === 'live') {
      fit()
      return
    }
    if (!canPresent()) return
    if (presentWithSolvedBox() && fallbackRaf !== 0) {
      cancelAnimationFrame(fallbackRaf)
      fallbackRaf = 0
    }
  },
)

// `deferred` 解除：实例已停在缩略区的矩形上，卡片接手把它收进来。
// 多任务层入场的前台卡在整个开层期间保持 `deferred`（实例停靠在槽里、由飞行层定位），
// 这里覆盖的是其余动态解除的场景；交接那一帧没有可见变化（缩略区不再做淡入）。
watch(
  () => props.deferred,
  (deferred) => {
    if (deferred || phase.value === 'live' || !canPresent()) return
    presentWhenPossible()
  },
)

onBeforeUnmount(() => {
  if (fallbackRaf !== 0) {
    cancelAnimationFrame(fallbackRaf)
    fallbackRaf = 0
  }
  observer?.disconnect()
  observer = null
  hostObserver?.disconnect()
  hostObserver = null
  // 卡片卸载 = 实例回后台（保留实例，不销毁）；已切到挂载槽 / 已停用时是 no-op
  leaveAppSurfacePreview(props.appId)
})
</script>

<style scoped>
/* 预览容器：填满卡片缩略区（父级 .ts-thumb 是 position:relative）。
   contain: layout paint 把实例的布局与绘制关在卡片盒子里——应用内的
   position:fixed / 绝对定位弹层不会逃出卡片，也不会反过来撑高卡片。 */
.app-live {
  position: absolute;
  inset: 0;
  overflow: hidden;
  contain: layout paint;
}

/* 品牌卡 fallback：与真实画面对齐同一盒子，切换不引起任何布局变化。
   实例在场即隐藏（瞬时）；实例被搬走 / 停用时瞬时出现——从白块淡入会留下可见空帧。 */
.app-live-fallback {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  pointer-events: none;
}
.app-live-fallback.is-hidden {
  opacity: 0;
}

/* 实例容器挂载点：填满容器 + 裁切。
   **不做淡入**：实例进卡片只有两条路——多任务层入场前（层还不可见）搬进来，
   或从挂载槽缩放飞进来（落地时已经停在缩略区的矩形上）。淡入只会把「已经看得见
   的页面」先清成透明再淡回来（用户反馈的闪烁）。 */
.app-live-surface {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  overflow: hidden;
  pointer-events: none;
}
</style>
