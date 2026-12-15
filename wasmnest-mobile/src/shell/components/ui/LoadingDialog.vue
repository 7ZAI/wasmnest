<template>
  <Teleport to="body">
    <Transition name="loading-dialog">
      <div
        v-if="visible"
        class="fixed inset-0 z-[var(--z-loading)] flex items-center justify-center p-4 mobile-ui"
        role="status"
        aria-live="polite"
        :aria-busy="visible"
      >
        <!-- 遮罩：半透明 + 模糊，阻断底层交互 -->
        <div class="absolute inset-0 backdrop-blur-xs" style="background: var(--mobile-overlay)"></div>

        <!-- 弹窗卡片：会话页面保持可见，仅中央弹窗提示 -->
        <div
          class="loading-dialog-panel relative rounded-2xl px-8 py-6 shadow-xl flex flex-col items-center gap-4 min-w-[220px] max-w-[85vw]"
          style="background: var(--mobile-bg-card); border: 1px solid var(--mobile-border)"
        >
          <span class="loading-dialog-spinner" aria-hidden="true">
            <span class="loading-dialog-spinner-arc"></span>
          </span>
          <p class="text-sm font-medium text-center" style="color: var(--mobile-text-secondary)">{{ message }}</p>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>

<script setup lang="ts">
/**
 * LoadingDialog — 阻断式 loading 弹窗
 *
 * 迁移自旧公共组件 `src/components/LoadingDialog.vue`（壳内自足化）：
 * 遮罩 + 居中卡片（区别于全页面遮罩），用于「连接中 / 准备中」这类需要
 * 阻断交互但保留页面上下文的场景。
 *
 * 动效口径：入场用强减速曲线，退场更快（到达减速 / 离开加速）；旋转用
 * linear 匀速。只动 opacity / transform，reduced motion 下停转、改为
 * 缓慢明暗呼吸（保留「进行中」语义，不做位移动画）。
 */
defineProps<{
  visible: boolean
  message: string
}>()
</script>

<style scoped>
.loading-dialog-enter-active,
.loading-dialog-leave-active {
  transition: opacity var(--shell-dur-fast) linear;
}

.loading-dialog-enter-active .loading-dialog-panel {
  transition:
    opacity var(--shell-dur-base) var(--shell-ease-out),
    transform var(--shell-dur-base) var(--shell-ease-out);
}

.loading-dialog-leave-active .loading-dialog-panel {
  transition:
    opacity var(--shell-dur-fast) var(--shell-ease-in),
    transform var(--shell-dur-fast) var(--shell-ease-in);
}

.loading-dialog-enter-from,
.loading-dialog-leave-to {
  opacity: 0;
}

.loading-dialog-enter-from .loading-dialog-panel {
  opacity: 0;
  transform: translateY(6px) scale(0.96);
}

.loading-dialog-leave-to .loading-dialog-panel {
  opacity: 0;
  transform: translateY(4px) scale(0.98);
}

.loading-dialog-spinner {
  position: relative;
  display: block;
  width: 44px;
  height: 44px;
}

.loading-dialog-spinner::before {
  content: '';
  position: absolute;
  inset: 0;
  border-radius: 999px;
  border: 3px solid var(--mobile-border);
}

.loading-dialog-spinner-arc {
  position: absolute;
  inset: 0;
  border-radius: 999px;
  border: 3px solid transparent;
  border-top-color: var(--mobile-accent);
  border-right-color: var(--mobile-accent);
  animation: loading-dialog-spin 0.9s linear infinite;
}

@keyframes loading-dialog-spin {
  to {
    transform: rotate(360deg);
  }
}

@keyframes loading-dialog-breathe {
  0%,
  100% {
    opacity: 1;
  }
  50% {
    opacity: 0.35;
  }
}

@media (prefers-reduced-motion: reduce) {
  .loading-dialog-enter-active,
  .loading-dialog-leave-active {
    transition-duration: 120ms;
  }

  .loading-dialog-enter-active .loading-dialog-panel,
  .loading-dialog-leave-active .loading-dialog-panel {
    transition: opacity 120ms ease;
  }

  .loading-dialog-enter-from .loading-dialog-panel,
  .loading-dialog-leave-to .loading-dialog-panel {
    transform: none;
  }

  .loading-dialog-spinner-arc {
    animation: loading-dialog-breathe 1.6s ease-in-out infinite;
  }
}
</style>
