/**
 * ListPager 行为契约（共享列表分页器）
 *
 * 契约只断言外部行为：
 * - P1 首 / 末页对应翻页按钮禁用，未越界点击不发事件
 * - P2 点击上一页 / 下一页发出目标页，页码随 props 渲染
 * - P3 单页只保留统计文案，不渲染不能点的翻页按钮
 * - P4 testId 可覆盖，子锚点随之派生
 * - P5 统计文案与导航名原样落到可见文本 / aria-label
 */
import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import ListPager from '../src/ui/ListPager.vue'

function pagerProps(over: Record<string, unknown> = {}) {
  return {
    page: 1,
    pageCount: 3,
    summary: 'Items 1–10 of 25',
    labelPrev: 'Previous',
    labelNext: 'Next',
    label: 'Pagination',
    ...over,
  }
}

describe('ListPager', () => {
  it('渲染统计文案与页码，首 / 末页对应按钮禁用', () => {
    const w = mount(ListPager, { props: pagerProps() })
    expect(w.get('[data-testid="list-pager"]').text()).toContain('Items 1–10 of 25')
    expect(w.get('[data-testid="list-pager-page"]').text()).toBe('1 / 3')
    expect(w.get('[data-testid="list-pager-prev"]').attributes('disabled')).toBeDefined()
    expect(w.get('[data-testid="list-pager-next"]').attributes('disabled')).toBeUndefined()

    const last = mount(ListPager, { props: pagerProps({ page: 3 }) })
    expect(last.get('[data-testid="list-pager-page"]').text()).toBe('3 / 3')
    expect(last.get('[data-testid="list-pager-prev"]').attributes('disabled')).toBeUndefined()
    expect(last.get('[data-testid="list-pager-next"]').attributes('disabled')).toBeDefined()

    w.unmount()
    last.unmount()
  })

  it('点击翻页按钮发出目标页；越界点击不发事件', async () => {
    const w = mount(ListPager, { props: pagerProps({ page: 2 }) })
    await w.get('[data-testid="list-pager-prev"]').trigger('click')
    await w.get('[data-testid="list-pager-next"]').trigger('click')
    expect(w.emitted('change')).toEqual([[1], [3]])

    const first = mount(ListPager, { props: pagerProps({ page: 1 }) })
    await first.get('[data-testid="list-pager-prev"]').trigger('click')
    expect(first.emitted('change')).toBeUndefined()

    const last = mount(ListPager, { props: pagerProps({ page: 3 }) })
    await last.get('[data-testid="list-pager-next"]').trigger('click')
    expect(last.emitted('change')).toBeUndefined()

    first.unmount()
    last.unmount()
    w.unmount()
  })

  it('单页只保留统计文案，不渲染翻页操作', () => {
    const w = mount(ListPager, { props: pagerProps({ page: 1, pageCount: 1 }) })
    expect(w.get('[data-testid="list-pager"]').text()).toContain('Items 1–10 of 25')
    expect(w.find('[data-testid="list-pager-prev"]').exists()).toBe(false)
    expect(w.find('[data-testid="list-pager-next"]').exists()).toBe(false)
    expect(w.find('[data-testid="list-pager-page"]').exists()).toBe(false)
    w.unmount()
  })

  it('testId 可覆盖，子锚点随之派生；导航名落到 aria-label', () => {
    const w = mount(ListPager, {
      props: pagerProps({ testId: 'feed-pager' }),
    })
    const nav = w.get('[data-testid="feed-pager"]')
    expect(nav.attributes('aria-label')).toBe('Pagination')
    expect(w.find('[data-testid="feed-pager-prev"]').exists()).toBe(true)
    expect(w.find('[data-testid="feed-pager-page"]').exists()).toBe(true)
    expect(w.find('[data-testid="feed-pager-next"]').exists()).toBe(true)
    expect(w.find('[data-testid="list-pager"]').exists()).toBe(false)
    w.unmount()
  })
})
