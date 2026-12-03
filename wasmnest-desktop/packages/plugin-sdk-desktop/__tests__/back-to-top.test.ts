/**
 * BackToTop 行为契约（共享回到顶部按钮）
 *
 * 契约只断言外部行为：
 * - C1 滚动阈值：未过阈值不浮出，超过后浮出
 * - C2 回顶动画：按帧推进，末帧精确落到 0 并隐藏；点击时把焦点交给滚动容器
 * - C3 减少动效：prefers-reduced-motion 直接跳回顶部
 * - C4 容器跟随：切换 target 后只响应新容器，旧容器不再影响显隐
 * - C5 无障碍与锚点：label 落 aria-label / title，testId 可覆盖
 * - C6 滚动曲线：easeInOutCubic 端点固定、scrollDuration 收在 320–560ms
 */
import { afterEach, describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { nextTick } from 'vue'
import BackToTop from '../src/ui/BackToTop.vue'
import { easeInOutCubic, scrollDuration } from '../src/ui/back-to-top-scroll'

/** 手动推进 requestAnimationFrame，让滚动动画在测试里可确定地跑完。 */
function stubFrames() {
  const queue = new Map<number, FrameRequestCallback>()
  let nextId = 1
  let now = 0
  vi.stubGlobal('requestAnimationFrame', (callback: FrameRequestCallback): number => {
    const id = nextId
    nextId += 1
    queue.set(id, callback)
    return id
  })
  vi.stubGlobal('cancelAnimationFrame', (id: number): void => {
    queue.delete(id)
  })
  return {
    flush(): void {
      let guard = 0
      while (queue.size) {
        guard += 1
        if (guard > 20) throw new Error('scroll animation did not settle')
        now += 100
        const pending = Array.from(queue.values())
        queue.clear()
        for (const callback of pending) callback(now)
      }
    },
  }
}

function stubReducedMotion(reduced = false): void {
  vi.stubGlobal('matchMedia', () => ({ matches: reduced }))
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('BackToTop', () => {
  it('滚过阈值后浮出，点击平滑回顶并让出焦点', async () => {
    const target = document.createElement('div')
    document.body.appendChild(target)
    const wrapper = mount(BackToTop, {
      props: { target, label: '回到顶部' },
    })
    const button = wrapper.get('button')
    expect(button.classes()).not.toContain('is-visible')
    expect(button.attributes('aria-label')).toBe('回到顶部')

    target.scrollTop = 300
    target.dispatchEvent(new Event('scroll'))
    await nextTick()
    expect(button.classes()).toContain('is-visible')

    const { flush } = stubFrames()
    stubReducedMotion()
    await button.trigger('click')
    expect(document.activeElement).toBe(target)
    expect(target.scrollTop).toBe(300)

    // 动画按帧推进，最后一帧精确落到顶部并隐藏按钮
    flush()
    await nextTick()
    expect(target.scrollTop).toBe(0)
    expect(button.classes()).not.toContain('is-visible')

    wrapper.unmount()
    target.remove()
  })

  it('减少动效偏好下直接跳回顶部', async () => {
    const target = document.createElement('div')
    document.body.appendChild(target)
    const wrapper = mount(BackToTop, {
      props: { target, label: '回到顶部' },
    })
    const button = wrapper.get('button')

    target.scrollTop = 500
    target.dispatchEvent(new Event('scroll'))
    await nextTick()
    stubReducedMotion(true)
    await button.trigger('click')

    expect(target.scrollTop).toBe(0)
    expect(button.classes()).not.toContain('is-visible')

    wrapper.unmount()
    target.remove()
  })

  it('阈值以内不显示，切换容器后只跟随新容器', async () => {
    const first = document.createElement('div')
    const second = document.createElement('div')
    document.body.append(first, second)
    const wrapper = mount(BackToTop, {
      props: { target: first, label: '回到顶部', threshold: 200 },
    })
    const button = wrapper.get('button')

    first.scrollTop = 199
    first.dispatchEvent(new Event('scroll'))
    await nextTick()
    expect(button.classes()).not.toContain('is-visible')

    first.scrollTop = 201
    first.dispatchEvent(new Event('scroll'))
    await nextTick()
    expect(button.classes()).toContain('is-visible')

    await wrapper.setProps({ target: second })
    expect(button.classes()).not.toContain('is-visible')

    first.scrollTop = 500
    first.dispatchEvent(new Event('scroll'))
    await nextTick()
    expect(button.classes()).not.toContain('is-visible')

    second.scrollTop = 500
    second.dispatchEvent(new Event('scroll'))
    await nextTick()
    expect(button.classes()).toContain('is-visible')

    wrapper.unmount()
    first.remove()
    second.remove()
  })

  it('testId 可覆盖，默认锚点为 back-to-top', () => {
    const target = document.createElement('div')
    document.body.appendChild(target)
    const fallback = mount(BackToTop, { props: { target, label: 'Top' } })
    expect(fallback.get('button').attributes('data-testid')).toBe('back-to-top')

    const custom = mount(BackToTop, {
      props: { target, label: 'Top', testId: 'feed-back-to-top' },
    })
    expect(custom.get('button').attributes('data-testid')).toBe('feed-back-to-top')

    fallback.unmount()
    custom.unmount()
    target.remove()
  })
})

describe('回到顶部的滚动曲线', () => {
  it('前半程加速、后半程减速，端点固定', () => {
    expect(easeInOutCubic(0)).toBe(0)
    expect(easeInOutCubic(0.25)).toBeCloseTo(0.0625)
    expect(easeInOutCubic(0.5)).toBeCloseTo(0.5)
    expect(easeInOutCubic(0.75)).toBeCloseTo(0.9375)
    expect(easeInOutCubic(1)).toBe(1)
  })

  it('时长随距离增加但收在 320–560ms', () => {
    expect(scrollDuration(0)).toBe(320)
    expect(scrollDuration(900)).toBeGreaterThan(scrollDuration(200))
    expect(scrollDuration(100_000)).toBe(560)
  })
})