<template>
  <nav class="wasmnest-list-pager" :aria-label="label || undefined" :data-testid="testId">
    <span class="wasmnest-list-pager-summary">{{ summary }}</span>
    <span v-if="pageCount > 1" class="wasmnest-list-pager-actions">
      <button
        type="button"
        class="wasmnest-list-pager-btn"
        :disabled="page <= 1"
        :data-testid="`${testId}-prev`"
        @click="go(page - 1)"
      >
        ‹ {{ labelPrev }}
      </button>
      <span
        class="wasmnest-list-pager-page"
        aria-live="polite"
        aria-atomic="true"
        :data-testid="`${testId}-page`"
      >
        {{ page }} / {{ pageCount }}
      </span>
      <button
        type="button"
        class="wasmnest-list-pager-btn"
        :disabled="page >= pageCount"
        :data-testid="`${testId}-next`"
        @click="go(page + 1)"
      >
        {{ labelNext }} ›
      </button>
    </span>
  </nav>
</template>

<script setup lang="ts">
/**
 * 列表分页器：范围文案 + 上一页 / 页码 / 下一页。
 *
 * 纯展示组件，不做切片也不持有页码：当前页、总页数与统计文案由调用方计算，
 * 翻页通过 `change` 事件交回调用方。文案全部由调用方传入本地化结果，组件
 * 不自带任何语言字符串。单页时只保留统计文案，不渲染不能点的翻页按钮。
 */
const props = withDefaults(
  defineProps<{
    /** 当前页（1 起） */
    page: number
    /** 总页数（至少 1） */
    pageCount: number
    /** 已本地化的范围 / 总数文案，如「第 1–10 条 / 共 24 条」 */
    summary: string
    /** 上一页按钮文案（调用方本地化） */
    labelPrev: string
    /** 下一页按钮文案（调用方本地化） */
    labelNext: string
    /** 分页导航名（调用方本地化，供无障碍标注） */
    label?: string
    /** 测试锚点；默认 `list-pager`，翻页按钮为 `<testId>-prev` / `<testId>-next` */
    testId?: string
  }>(),
  { label: '', testId: 'list-pager' },
)

const emit = defineEmits<{ change: [page: number] }>()

function go(target: number): void {
  if (target < 1 || target > props.pageCount || target === props.page) return
  emit('change', target)
}
</script>

<style scoped>
.wasmnest-list-pager {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  flex-wrap: wrap;
  padding: 10px 0;
  border-top: 1px solid var(--border);
}

.wasmnest-list-pager-summary {
  color: var(--text-secondary);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}

.wasmnest-list-pager-actions {
  display: inline-flex;
  align-items: center;
  gap: 8px;
}

.wasmnest-list-pager-btn {
  display: inline-flex;
  align-items: center;
  padding: 3px 10px;
  border: 1px solid var(--border-strong);
  border-radius: 6px;
  background: transparent;
  color: var(--text-secondary);
  font: inherit;
  font-size: 12px;
  line-height: 18px;
  cursor: pointer;
}

.wasmnest-list-pager-btn:hover:not(:disabled) {
  background: var(--bg-hover);
  color: var(--text-primary);
}

.wasmnest-list-pager-btn:focus-visible {
  outline: 2px solid var(--color-info);
  outline-offset: 2px;
}

.wasmnest-list-pager-btn:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}

.wasmnest-list-pager-page {
  min-width: 44px;
  color: var(--text-secondary);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
  text-align: center;
}
</style>
