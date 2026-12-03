<template>
  <button
    ref="buttonEl"
    type="button"
    class="wasmnest-back-to-top"
    :class="{ 'is-visible': visible }"
    :aria-label="label"
    :title="label"
    :data-testid="testId"
    @click="scrollToTop"
  >
    <svg
      class="wasmnest-back-to-top-ic"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="1.8"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      <path d="M12 19V5" />
      <path d="m5 12 7-7 7 7" />
    </svg>
  </button>
</template>

<script setup lang="ts">
/**
 * 回到顶部：跟随调用方指定的滚动容器，滚过一段距离后浮出。
 *
 * 点击后按「先加速、后减速、末速为 0」的曲线滚回顶部；系统减少动效时直接跳回。
 * 组件只负责监听容器与回顶，定位由调用方容器决定（根元素 `position: absolute`，
 * 父级需 `position: relative`）。`label` 由调用方传入本地化文案——SDK 不依赖
 * 宿主或应用的 i18n key。
 */
import { onBeforeUnmount, ref, watch } from 'vue'
import { easeInOutCubic, scrollDuration } from './back-to-top-scroll'

const props = withDefaults(
  defineProps<{
    /** 监听的滚动容器；切换容器后只跟随新容器 */
    target?: HTMLElement | null
    /** 无障碍名与 title（调用方传本地化文案） */
    label: string
    /** 测试锚点；默认 `back-to-top` */
    testId?: string
    /** 浮出阈值（scrollTop 超过它才显示），默认 240 */
    threshold?: number
  }>(),
  { target: null, testId: 'back-to-top', threshold: 240 },
)

const buttonEl = ref<HTMLButtonElement | null>(null)
const visible = ref(false)
let scrollEl: HTMLElement | null = null
let animationFrame: number | null = null
let animationId = 0

function update(): void {
  visible.value = scrollEl !== null && scrollEl.scrollTop > props.threshold
}

function stopScrollAnimation(): void {
  animationId += 1
  if (animationFrame !== null) {
    cancelAnimationFrame(animationFrame)
    animationFrame = null
  }
}

function bind(target: HTMLElement | null): void {
  if (scrollEl === target) {
    update()
    return
  }
  scrollEl?.removeEventListener('scroll', update)
  scrollEl?.removeEventListener('wheel', stopScrollAnimation)
  scrollEl?.removeEventListener('touchstart', stopScrollAnimation)
  scrollEl?.removeEventListener('keydown', stopScrollAnimation)
  stopScrollAnimation()
  scrollEl = target
  scrollEl?.addEventListener('scroll', update, { passive: true })
  scrollEl?.addEventListener('wheel', stopScrollAnimation, { passive: true })
  scrollEl?.addEventListener('touchstart', stopScrollAnimation, { passive: true })
  scrollEl?.addEventListener('keydown', stopScrollAnimation)
  update()
}

watch(() => props.target, bind, { immediate: true })

function focusScroller(): void {
  if (!scrollEl) return
  if (!scrollEl.hasAttribute('tabindex')) scrollEl.setAttribute('tabindex', '-1')
  scrollEl.focus({ preventScroll: true })
}

function prefersReducedMotion(): boolean {
  return (
    typeof window.matchMedia === 'function' &&
    window.matchMedia('(prefers-reduced-motion: reduce)').matches
  )
}

function scrollToTop(): void {
  const el = scrollEl
  if (!el || el.scrollTop <= 0) return
  focusScroller()
  const start = el.scrollTop
  stopScrollAnimation()
  if (prefersReducedMotion()) {
    el.scrollTop = 0
    update()
    return
  }

  const id = animationId
  const duration = scrollDuration(start)
  let startedAt: number | null = null
  const step = (now: number): void => {
    if (id !== animationId) return
    if (startedAt === null) startedAt = now
    const progress = Math.min(1, (now - startedAt) / duration)
    el.scrollTop = start * (1 - easeInOutCubic(progress))
    if (progress < 1) {
      animationFrame = requestAnimationFrame(step)
      return
    }
    animationFrame = null
    el.scrollTop = 0
    update()
  }
  animationFrame = requestAnimationFrame(step)
}

// 按钮浮出期间若用户把焦点留在它上面后滚回（键盘 / 程序化滚动），把焦点交回滚动容器，
// 避免控件隐藏后焦点悬空。
watch(visible, (shown) => {
  if (shown || document.activeElement !== buttonEl.value) return
  focusScroller()
})

onBeforeUnmount(() => {
  stopScrollAnimation()
  scrollEl?.removeEventListener('scroll', update)
  scrollEl?.removeEventListener('wheel', stopScrollAnimation)
  scrollEl?.removeEventListener('touchstart', stopScrollAnimation)
  scrollEl?.removeEventListener('keydown', stopScrollAnimation)
  scrollEl = null
})
</script>

<style scoped>
.wasmnest-back-to-top {
  position: absolute;
  right: 24px;
  bottom: 16px;
  z-index: 7;
  display: inline-grid;
  place-items: center;
  width: 32px;
  height: 32px;
  padding: 0;
  border: 1px solid var(--border-strong);
  border-radius: 50%;
  background: var(--bg-card);
  color: var(--text-secondary);
  box-shadow: 0 3px 12px rgb(0 0 0 / 0.16);
  cursor: pointer;
  visibility: hidden;
  opacity: 0;
  transform: translateY(6px);
  pointer-events: none;
  transition:
    opacity 0.16s ease-out,
    transform 0.16s ease-out,
    visibility 0.16s;
}

.wasmnest-back-to-top.is-visible {
  visibility: visible;
  opacity: 1;
  transform: translateY(0);
  pointer-events: auto;
}

.wasmnest-back-to-top:hover {
  background: var(--bg-hover);
  color: var(--text-primary);
}

.wasmnest-back-to-top:focus-visible {
  outline: 2px solid var(--color-info);
  outline-offset: 2px;
}

.wasmnest-back-to-top-ic {
  width: 16px;
  height: 16px;
}

@media (prefers-reduced-motion: reduce) {
  .wasmnest-back-to-top {
    transition: none;
  }
}
</style>