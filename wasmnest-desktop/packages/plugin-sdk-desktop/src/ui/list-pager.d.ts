import type { DefineComponent } from 'vue'

/** ListPager 组件 props */
export interface ListPagerProps {
  /** 当前页（1 起） */
  page: number
  /** 总页数（至少 1） */
  pageCount: number
  /** 已本地化的范围 / 总数文案 */
  summary: string
  /** 上一页按钮文案（调用方本地化） */
  labelPrev: string
  /** 下一页按钮文案（调用方本地化） */
  labelNext: string
  /** 分页导航名（调用方本地化，供无障碍标注） */
  label?: string
  /** 测试锚点；默认 `list-pager`，翻页按钮为 `<testId>-prev` / `<testId>-next` */
  testId?: string
}

/**
 * 列表分页器（共享 UI）
 *
 * 纯展示组件：当前页、总页数与统计文案由调用方计算，翻页通过 `change` 事件
 * 交回调用方。单页时只保留统计文案。用法：
 * ```vue
 * <ListPager
 *   :page="page"
 *   :page-count="pageCount"
 *   :summary="t('items.range', { from, to, total })"
 *   :label-prev="t('items.prev')"
 *   :label-next="t('items.next')"
 *   test-id="items-pager"
 *   @change="goPage"
 * />
 * ```
 */
export declare const ListPager: DefineComponent<ListPagerProps>

export default ListPager