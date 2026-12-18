<template>
  <!-- 全屏多任务层（安卓 recents 形态）：背景是虚化底，前景是运行中应用的大卡片。
       前台实例会被搬进自己的卡（缩略区展示真实页面），背景只剩壳的壁纸层。
       Teleport 到 body：壳根是 overflow:hidden 的定高 flex，且应用内容自带层叠上下文，
       留在里面会被裁掉 / 被应用弹层压住；全屏层必须独立于这两者。 -->
  <Teleport to="body">
    <!-- 进出场由 `entering` / `leaving` 两个状态驱动（不用 <Transition>）：
         Vue 的离场过渡会在**开始时就卸载层内的卡片组件**（先卸动态子节点，再播过渡），
         卡片里的实例会被立刻摘走、缩略区在淡出期间变空。显式保持挂载到淡出结束，
         卡片内容才和层一起淡出。 -->
    <div
      v-if="open || leaving"
      ref="rootEl"
      class="ts-root"
      :class="{ 'is-entering': entering, 'is-leaving': leaving }"
      role="dialog"
      aria-modal="true"
      :aria-label="t('shell.recents.title')"
      tabindex="-1"
      @keydown.esc.stop="close"
      @click="onBackdropClick"
    >
        <!-- 虚化背景（纯视觉层；点击退出统一由根节点的 onBackdropClick 判定）。
             模糊（.ts-scrim）与压暗（.ts-dim）分开：模糊层不做透明度过渡（见样式注释）。 -->
        <div class="ts-scrim"></div>
        <div class="ts-dim" aria-hidden="true"></div>

        <div class="ts-inner">
          <header class="ts-head" data-ts-keep>
            <h2 class="ts-title">{{ t('shell.recents.title') }}</h2>
            <span class="ts-count"
              >{{ state.cards.value.length }} {{ t('shell.recents.countUnit') }}</span
            >
            <span class="grow"></span>
            <button v-if="state.cards.value.length" class="shell-mini danger" @click="closeAll">
              <ShellIcon name="trash" :size="12" /> {{ t('shell.recents.closeAll') }}
            </button>
            <button class="ts-close" :aria-label="t('shell.recents.close')" @click="close">
              <ShellIcon name="x" :size="16" />
            </button>
          </header>

          <!-- 卡片带：卡片数决定卡片尺寸（2026-10-23 用户裁决，修正上一版反方向）。
               1 张 = 带内最大卡居中，但封顶「两张卡时的格宽」（2026-11-01 用户裁决）；
               越多越小，最小只缩到「3 列 × 2 行」的格子；
               第 7 张起不再缩小，改为纵向滚动（解算见 composables/recentsLayout.ts）。
               缩略区 = **真实实例的当前页面**（2026-10-30 用户裁决）：宿主把保活实例
               搬进卡片、按整幅尺寸**等比缩小到整幅可见**（contain：比例不一致时居中留边，
               不裁切；2026-11-04 用户裁决取代 cover；不重排 / 终端不 resize / 滚动与输入原样），
               不是截图 / 不是 DOM 克隆 / 不是应用自绘预览面；卡片里的实例 inert，
               多任务层收起后回后台（脱离文档不渲染）。系统页卡没有实例，保持品牌卡。 -->
          <div
            ref="bandEl"
            class="ts-cards"
            :class="{
              'is-empty': !renderKeys.length,
              'is-scrolling': scrolls,
              'is-clearing': clearingAll,
            }"
            :style="bandStyle"
            role="list"
          >
            <article
              v-for="(key, i) in renderKeys"
              :key="key"
              class="ts-card"
              :class="{
                active: key === state.activeCard.value,
                'is-closing': ghosts.has(key),
              }"
              :style="cardStyle(i)"
              :inert="ghosts.has(key)"
              role="listitem"
              data-ts-keep
            >
              <!-- 信息条在卡片顶部（2026-10-20 用户裁决）：图标打头 + 名称；
                   关闭键压在条右端（.ts-card-x 是 article 的兄弟，按钮不能嵌套按钮）。
                   「运行中」不再用 chip 重复——后台卡默认就是在跑，只有异常态才提示。 -->
              <div class="ts-meta">
                <ShellAppTile
                  v-if="kindOf(key) === 'app'"
                  :icon="entryOf(key)?.icon ?? 'grid'"
                  :plugin-id="idOf(key)"
                  :icon-file="entryOf(key)?.iconFile"
                  :tone="toneOf(key)"
                  :size="30"
                />
                <span v-else class="glyph-box tone-system ts-sys-mini">
                  <ShellIcon :name="sysIconOf(key)" :size="15" :stroke-width="1.7" />
                </span>
                <span class="ts-nm truncate">{{ state.cardTitleOf(key) }}</span>
                <!-- 只有降级 / 待审批 / 错误这类需要用户注意的状态才显示 -->
                <span v-if="chipTextOf(key)" class="shell-chip" :class="chipOf(key)">
                  {{ chipTextOf(key) }}
                </span>
              </div>
              <!-- 系统页卡缩略区：渐变底 + 图标（**.ts-thumb 不能挂 tone-system**：
                   tone 类带 1px 边框，渐变背景会在边框环里按 background-origin 重绘，
                   底部 1px 露出渐变起点色 = 一条彩色细线）。 -->
              <div class="ts-thumb" :style="kindOf(key) === 'app' ? undefined : thumbStyle()">
                <!-- app 卡：保活实例本身（宿主搬进卡片并等比缩放；实例缺失 → 品牌卡 fallback）。
                     缩略区尺寸由解算结果直接传入（首帧即准，避免卡片带还没写成
                     `--ts-card-w` 时先按兜底三等分缩一次再跳）；容器尺寸变化仍由
                     AppSurfaceTile 的 ResizeObserver 按 DOM 实测量校正。
                     打开层时的前台应用 `deferred`：实例在挂载槽里原地缩放到本卡位置，
                     全程不搬进卡片（搬动会让缩略区空白几帧，见 startOpenFlight）。 -->
                <AppSurfaceTile
                  v-if="kindOf(key) === 'app'"
                  :app-id="idOf(key)"
                  :icon="entryOf(key)?.icon ?? 'grid'"
                  :icon-file="entryOf(key)?.iconFile"
                  :tone="toneOf(key)"
                  :thumb-width="thumbSize.width"
                  :thumb-height="thumbSize.height"
                  :deferred="originKey === key"
                />
                <!-- 系统页卡：没有 app bundle，保持品牌渐变 + 36px glyph -->
                <span v-else class="glyph-box tone-system ts-sys-glyph">
                  <ShellIcon :name="sysIconOf(key)" :size="36" :stroke-width="1.5" />
                </span>
              </div>
              <!-- 唯一打开动作：覆盖整张卡的绝对定位空按钮（视觉层 pointer-events:none）。
                   预览面可能包含应用自绘的任意 DOM，不能再嵌进 button（嵌套交互元素
                   会让键盘与读屏出错）；aria-label / aria-current 保持原语义。 -->
              <button
                class="ts-card-main"
                :aria-label="t('shell.recents.open', { name: state.cardTitleOf(key) })"
                :aria-current="key === state.activeCard.value ? 'true' : undefined"
                @click="switchTo(key)"
              ></button>
              <!-- 单关：只移除这一张，全屏层留在原处继续处理下一张 -->
              <button
                class="ts-card-x"
                :title="
                  kindOf(key) === 'app'
                    ? t('shell.recents.stopInstance')
                    : t('shell.recents.closePage')
                "
                :aria-label="t('shell.recents.closeOne', { name: state.cardTitleOf(key) })"
                @click="closeCard(key)"
              >
                <ShellIcon name="x" :size="13" />
              </button>
            </article>

            <!-- 空态：图标 + 一行说明，居中于卡片带——孤零零一句文字落在左上角
                 网格格里，读起来像页面没加载完 -->
            <div v-if="!renderKeys.length" class="ts-empty">
              <span class="ts-empty-ic">
                <ShellIcon name="recents" :size="26" :stroke-width="1.4" />
              </span>
              <p class="ts-empty-t">{{ t('shell.recents.empty') }}</p>
            </div>
          </div>
        </div>
      </div>
  </Teleport>
</template>

<script setup lang="ts">
/**
 * ShellTaskSwitcher — 全屏多任务（安卓 recents 形态）
 *
 * 主屏不铺「正在运行」区（用户裁决 2026-10-17），打开过 / 后台运行的面统一在这个
 * 全屏层里呈现：背景是**虚化**底（前景实例会被搬走，背景只剩壳的壁纸层），前景是
 * 每个应用一张大卡片（卡片数决定尺寸：少卡大、多卡小，见 `recentsLayout`），点卡片
 * 切回（应用续接离开时那一页），卡片顶部信息条（图标 + 名称）右端 ✕ 关闭单个实例，
 * 头部「全部关闭」一键清场；点空白 / ✕ / Esc 收起。
 *
 * 缩略区（2026-10-30 用户裁决）：app 卡展示**真实实例的当前页面**——`AppSurfaceTile`
 * 请求挂载层把保活实例搬进卡片、按整幅尺寸等比缩小到整幅可见（contain，居中留边，
 * 2026-11-04 用户裁决取代 cover 裁切）；系统页卡没有实例，保持品牌
 * 渐变 + 36px glyph。代价：多任务层打开期间所有运行中应用都会重新渲染（收起即回
 * 后台不渲染）。
 *
 * 槽 ↔ 卡之间不做瞬移：前台实例在层入场时**缩放飞进**自己的卡（`startOpenFlight`），
 * 收起 / 切换时该回槽的实例**缩放飞回**（`beginLeaveFlight`），与层的淡入淡出同时进行
 * （机制见 `mount/appSurfaceFlight.ts`）。切到别的应用时挂载槽等目标实例落地后再
 * 与旧实例换位（`AppMountSlot`），本层只在落地后把实例交回槽。
 *
 * 归属（AGENTS §5.1）：纯注册表投影 + 动作机械转发；卡清单与关闭语义唯一实现在
 * `useShellState`（activateCard 带页面续接、closeCard = 真停用），本组件不复制编排。
 */
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { SYS_PAGES, chipMetaOf, type AppTone } from '../composables/state'
import { useShellState } from '../composables/useShellState'
import { useShellApps } from '../composables/useShellApps'
import {
  RECENTS_CARD_CHROME,
  RECENTS_CARD_INSET,
  RECENTS_MAX_COLS,
  RECENTS_MAX_VISIBLE_ROWS,
  normalizePreviewAspect,
  recentsCardPlacement,
  recentsCardSize,
  recentsThumbSize,
  recentsTrackCount,
  type RecentsBand,
  type RecentsCardMetrics,
} from '../composables/recentsLayout'
import ShellIcon from './ShellIcon.vue'
import ShellAppTile from './ShellAppTile.vue'
import AppSurfaceTile from '../mount/AppSurfaceTile.vue'
import {
  appViewportAspect,
  detachAppBundle,
  flyAppSurfaceToPreview,
  flyAppSurfaceToSlot,
  hasAppSurface,
  returnAppSurfaceToSlot,
  veilAppSurfaceSlot,
} from '../mount/useAppMount'
import type { SurfaceBox } from '../mount/appSurfaceFlight'
import { createLayerFade, layerFadeDurationMs } from '../mount/layerFade'
import { logger } from '@/utils/frontendLogger'
import type { CardKey } from '../types'
import type { ShellAppEntry } from '../composables/useShellApps'

const { t } = useI18n()
const state = useShellState()
const appsStore = useShellApps()

const open = computed(() => state.recentsOpen.value)
const rootEl = ref<HTMLElement | null>(null)
const bandEl = ref<HTMLElement | null>(null)

/** 层正在入场（以 1% 不透明度插入，卡片与实例完成首绘后再淡入） */
const entering = ref(false)
/** 层正在离场（淡出中；淡出结束才卸载，卡片内容跟着层一起走） */
const leaving = ref(false)
let leaveTimer: ReturnType<typeof setTimeout> | null = null
/** 入场等待（scheduleReveal）挂起的定时器；卸载时清掉 */
let revealTimer: ReturnType<typeof setTimeout> | null = null
/** 组件是否仍在（rAF / 定时器可能在卸载之后才到点） */
let alive = true
/** 离场兜底：逐帧补间迟迟走不完（窗口被隐藏时 rAF 停摆）也必须卸载层 */
const LEAVE_END_GRACE_MS = 80

/**
 * 层的淡入淡出（压暗层 + 内容层；模糊层不做，见样式注释）。
 *
 * 逐帧写 opacity，**不用 CSS opacity 过渡**：WebKitGTK 在合成器驱动的 opacity 动画
 * 结束那一帧会回放动画第一帧（淡入结束后闪一帧半透明 / 淡出结束后卡片又闪一帧），
 * 见 `mount/layerFade.ts`。
 */
const layerFade = createLayerFade(() => [
  rootEl.value?.querySelector<HTMLElement>('.ts-dim') ?? null,
  rootEl.value?.querySelector<HTMLElement>('.ts-inner') ?? null,
])


/**
 * 离场终点：卸载层（卡片组件卸载时把还在卡里的实例摘回后台）
 *
 * @param detachParked 是否摘走停在槽里（卡片位置）的原前台页。淡出途中被重新打开
 *   时传 false：层不卸载，那一页接着当本轮的前台页（见开合 watcher）。
 */
function finishLeave(detachParked = true): void {
  layerFade.stop()
  if (leaveTimer) {
    clearTimeout(leaveTimer)
    leaveTimer = null
  }
  if (revealTimer) {
    clearTimeout(revealTimer)
    revealTimer = null
  }
  leaving.value = false

  // 停在槽里（卡片位置）的原前台页：层已收起，没人再需要它停在上面 → 回后台
  if (detachParked && originParked) {
    originParked = false
    if (slotOriginAppId) detachAppBundle(slotOriginAppId)
  }
}

/**
 * 卡片带可用尺寸（实测）。卡片宽度 = 数量 + 带尺寸的函数（`recentsLayout`），
 * 所以窗口缩放 / 卡片增减 / 滚动条出现都只需重算一次 computed。
 */
const band = ref<RecentsBand>({ width: 0, height: 0, gap: 0 })

/**
 * 缩略区之外占用的高 / 宽（信息条 + 描边，实测；见 `measureCardChrome`）。
 * 量不到时用 `recentsLayout` 的常量兜底（与 `.ts-meta` / `.ts-card` 的 CSS 同源）。
 */
const cardChrome = ref({ chrome: RECENTS_CARD_CHROME, inset: RECENTS_CARD_INSET })
/** 每量一次带尺寸就刷新一次比例（`appViewportAspect` 读的是挂载注册表，非响应式） */
const metricsTick = ref(0)

/**
 * 卡片形状 = 缩略区（应用整页）比例 + 信息条高度。
 *
 * 比例 = 运行期实测的应用区宽高比（`appViewportAspect`）：缩略区与页面同比例，
 * 卡片里的实例按 contain 缩放（见 `mount/appSurfaceRegistry`）正好**铺满**缩略区，
 * 不留边也不裁切（2026-11-04 用户裁决，取代竖版 3:4 + cover 裁切）。
 * 一个实例都没量到（首帧 / 卡片全是系统页）→ 回默认 16:10。
 */
const metrics = computed<RecentsCardMetrics>(() => {
  void metricsTick.value
  return {
    aspect: normalizePreviewAspect(appViewportAspect()),
    chrome: cardChrome.value.chrome,
    inset: cardChrome.value.inset,
  }
})
/**
 * 关闭渐隐（两种语义，2026-11-12 用户裁决「单关 / 全关各有对应的渐隐」）
 *
 * - **单关（卡片 ×）**：只有这一张原地淡出（200ms，强减速曲线），其余卡纹丝不动；
 *   卡片在渐隐窗口内继续占位，窗口结束后整组一次性落到新尺寸。
 * - **全部关闭**：沿用同一条渐隐，但按卡片顺序逐张 +22ms（封顶 5 步）错峰，每张多
 *   下沉 / 多缩一点、时长收到 130ms——读起来是「一次清场」，不是「连按 N 次单关」。
 *
 * 为什么用「幽灵占位」而不是等动画走完再卸载：数据层的真停用（`useShellState`）在
 * 点击那一刻就开跑，DOM 只是按快照多留一个渐隐窗口——动效不 gate 生命周期
 * （docs/frontend.md §4.3.5）。卡片 key 不变 ⇒ Vue 复用同一个节点，实例停用后缩略区
 * 自然空成卡片底（= 熄屏），不需要额外的占位 DOM。
 */
const CLOSE_FADE_MS = 200
const CLOSE_ALL_FADE_MS = 130
const CLOSE_ALL_STEP_MS = 22
const CLOSE_ALL_MAX_STEPS = 5
const GHOST_TAIL_MS = 30
/** 幽灵兜底释放：数据层迟迟没把卡移走时也不能让卡永远隐身（fail-visible） */
const GHOST_SAFETY_MS = 1600

interface GhostCard {
  /** 关闭前的卡位序号：合并渲染时插回原位，渐隐期间网格几何不重排 */
  rank: number
  /** 交错延迟（全关按序；单关恒 0），同一帧落到元素上供 CSS 过渡取用 */
  delay: number
  /** 渐隐结束的绝对时刻（performance.now 口径） */
  until: number
}

/** 关闭中的卡（数据层已离开或正在离开，DOM 仍在渐隐） */
const ghosts = ref(new Map<CardKey, GhostCard>())
/** 本次是否为「全部关闭」：只影响整组的下沉幅度与时长（CSS 的 is-clearing） */
const clearingAll = ref(false)
const ghostTimers = new Map<CardKey, number>()

/**
 * 本次打开时的卡片顺序快照。
 *
 * 点卡切换应用会同步触发 MRU 置顶（`cards` 重排）并收起本层；若渲染顺序直接跟随
 * `cards`，离场渐隐期间整组卡会先瞬间换位，表现为「后台应用卡片抖一下」。顺序在
 * 每次打开那一刻冻结，下次打开再取最新顺序（首帧由 post watcher 在同帧刷新）。
 */
const orderSnapshot = ref<CardKey[]>([])

/**
 * 渲染清单 = 当前卡 + 关闭中的幽灵卡
 *
 * 幽灵按关闭前的卡位序号插回原位（序号相同时幽灵在前，即它原本的位置）：渐隐期间
 * 网格里仍然是 N 张卡，尺寸 / 末行居中都不变；窗口结束后整组一次性落到 N−1 的
 * 布局，不会出现「卡还在淡出、旁边已经长大」的半截重排。
 */
const renderKeys = computed<CardKey[]>(() => {
  const live = state.cards.value
  const base = orderSnapshot.value.length > 0 ? orderSnapshot.value : live
  const liveSet = new Set(live)
  const ordered: CardKey[] = []
  const seen = new Set<CardKey>()
  for (const key of base) {
    if (liveSet.has(key) && !seen.has(key)) {
      ordered.push(key)
      seen.add(key)
    }
  }
  for (const key of live) {
    if (!seen.has(key)) {
      ordered.push(key)
      seen.add(key)
    }
  }
  if (ghosts.value.size === 0) return ordered
  const entries = ordered.map((key, index) => ({ key, rank: index * 2 + 1 }))
  for (const [key, ghost] of ghosts.value) {
    // 数据层还没把卡移走：活卡自己带 is-closing，不能重复渲染（v-for key 会撞）
    if (!liveSet.has(key)) entries.push({ key, rank: ghost.rank * 2 })
  }
  return entries.sort((a, b) => a.rank - b.rank).map((entry) => entry.key)
})

function clearGhostTimer(key: CardKey): void {
  const timer = ghostTimers.get(key)
  if (timer !== undefined) window.clearTimeout(timer)
  ghostTimers.delete(key)
}

/** 标记关闭中的卡，返回渐隐结束的绝对时刻（调用方据此排释放） */
function markClosing(key: CardKey, rank: number, delay: number, fadeMs: number): number {
  const until = performance.now() + delay + fadeMs + GHOST_TAIL_MS
  ghosts.value.set(key, { rank, delay, until })
  // 兜底释放：真停用迟迟不结束（或压根没把卡移走）时，卡在安全窗口后淡回来，
  // 绝不留下「看不见但一直占着卡位」的假象
  scheduleGhostRelease(key, delay + fadeMs + GHOST_SAFETY_MS)
  return until
}

function scheduleGhostRelease(key: CardKey, afterMs: number): void {
  clearGhostTimer(key)
  ghostTimers.set(
    key,
    window.setTimeout(() => releaseGhost(key), Math.max(0, afterMs)),
  )
}

function releaseGhost(key: CardKey): void {
  clearGhostTimer(key)
  if (ghosts.value.has(key)) ghosts.value.delete(key)
}

/** 收起 / 卸载时清场：重开多任务不能再看到上一轮的幽灵卡 */
function releaseAllGhosts(): void {
  for (const key of [...ghostTimers.keys()]) clearGhostTimer(key)
  if (ghosts.value.size > 0) ghosts.value.clear()
  clearingAll.value = false
}

/**
 * 单卡尺寸（高 + 宽同源解算）。
 *
 * 2026-11-06 用户裁决「卡片有最大最小高度限制，宽度稍微减少，高度加高」：
 * 解算改成**高度优先**，宽度由高度派生（见 `recentsCardSize`）。这里必须一次拿到
 * 高与宽两个值——高度优先下不存在「宽度 → 高度」的反解（旧的 `recentsCardHeight`
 * 已随该口径退役），分开算必然对不上。
 */
const cardSize = computed(() => recentsCardSize(renderKeys.value.length, band.value, metrics.value))
/** 单卡宽度；0 = 还没量到带尺寸 → 交给 CSS 兜底（三等分） */
const cardWidth = computed(() => cardSize.value.width)
/** 卡高：显式喂给 grid-auto-rows，避免引擎把溢出的行压扁 */
const cardHeight = computed(() => cardSize.value.height)
/**
 * 缩略区尺寸（px）——交给 `AppSurfaceTile` 做 contain 缩放。
 *
 * 取 `recentsThumbSize` 而非在组件里再算一遍：口径只能有一处（2026-11-07 修的是
 * 「组件算卡宽−描边、导出函数返回收缩前的按比例宽」两套口径分叉，按后者接线会让
 * 画面横向溢出 12%）。解算未就绪时返回 {0,0} → 交回 DOM 自量
 * （`AppSurfaceTile` 的 ResizeObserver 兜底）。
 */
const thumbSize = computed(() =>
  recentsThumbSize(renderKeys.value.length, band.value, metrics.value),
)
/** 超过可视 2 行 → 改滚动：必须置顶对齐，否则居中的首行会被滚出可视区 */
const scrolls = computed(
  () =>
    renderKeys.value.length > 0 &&
    Math.ceil(renderKeys.value.length / RECENTS_MAX_COLS) > RECENTS_MAX_VISIBLE_ROWS,
)
/** 注入 `--ts-card-w` / `--ts-card-h` / `--ts-card-ratio` / `--ts-tracks` / `--ts-card-aspect`：CSS 不重复尺寸算术 */
const bandStyle = computed<Record<string, string>>(() => {
  const style: Record<string, string> = { '--ts-card-aspect': `${metrics.value.aspect}` }
  if (cardWidth.value > 0 && cardHeight.value > 0) {
    style['--ts-card-w'] = `${cardWidth.value}px`
    style['--ts-card-h'] = `${cardHeight.value}px`
    // 卡片自身比例（≠ 缩略区比例）：未测量时的 aspect-ratio 兜底必须与实测尺寸同比例
    style['--ts-card-ratio'] = `${cardWidth.value} / ${cardHeight.value}`
    style['--ts-tracks'] = String(recentsTrackCount(renderKeys.value.length))
  }
  return style
})

/**
 * 单卡样式：末行不满时的显式居中位置
 *
 * 网格是 6 个半列轨道、每张卡跨 2 轨；末行不满 3 张时由 `recentsCardPlacement`
 * 给出行列（末行 2 张各让半卡、1 张落在正中）。行号显式给，避免自动排布把
 * 位置漂到上一行有空格的地方。
 */
function cardStyle(index: number): Record<string, string | number> {
  const style: Record<string, string | number> = {}
  const placement = recentsCardPlacement(index, renderKeys.value.length)
  if (placement) {
    style.gridRow = placement.row
    style.gridColumn = `${placement.columnStart} / span 2`
  }
  // 关闭中的卡：交错延迟必须与 is-closing 同帧落到元素上，过渡才带 delay
  const ghost = ghosts.value.get(renderKeys.value[index] ?? '')
  if (ghost) style.transitionDelay = `${ghost.delay}ms`
  return style
}

function px(value: string): number {
  const n = Number.parseFloat(value)
  return Number.isFinite(n) ? n : 0
}

/**
 * 量卡片带可用尺寸
 *
 * `clientWidth` / `clientHeight` 已扣滚动条，再扣自身内边距才是卡片真正能用的盒子
 * （内边距留给悬停抬升与焦点环，不能让卡宽把它算进去）。gap 直接读计算值，避免
 * 间距在 CSS / TS 两处各写一份。
 *
 * **不能**改成纯 CSS 的容器查询：WebKitGTK 下 `container-type: size` 的高度解析为 0，
 * 卡片 flex-basis 归零、整层只剩标题（2026-10-23 实测，recentsWiring 锁同条）。
 */
function measureBand(): void {
  const el = bandEl.value
  if (!el) return
  const cs = getComputedStyle(el)
  const next: RecentsBand = {
    width: el.clientWidth - px(cs.paddingLeft) - px(cs.paddingRight),
    height: el.clientHeight - px(cs.paddingTop) - px(cs.paddingBottom),
    gap: px(cs.columnGap) || px(cs.rowGap),
  }
  // 等值短路：数值没变就不写回（否则一次「窗口没变」的 resize 也会让
  // cardSize / thumbSize 全量重算并重渲染整片卡片，F9）
  if (
    next.width !== band.value.width ||
    next.height !== band.value.height ||
    next.gap !== band.value.gap
  ) {
    band.value = next
    // 比例来自运行期实测的应用区（非响应式），带宽变化才需要重新取一次
    metricsTick.value += 1
    // 停在槽里（卡片位置）的前台页：卡片矩形变了，下一帧挪过去
    if (open.value && !entering.value && originParked) {
      requestAnimationFrame(() => startOpenFlight())
    }
  }
  measureCardChrome()
}

/**
 * resize / ResizeObserver 合帧：一帧只量一次
 *
 * 两个入口都会在拖窗口时高频触发；`measureBand` 里有 `getComputedStyle` +
 * `clientWidth/Height` 的强制同步布局，逐事件跑等于每帧多次全量测量（F9）。
 * 打开态的首次测量仍走同步 `measureBand()`（`syncBandAndFocus`），保证首帧就有尺寸。
 */
let measureRaf: number | null = null

function scheduleMeasureBand(): void {
  if (measureRaf !== null) return
  measureRaf = requestAnimationFrame(() => {
    measureRaf = null
    measureBand()
  })
}

/**
 * 量卡片信息条 + 描边实际占掉的高 / 宽。
 *
 * 卡高 = 缩略区高 + 这部分：写成常量的话，改 `.ts-meta` 的内边距 / 图标尺寸就会让
 * 缩略区比例偏掉（页面与缩略区不一致 → contain 又出现留边），所以直接量 DOM。
 */
function measureCardChrome(): void {
  const card = bandEl.value?.querySelector<HTMLElement>('.ts-card')
  const meta = card?.querySelector<HTMLElement>('.ts-meta')
  if (!card || !meta) return
  const cs = getComputedStyle(card)
  const next = {
    chrome: meta.offsetHeight + px(cs.borderTopWidth) + px(cs.borderBottomWidth),
    inset: px(cs.borderLeftWidth) + px(cs.borderRightWidth),
  }
  // 等值短路：数值没变就不触发下游 computed 重算（F9）
  if (next.chrome !== cardChrome.value.chrome || next.inset !== cardChrome.value.inset) {
    cardChrome.value = next
  }
}

/** 老 WebView 没有 ResizeObserver 时靠 window resize 兜底 */
let bandObserver: ResizeObserver | null = null

function observeBand(): void {
  unobserveBand()
  const el = bandEl.value
  if (!el || typeof ResizeObserver === 'undefined') return
  bandObserver = new ResizeObserver(() => scheduleMeasureBand())
  bandObserver.observe(el)
}

function unobserveBand(): void {
  bandObserver?.disconnect()
  bandObserver = null
}

/**
 * 系统页卡缩略区品牌渐变底：tone 固定 system 的语义色（与 tone-system 类同源）。
 * app 卡的品牌渐变 fallback 由 `AppSurfaceTile` 自绘（同一条公式，单一实现）。
 */
function thumbStyle(): Record<string, string> {
  const accent = 'var(--color-info)'
  return {
    background: `linear-gradient(160deg, ${accent} 0%, color-mix(in srgb, ${accent} 14%, var(--bg-sidebar)) 55%, var(--bg-sidebar) 100%)`,
  }
}

/**
 * 打开即量卡片带并跟踪尺寸变化，关闭即断开；顺便把焦点收进全屏层
 * （否则 Tab 还会走背后的工具栏 / 应用内容——全屏层是模态的）。
 */
function syncBandAndFocus(): void {
  if (!open.value) {
    unobserveBand()
    // 层收起 = 本轮关闭动效的终点：幽灵与交错标志不能留给下一次打开
    releaseAllGhosts()
    // 槽里留着的是「没有卡片的服务型应用」：开层时淡出过，收起时恢复
    veilAppSurfaceSlot(false)
    return
  }
  orderSnapshot.value = state.cards.value.slice()

  markOrigin()
  // 有卡片的前台应用：实例在层入场时缩放飞进自己的卡（startOpenFlight），槽里不留东西。
  // 没有卡片的服务型应用留在槽里，与层同节奏淡出（它无处可飞）。
  veilAppSurfaceSlot(slotOriginAppId === null)
  measureBand()
  observeBand()
  rootEl.value?.focus()
  scheduleReveal()
}

/**
 * 入场准备：等卡片与卡内实例**完成首绘**再淡入。
 *
 * 实机录屏（2026-12-13）：层开始淡入的头两帧里卡片还没画出来（只有虚化底 + 正在缩小的
 * 前台页），第三帧才带着应用页面突然出现——用户看到的「卡片从默认色跳成应用页面」。
 * 卡片里是重应用实例，WebKitGTK 的光栅化排在后面；完全透明（opacity: 0）的层还可能被
 * 直接跳过不画。所以：
 * - 层以 **1% 不透明度**插入（视觉上不可见，但 WebKit 会画它）；
 * - 量出首帧（样式 + 布局 + 绘制）的实际耗时，超出空载阈值就多等一帧，
 *   让瓦片画完再一起淡入、起跑飞行。等待期间前台页原样不动。
 *
 * 等待是**有感的迟钝**（打开多任务层 0.2s 内没有任何反馈），所以只有首帧确实慢过
 * 空载阈值才多等，且再等不超过一帧的量级——原实现按 `cost×3` 猜、上限 160ms，
 * 实测 108 次日志里 `cost` p50=18ms、p90=50ms、max=155ms，`hold` 经常顶满 160ms，
 * 等于每次打开都先静默 0.1–0.16s。现在把「首帧慢」的证据留给下一帧，最多再等
 * 一帧（约 16ms 量级），宁可早淡入也不把等待堆在用户点击之后。
 */
const PREP_COST_FREE_MS = 8
/** 首帧慢时最多再等一帧量级（ms）；不是按 cost 倍增的猜测等待 */
const PREP_HOLD_MAX_MS = 48

function prepHoldMs(costMs: number): number {
  if (!(costMs > PREP_COST_FREE_MS)) return 0
  return PREP_HOLD_MAX_MS
}

function scheduleReveal(): void {
  requestAnimationFrame(() => {
    const frameStart = performance.now()
    requestAnimationFrame(() => {
      if (!alive) return
      // 两次 rAF 之间 = 帧 1 的样式 + 布局 + 绘制（含一次 vsync 等待）。
      // 用真实的帧间隔而不是写死 17ms：高刷 / 低刷屏上 17ms 假设会系统性偏掉。
      const frameMs = Math.max(0, performance.now() - frameStart)
      const costMs = Math.max(0, frameMs - (frameMs > 0 ? Math.min(frameMs, 17) : 0))
      const holdMs = prepHoldMs(costMs)
      // 校准用：实机日志里看 cost / hold 是否与录屏里卡片出现的时刻对得上
      logger.log(`[Recents] prep cost=${costMs.toFixed(1)}ms hold=${holdMs}ms`)
      const reveal = () => {
        revealTimer = null
        // 等待期间层已收起 / 组件已卸载：不再淡入，也不起跑
        if (!alive || !rootEl.value || !open.value) return
        entering.value = false
        layerFade.run(1)
        startOpenFlight()
      }
      if (holdMs <= 0) {
        reveal()
        return
      }
      revealTimer = setTimeout(() => {
        if (alive) requestAnimationFrame(reveal)
      }, holdMs)
    })
  })
}

/**
 * 打开时处于前台的卡片（实例正在挂载槽里，层入场时缩放飞进这张卡）。
 *
 * 只认「有卡的 app」：服务型应用不入卡，实例留在槽里不动；系统页没有实例。
 */
let slotOriginAppId: string | null = null

/** 打开时前台应用的卡 key：这张卡的缩略区暂缓接手（`AppSurfaceTile.deferred`），等飞行落地 */
const originKey = ref<CardKey | null>(null)

/** 本次离场是否已起飞（起飞只做一次，见 `beginLeaveFlight` 的 sync watcher） */
let leaveFlightStarted = false
/** 原前台页已落地、正停在槽里（卡片位置）：层收起时由本层送回后台 */
let originParked = false

function activeAppCardId(): string | null {
  const key = state.activeCard.value
  if (!key || kindOf(key) !== 'app') return null
  return state.cards.value.includes(key) ? idOf(key) : null
}

/**
 * 记下本轮打开时的前台应用（层入场时原地飞进自己那张卡的那一个）。
 *
 * 必须在**首次渲染之前**同步完成（开合 watcher 里 `flush: 'sync'` 调它）：卡片的
 * `deferred` 来自 `originKey`，晚一拍设置，首帧挂载的卡片就会把还在挂载槽里的前台
 * 实例搬进缩略区——整页在入场准备期间消失，随后卡片里只剩品牌占位（2026-12-13
 * 实机录屏：第二次及以后打开多任务层时页面消失约 150ms）。
 */
function markOrigin(): void {
  const next = activeAppCardId()
  // 换前台了：上一页若还停在槽里（卡片位置），由它自己的卡片接手，本层不再负责
  if (next !== slotOriginAppId) originParked = false
  slotOriginAppId = next
  originKey.value = next ? `app:${next}` : null
  leaveFlightStarted = false
}

/** 卡片缩略区盒子在视口里的矩形（飞行落点）；量不到（未布局 / 卡片不在）→ null */
function thumbBox(appId: string): SurfaceBox | null {
  const el = bandEl.value?.querySelector<HTMLElement>(
    `[data-app-id="${appId}"] .app-live-surface`,
  )
  if (!el) return null
  const rect = el.getBoundingClientRect()
  if (!(rect.width > 0) || !(rect.height > 0)) return null
  return { left: rect.left, top: rect.top, width: rect.width, height: rect.height }
}

/**
 * 层入场：前台实例从挂载槽**原地缩放**到自己的卡（不离开槽、不重新挂载）。
 *
 * 整页缩小落进卡片，虚化底与其它卡片同时淡入。重新挂载会让整页头几帧空白
 * （2026-12-13 实机录屏：打开多任务层时页面消失、露出壁纸），原地缩放则始终有画面。
 * 落地后实例停在槽里（卡片位置）直到层收起；后台实例由各卡片自己搬进卡片。
 */
function startOpenFlight(): void {
  const appId = slotOriginAppId
  if (!open.value || !rootEl.value || !appId || !hasAppSurface(appId)) return
  const box = thumbBox(appId)
  if (!box) return
  flyAppSurfaceToPreview(appId, box, () => {
    // 落地：前台页**停在槽里**（卡片位置），不搬进卡片——搬动会让缩略区空白几帧。
    // 卡片因此全程 deferred（品牌卡垫在下面，被停靠的页面盖住）。
    if (rootEl.value) originParked = true
    else detachAppBundle(appId)
  })
}

/**
 * 层离场：该回挂载槽的实例从卡片**缩放飞回槽**，与层的淡出同时进行。
 *
 * - 切到已有实例的应用：目标实例飞回槽（`AppMountSlot` 等它落地后再与旧实例换位）；
 * - 普通收起 / 切回同一张卡：原前台实例飞回槽；
 * - 目标应用还没有实例（首次装载）：原前台页先飞回槽顶位，新实例暂存就绪后同帧
 *   换位——装载期不露壁纸；
 * - 回主屏 / 系统页：槽不需要实例，原前台页留在卡里随层淡出。
 *
 * 必须**同步**起飞（`flush: 'sync'`）：挂载槽的 appId watcher 在同一轮就要看到
 * 「目标还在飞」，否则它会先把实例搬进槽，卡片内容瞬间变空。
 */
function beginLeaveFlight(): void {
  if (leaveFlightStarted) return
  const active = state.activeCard.value
  if (!active || kindOf(active) !== 'app') return
  // 只有多任务卡里的应用需要飞回槽：服务型应用没有卡，收起层时它本来就在槽里，
  // 抬到淡出的层之上会整页突然跳出来（正确路径是 veil 恢复后由层淡出让位）。
  if (!state.cards.value.includes(active)) return
  const activeId = idOf(active)
  let flyId: string | null = null
  if (hasAppSurface(activeId)) flyId = activeId
  else if (slotOriginAppId && slotOriginAppId !== activeId && hasAppSurface(slotOriginAppId)) {
    flyId = slotOriginAppId
  }
  if (!flyId) return
  leaveFlightStarted = true
  if (flyId === slotOriginAppId) originParked = false
  flyAppSurfaceToSlot(flyId, () => settleSlotBound(flyId))
}

/** 落地时槽是否还需要这个实例（飞行途中用户可能又切走了） */
function slotWants(appId: string): boolean {
  const active = state.activeCard.value
  if (active === `app:${appId}`) return true
  // 目标应用首次装载：原前台页顶住槽位，等新实例就绪
  return appId === slotOriginAppId && active !== null && kindOf(active) === 'app'
}

function settleSlotBound(appId: string): void {
  if (slotWants(appId)) returnAppSurfaceToSlot(appId)
  else detachAppBundle(appId)
}

// 层开合：同步处理（早于挂载槽的 appId watcher 与本层重渲染）
watch(
  open,
  (isOpen, wasOpen) => {
    if (isOpen) {
      // 重新打开：先以透明态插入（已挂载 = 淡出途中被拉回来，直接接着淡入，不闪）
      if (!rootEl.value) entering.value = true
      // 淡出途中被拉回来：不卸载层，也不摘走停在槽里的原前台页（它接着当本轮的前台页）
      if (leaving.value) finishLeave(false)
      // 前台卡必须在首帧就是 deferred（卡片首帧挂载就会去槽里搬实例）
      markOrigin()

      return
    }
    if (!wasOpen) return
    beginLeaveFlight()
    leaving.value = true

    // 淡出结束后才卸载层（卡片组件与卡内实例跟着层一起走），见模板注释。
    // 动效关闭 / 量不到时长时 run 同步到点 → 立即收；否则逐帧淡出 + 兜底定时器。
    layerFade.run(0, () => finishLeave())
    if (leaving.value) {
      leaveTimer = setTimeout(() => finishLeave(), layerFadeDurationMs() + LEAVE_END_GRACE_MS)
    }
  },
  { flush: 'sync' },
)

// 开合时同步：`flush: 'post'` 保证 `v-if` 插入的元素在回调里已经存在（不用手工 nextTick）
watch(open, syncBandAndFocus, { flush: 'post' })

onMounted(() => {
  window.addEventListener('resize', scheduleMeasureBand)
  // 覆盖「挂载时全屏层已经打开」的形态（immediate 观感上拿不到 ref，交给挂载钩子）
  syncBandAndFocus()
})

onBeforeUnmount(() => {
  alive = false
  layerFade.stop()
  window.removeEventListener('resize', scheduleMeasureBand)
  if (measureRaf !== null) {
    cancelAnimationFrame(measureRaf)
    measureRaf = null
  }
  if (leaveTimer) {
    clearTimeout(leaveTimer)
    leaveTimer = null
  }
  unobserveBand()
  releaseAllGhosts()
  veilAppSurfaceSlot(false)
  if (originParked) {
    originParked = false
    if (slotOriginAppId) detachAppBundle(slotOriginAppId)
  }
})

// ---- 卡片 key 解析（面 key = 'app:<pluginId>' / 'sys:<pageId>'） ----
function kindOf(key: CardKey): 'app' | 'sys' {
  return key.startsWith('app:') ? 'app' : 'sys'
}
function idOf(key: CardKey): string {
  return key.slice(key.indexOf(':') + 1)
}
function sysIconOf(key: CardKey): string {
  return SYS_PAGES.find((s) => s.id === idOf(key))?.icon ?? 'grid'
}
function entryOf(key: CardKey): ShellAppEntry | undefined {
  return kindOf(key) === 'app' ? appsStore.appOf(idOf(key)) : undefined
}
function toneOf(key: CardKey): AppTone | 'system' {
  return appsStore.tones.value[idOf(key)] ?? 'system'
}

/** 状态 chip（应用取真实 PluginState 归并档；系统页无运行态）
 *
 * 「运行中」不作为 chip 展示（后台应用卡默认就是在跑，重复一遍是噪声）；
 * 只保留降级 / 待审批 / 错误这类需要用户注意的状态。
 */
function chipTextOf(key: CardKey): string {
  if (kindOf(key) !== 'app') return ''
  const st = appsStore.displayStates.value[idOf(key)] ?? ''
  if (!st || st === 'running') return ''
  const meta = chipMetaOf(st)
  return meta ? t(meta.textKey) : ''
}
function chipOf(key: CardKey): string {
  if (kindOf(key) !== 'app') return ''
  return chipMetaOf(appsStore.displayStates.value[idOf(key)] ?? '')?.cls ?? ''
}

/**
 * 点空白退出（安卓多任务同款）：只有点在「卡片 / 顶部操作条」之外才收起全屏层。
 *
 * 用根节点一次事件委托判定，而不是给 scrim / 卡片带各挂 `@click.self`：`.ts-inner`
 * 盖住了 `.ts-scrim`，且卡片带是可横向滚动的容器——分散挂会在「卡片之间的空隙」
 * 整片失效（那正是用户最常点的空白区）。
 */
function onBackdropClick(e: MouseEvent): void {
  const target = e.target as Element | null
  if (target?.closest('[data-ts-keep]')) return
  close()
}

function switchTo(key: CardKey): void {
  // 实例去向由 `beginLeaveFlight` 按收起那一刻的 activeCard 判定（缩放飞回挂载槽）
  state.activateCard(key)
}
async function closeCard(key: CardKey): Promise<void> {
  if (ghosts.value.has(key)) return
  // 视觉立刻开始渐隐；真停用同时开跑（不 gate 生命周期）
  const until = markClosing(key, Math.max(0, renderKeys.value.indexOf(key)), 0, CLOSE_FADE_MS)
  const ok = await state.closeCard(key)
  if (ok !== true) {
    // 停用失败：卡片与运行面保留（提示由 useShellState 统一发出），视觉随之淡回
    releaseGhost(key)
    return
  }
  // 数据已离场：幽灵留到渐隐结束，布局在窗口之后一次性落位
  scheduleGhostRelease(key, until - performance.now())
}

function closeAll(): void {
  if (clearingAll.value) return
  const keys = renderKeys.value.slice()
  if (keys.length === 0) return
  clearingAll.value = true
  // 两张以上才错峰：只有一张时它就是一次单关，不该多等一步
  const deadlines: Array<[CardKey, number]> = keys.map((key, index) => {
    const delay = keys.length > 1 ? Math.min(index, CLOSE_ALL_MAX_STEPS) * CLOSE_ALL_STEP_MS : 0
    return [key, markClosing(key, index, delay, CLOSE_ALL_FADE_MS)]
  })
  void Promise.resolve(state.stopAllCards()).then(() => {
    for (const [key, until] of deadlines) {
      // 停用失败被保留的卡：立刻撤回幽灵（卡回来）；已关闭的跑到渐隐结束
      if (state.cards.value.includes(key)) releaseGhost(key)
      else scheduleGhostRelease(key, until - performance.now())
    }
    clearingAll.value = false
  })
}
function close(): void {
  state.recentsOpen.value = false
}
</script>

<style scoped>
.ts-root {
  position: fixed;
  inset: 0;
  /* 层序：盖住工具栏（30）与应用内容，但让模态对话框（50）、启动屏（100）与
     授权闸门（9999）压在上面——多任务是"浏览"，不该挡住必须应答的安全弹窗 */
  z-index: var(--z-switcher);
  display: flex;
  flex-direction: column;
  outline: none;
}
/* 整层淡入 / 淡出只动 opacity，且**不挂在根上**：根的 opacity < 1（或 will-change:
   opacity）会让它变成 backdrop root，`.ts-scrim` 的 backdrop-filter 在过渡期间就拍不到
   背后的内容——模糊会失效（2026-12-13 实机回归）。
   淡入淡出由脚本逐帧写 opacity（`layerFade`），这里**不写 opacity 过渡**：WebKitGTK
   在合成器驱动的 opacity 动画结束那一帧会回放动画第一帧（淡入结束后闪一帧半透明）。
   卡片保持静止：入场时前台页面正缩放飞进自己的卡（落点按卡片的静止矩形算），
   卡片带不能再各自上浮——目标矩形在动，落地就会错位。 */
/* 入场：先以 1% 不透明度插入（不是 0——完全透明的层 WebKit 可能直接不画），等卡片
   与实例完成首绘后再淡入（scheduleReveal）。
   离场：淡出期间保持挂载，卡片内容与层一起淡出（见模板注释）。 */
.ts-root.is-entering .ts-dim,
.ts-root.is-entering .ts-inner {
  opacity: 0.01;
}
.ts-root.is-leaving .ts-dim,
.ts-root.is-leaving .ts-inner {
  opacity: 0;
}
/* 全屏层 Teleport 到 body，已不在 .shell-root 内——共享焦点环选择器够不到这里，
   按钮补一份同形态焦点环（键盘可达的控件必须有可见焦点） */
.ts-root button:focus-visible {
  outline: var(--focus-ring-width) solid var(--focus-ring-color);
  outline-offset: var(--focus-ring-offset);
}

/* 覆盖层按钮与卡边同尺寸：默认 2px 外扩的焦点环会被卡片 overflow:hidden 裁掉，
   改为内缩 3px 画在卡内（环宽 2px 完整可见，形态与上行一致）。 */
.ts-root .ts-card-main:focus-visible {
  outline-offset: -3px;
}

/* 虚化背景 = 模糊层 + 压暗层（安卓 recents 的观感）。
   **模糊层不做透明度过渡**：WebKitGTK 给带 backdrop-filter 的元素做 opacity 过渡时，
   会在过渡结束时掉一帧模糊（2026-12-13 实机录屏：层出现约 83ms 后主屏清晰透出一帧）。
   模糊层随入场 / 离场瞬间切换，压暗与卡片照常淡入淡出。 */
.ts-scrim {
  position: absolute;
  inset: 0;
  -webkit-backdrop-filter: blur(20px) saturate(120%);
  backdrop-filter: blur(20px) saturate(120%);
}
/* 压暗层：半透明底（不支持背景模糊的 WebView 也还能压住下层内容） */
.ts-dim {
  position: absolute;
  inset: 0;
  background: color-mix(in srgb, var(--bg-page) 58%, transparent);
}
/* 不支持背景模糊时，58% 的半透明底只能压暗、压不住下层文字（实机能看到工具栏
   透出，观感就是「全透明」）。没有模糊就必须回实心底：宁可少一点氛围，也不能让
   全屏层失去遮挡。 */
@supports not ((backdrop-filter: blur(1px)) or (-webkit-backdrop-filter: blur(1px))) {
  .ts-dim {
    background: var(--bg-page);
  }
}
.ts-root.is-entering .ts-scrim,
.ts-root.is-leaving .ts-scrim {
  opacity: 0;
}

.ts-inner {
  position: relative;
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  padding: 16px 22px 14px;
}

.ts-head {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-shrink: 0;
  padding: 2px 2px 10px;
}
.ts-title {
  font-size: var(--font-size-h2);
  font-weight: 600;
  line-height: 1.2;
  letter-spacing: -0.01em;
  color: var(--text-primary);
}
.ts-count {
  font-size: calc(11px * var(--ui-scale));
  color: var(--text-tertiary);
  font-variant-numeric: tabular-nums;
}
.ts-head .grow {
  flex: 1;
}
.ts-close {
  width: 30px;
  height: 30px;
  border-radius: 50%;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--text-secondary);
  cursor: pointer;
  transition:
    background-color var(--motion-duration-fast) var(--motion-ease),
    color var(--motion-duration-fast) var(--motion-ease);
}
.ts-close:hover {
  background: var(--bg-hover);
  color: var(--text-primary);
}

/* 卡片带：卡片数决定卡片尺寸（与移动端 recents 同一条产品口径）。
   卡宽由卡片自身注入（`--ts-card-w`，见 composables/recentsLayout.ts）：1 张 =
   带内最大卡、居中（单卡封顶 = 两张卡的格宽，2026-11-01）；越多越小，最小缩到
   「3 列 × 2 行」的格子；第 7 张起
   不再缩小，改为整带纵向滚动。
   网格拆成 6 个半列轨道、每张卡跨 2 轨：(卡宽 - 间距) / 2 让「跨 2 轨 + 轨间
   gap」恰好等于一张卡宽，6 轨总宽 = 3 张卡 + 2 个间距。半列的唯一目的是末行
   不满 3 张时能精确居中（2 张各让半卡、1 张落在正中，见 recentsCardPlacement）。
   align-items: stretch：行高由 `--ts-card-h` 给出时让卡片精确填满该行高度，
   缩略区因此拿到「卡高 - 信息条」的确定高度，contain 才能正好铺满（留 center
   会让卡片按 aspect-ratio 自算高度，行高与卡高两张皮）。
   注意：这里**不能**加 container-type:size 去按 cqh 收敛卡片高度——WebKitGTK
   下容器查询高度解析为 0，卡片会塌成不可见（2026-10-23 实测）。 */
.ts-cards {
  --ts-gap: 16px;
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: repeat(
    var(--ts-tracks, 6),
    calc((var(--ts-card-w, calc((100% - var(--ts-gap) * 2) / 3)) - var(--ts-gap)) / 2)
  );
  justify-content: center;
  align-items: stretch;
  align-content: center;
  /* 行高 = 卡高（由 --ts-card-h 显式给出）：交给 auto 时，Chromium 会在内容超过
     带高的情况下把隐式行压扁去填满容器，卡片溢出到带顶之外、首行不可见。
     2 行放得下时居中，超过 2 行（is-scrolling）必须置顶，否则首行滚不到。 */
  grid-auto-rows: var(--ts-card-h, auto);
  /* 必须显式 width:100%：.ts-inner 是列向 flex，而 margin:0 auto 会取消 stretch
     （cross-axis auto margin 优先于 align-self:stretch）→ 不带 width 时卡片带会缩成
     内容宽，卡宽再按带宽解算就成了循环依赖：单卡时带只有一张卡宽，卡越少越小。
     2026-10-24 真浏览器实测（chrome-headless）：去掉这行，单卡带 = 137px。 */
  width: 100%;
  max-width: 1320px;
  margin: 0 auto;
  gap: var(--ts-gap);
  overflow-y: auto;
  overflow-x: hidden;

  padding: 4px 2px 12px;
  scrollbar-width: thin;
}
/* 空态：卡片带里没有卡片时，空态块占满整行并居中 */
.ts-cards.is-empty {
  align-content: center;
}
/* 超过 2 行：改成从头排（可滚动），首行不能被居中裁到带顶之外。
   只在这时预留滚动条槽：滚动条出现 / 消失不再反复改可用带宽（否则卡片会在
   同一帧里跟着重新解算一次尺寸）；不滚动时不做无谓的留白。 */
.ts-cards.is-scrolling {
  align-content: start;
  scrollbar-gutter: stable;
}

/* 卡片：顶部信息条 + 缩略区。
   缩略区宽高比 = 应用区整幅宽高比（默认 16:10，`--ts-card-aspect` 注入；2026-11-04），
   缩略区里是真实实例按 contain 缩放（见 appSurfaceRegistry）：缩略区比例与实例比例
   一致时正好铺满，不一致时居中留边、不裁切。
   卡片比例 = 缩略区比例（2026-11-07 用户裁决「铺满优先」，外框收缩系数已退役）：
   卡高有 [MIN, MAX] 上下限，卡宽由卡高按比例反解 + 描边，所以卡片与缩略区同比例。
   `--ts-card-ratio` 仍单独表达（未测量时的兜底），**不要**复用 `--ts-card-aspect`：
   前者是「卡宽 / 卡高」，后者是纯比例数值，两者混用会让引擎按缩略区比例反推卡宽
   （实测 429 → 507，卡片横向溢出）。
   宽度 = 跨 2 个半列轨道（轨道宽由 `--ts-card-w` 注入，见 recentsLayout）：
   少卡大、多卡小，第 7 张起整带滚动；兜底（首帧测量前 / 无 ResizeObserver）是
   三等分，保证未测量时也不会溢出。
   卡高由 `--ts-card-h` 显式给出（行高同源）；未测量时用 aspect-ratio 兜底，
   量到后卡片按行高拉伸（`.ts-cards` 的 align-items: stretch），aspect-ratio 让位。
   末行不满 3 张时 `cardStyle` 注入起始轨把它整组居中；其余卡片自动排布。
   box-sizing 必须 border-box：卡宽含 1px 描边，否则轨宽按内容算会多 2px。
   aspect-ratio 只在未测量时生效（那时宽高都还不是确定值）。 */
.ts-card {
  position: relative;
  box-sizing: border-box;
  min-width: 0;
  width: var(--ts-card-w, auto);
  grid-column: span 2;
  aspect-ratio: var(--ts-card-ratio, 16 / 10);
  display: flex;
  flex-direction: column;
  /* 卡片圆角单独一档（2026-11-06 用户反馈「太圆」）：`--radius-sheet` 是 16–28px 的
     大圆角面口径，给多任务大卡用显得像药丸。卡片用 10px，与信息条 / 缩略区的
     直角关系更硬朗。**不复用 `--radius-sheet`**：它还被通知面板 / 弹窗 / 快捷设置
     共用，改它会连带改那些面。 */
  border-radius: 10px;
  background: var(--bg-card);
  border: 1px solid var(--border);
  box-shadow: var(--shadow-card);
  overflow: hidden;
  /* 卡片不做逐张入场动画：卡片尺寸由卡片带实测后写回，逐张错峰会让
     尺寸校正落在动画中间，读成「卡片抖一下」。整层淡入已经足够表达出现。 */
  transition:
    box-shadow var(--motion-duration-base) var(--motion-ease),
    background-color var(--motion-duration-base) var(--motion-ease);
}
/* 悬停只抬升阴影，不再平移卡片：位移会让整片卡片在指针移动时跟着动，
   与「后台应用卡片」这种静态浏览面不匹配，也容易和层动画叠加。 */
@media (hover: hover) and (pointer: fine) {
  .ts-card:hover {
    box-shadow: var(--shadow-card-hover);
  }
}
/* 选中态：信息条用固定黑底 + 反白文字（不随明暗主题反转），
   不画描边、也不压勾章；缩略图保持完整可见。 */
.ts-card.active .ts-meta {
  background: var(--selection-solid);
  /* 透明边框让黑底铺到边，不再出现一圈主色描边 */
  border-bottom-color: transparent;
}
.ts-card.active .ts-nm {
  color: var(--selection-solid-ink);
}
/* 当前卡信息条是固定黑底：chip 改用固定反白底 + 黑字，避免半透明绿/红在黑底上糊掉。 */
.ts-card.active .ts-meta .shell-chip {
  background: var(--selection-solid-ink);
  color: var(--selection-solid);
}
.ts-card.active {
  box-shadow: 0 14px 36px color-mix(in srgb, var(--text-primary) 16%, transparent);
}

/* 唯一打开动作：绝对定位覆盖整张卡的空按钮。视觉层（信息条 + 缩略区）全部
   pointer-events:none，点击只会落在这里；预览面可能含应用自绘 DOM，不能再
   嵌进 button（嵌套交互元素 = 键盘 / 读屏错误）。层序在关闭键之下。 */
.ts-card-main {
  position: absolute;
  inset: 0;
  z-index: 1;
  padding: 0;
  border: none;
  background: none;
  cursor: pointer;
  text-align: left;
}
/* 视觉层不承载点击：点击穿透到覆盖层按钮（预览容器本身也 pointer-events:none） */
.ts-card .ts-meta,
.ts-card .ts-thumb {
  pointer-events: none;
}
/* 缩略区：app 卡 = 真实实例的当前页面（AppSurfaceTile 搬运 + 等比缩放）；
   系统页卡 = 品牌渐变底 + 图标居中。实例搬运 / 回退切换不改变盒子尺寸，
   卡片高度与网格位置不跳动。 */
.ts-thumb {
  flex: 1;
  min-height: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  position: relative;
}
.ts-sys-glyph {
  width: 72px;
  height: 72px;
  border-radius: var(--radius-sheet);
}
.ts-sys-mini {
  width: 30px;
  height: 30px;
}
/* 信息条（卡片顶部）：图标打头 + 名称（异常态才追加 chip）。
   右侧 44px 留给 .ts-card-x：关闭键是 article 的兄弟绝对定位，视觉上落在条内。 */
.ts-meta {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 9px 44px 9px 12px;
  border-bottom: 1px solid var(--border);
  background: var(--bg-card);
  /* 切换当前卡时黑底 / 反白在离场淡出期间瞬时翻转会闪一下；让它跟着层一起淡。 */
  transition:
    background-color var(--motion-duration-fast) var(--motion-ease),
    border-color var(--motion-duration-fast) var(--motion-ease);
}
.ts-nm {
  flex: 1;
  min-width: 0;
  font-size: calc(12.5px * var(--ui-scale));
  font-weight: 600;
  color: var(--text-primary);
  transition: color var(--motion-duration-fast) var(--motion-ease);
}

.ts-card-x {
  position: absolute;
  /* 垂直居中对齐顶部信息条里的 30px 图标（条高 = 30 + 9×2） */
  top: 11px;
  right: 10px;
  /* 压在覆盖层按钮（z-index:1）之上：关闭键是卡片的第二个独立动作 */
  z-index: 2;
  width: 26px;
  height: 26px;
  border-radius: 50%;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--text-secondary);
  background: color-mix(in srgb, var(--bg-card) 82%, transparent);
  border: 1px solid var(--border);
  cursor: pointer;
  transition:
    background-color var(--motion-duration-fast) var(--motion-ease),
    color var(--motion-duration-fast) var(--motion-ease);
}
/* 当前卡信息条是固定黑底：关闭键跟着反白（悬停仍走红色危险态） */
.ts-card.active .ts-card-x {
  color: var(--selection-solid-ink);
  background: color-mix(in srgb, var(--selection-solid-ink) 12%, transparent);
  border-color: color-mix(in srgb, var(--selection-solid-ink) 24%, transparent);
}
.ts-card-x:hover,
.ts-card.active .ts-card-x:hover {
  background: var(--color-danger);
  border-color: var(--color-danger);
  color: var(--color-primary-contrast);
}

.ts-empty {
  /* 空态独占一整行（网格 6 轨全跨） */
  grid-column: 1 / -1;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 14px;
  padding: 24px 0;
}
.ts-empty-ic {
  width: 56px;
  height: 56px;
  border-radius: 50%;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--bg-sidebar);
  border: 1px solid var(--border);
  color: var(--text-secondary);
}
.ts-empty-t {
  font-size: calc(13px * var(--ui-scale));
  color: var(--text-secondary);
  text-align: center;
}

/* ==================== 关闭渐隐（单关 / 全关 两种语义） ==================== */
/* 单关：只有这一张原地淡出，其余卡不动。强减速曲线让前 1/3 时长就落掉大部分
   透明度（关闭是「已经决定了」的动作，不留拖尾）；位移只走 transform / opacity。
   交错延迟由 `cardStyle` 内联给出（全关按序 +22ms，单关恒 0）。
   渐隐期间卡片仍是网格项（幽灵占位），布局不会在卡还看得见时塌陷。 */
.ts-card.is-closing {
  opacity: 0;
  transform: scale(0.97) translateY(6px);
  pointer-events: none;
  transition:
    opacity var(--motion-duration-base) var(--motion-ease),
    transform var(--motion-duration-base) var(--motion-ease);
}
/* 全关：整组一起退场，每张多下沉 / 多缩一点，时长收到 fast——张数多时逐张 200ms
   会读成「排队」，而清场是一次动作 */
.ts-cards.is-clearing .ts-card.is-closing {
  transform: scale(0.94) translateY(12px);
  transition-duration: var(--motion-duration-fast);
}
/* 空态：清场 / 关掉最后一张后淡入，避免一片空白突然出现 */
.ts-empty {
  animation: ts-empty-in var(--motion-duration-base) var(--motion-ease) backwards;
}
@keyframes ts-empty-in {
  from {
    opacity: 0;
  }
  to {
    opacity: 1;
  }
}

/* 退出：整层一次淡出，卡片保持静止（不再各自缩小 / 下沉）。切换卡片时
   目标卡的实例会被挂载槽同步搬走，逐卡动画只会把这次内容变化放大成抖动。 */

/* 多任务层 Teleport 到 body，壳根的统一 reduced-motion 规则够不到这里 */
@media (prefers-reduced-motion: reduce) {
  /* 关闭渐隐同样收敛为瞬时：只保留状态变化，不做位移 / 缩放，也不等交错延迟
     （delay 是内联 style，只有 !important 压得住它） */
  .ts-card.is-closing {
    transition-duration: 0.01ms;
    transition-delay: 0ms !important;
    transform: none;
  }
  .ts-empty {
    animation: none;
  }
  /* 层的淡入淡出由脚本逐帧写（layerFade）：动效关掉时它自己直接到位，这里没有过渡可收敛 */
}
</style>
