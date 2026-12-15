import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { createLayerFade, layerFadeDurationMs, layerFadeEasing } from '@/shell/mount/layerFade'
import { cubicBezier } from '@/shell/mount/motion'

/**
 * 多任务层淡入淡出（逐帧写 opacity）契约
 *
 * 锁住的是「不用合成器 opacity 动画」之后必须成立的行为：
 * - 起点取元素**当前**的计算值（中途打断不跳变），逐帧单调走到目标值；
 * - 时长 / 曲线取壳的 token，量不到或动效关掉时直接到位；
 * - 被打断的那次回调不调用，新一轮到点只回调一次。
 */

const SHELL_EASE = 'cubic-bezier(0.23, 1, 0.32, 1)'

function setToken(name: string, value: string): void {
  document.documentElement.style.setProperty(name, value)
}

function clearTokens(): void {
  document.documentElement.removeAttribute('style')
}

/** 接管 rAF 与 performance.now：`frame(ms)` 推进一帧并执行当帧回调 */
function stubFrames(): { frame: (ms?: number) => void } {
  let nextId = 1
  let clock = 0
  const pending = new Map<number, FrameRequestCallback>()
  vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
    const id = nextId++
    pending.set(id, cb)
    return id
  })
  vi.stubGlobal('cancelAnimationFrame', (id: number) => {
    pending.delete(id)
  })
  vi.spyOn(performance, 'now').mockImplementation(() => clock)
  return {
    frame: (ms = 16) => {
      clock += ms
      const due = [...pending.values()]
      pending.clear()
      for (const cb of due) cb(clock)
    },
  }
}

describe('cubicBezier', () => {
  it('端点精确、线性控制点就是恒等', () => {
    const linear = cubicBezier(0, 0, 1, 1)
    expect(linear(0)).toBe(0)
    expect(linear(1)).toBe(1)
    expect(linear(0.25)).toBeCloseTo(0.25, 4)
    expect(linear(0.8)).toBeCloseTo(0.8, 4)
  })

  it('壳的强减速曲线：前快后慢、全程单调', () => {
    const ease = cubicBezier(0.23, 1, 0.32, 1)
    expect(ease(0)).toBe(0)
    expect(ease(1)).toBe(1)
    expect(ease(0.1), '头 10% 时间已经走完三成以上').toBeGreaterThan(0.3)
    expect(ease(0.5), '一半时间走完九成左右').toBeGreaterThan(0.85)
    expect(ease(0.5)).toBeLessThan(1)
    let prev = 0
    for (let i = 1; i <= 20; i++) {
      const v = ease(i / 20)
      expect(v).toBeGreaterThanOrEqual(prev)
      prev = v
    }
  })
})

describe('token 读取', () => {
  afterEach(clearTokens)

  it('时长取 --motion-duration-fast（ms / s 两种写法都认）；量不到 → 0', () => {
    expect(layerFadeDurationMs(), '没有 token 时不替壳猜时长').toBe(0)
    setToken('--motion-duration-fast', '130ms')
    expect(layerFadeDurationMs()).toBe(130)
    setToken('--motion-duration-fast', '0.2s')
    expect(layerFadeDurationMs()).toBe(200)
    setToken('--motion-duration-fast', '0ms')
    expect(layerFadeDurationMs()).toBe(0)
  })

  it('曲线取 --motion-ease；解析不了 → 线性', () => {
    expect(layerFadeEasing()(0.3), '没有 token 时线性').toBeCloseTo(0.3, 5)
    setToken('--motion-ease', SHELL_EASE)
    expect(layerFadeEasing()(0.5)).toBeGreaterThan(0.85)
    setToken('--motion-ease', 'steps(4)')
    expect(layerFadeEasing()(0.5), '不认的写法退线性，不硬套某条曲线').toBeCloseTo(0.5, 5)
  })
})

describe('createLayerFade', () => {
  let a: HTMLElement
  let b: HTMLElement

  beforeEach(() => {
    document.body.innerHTML = ''
    a = document.createElement('div')
    b = document.createElement('div')
    document.body.append(a, b)
    setToken('--motion-duration-fast', '130ms')
    setToken('--motion-ease', SHELL_EASE)
  })

  afterEach(() => {
    vi.unstubAllGlobals()
    vi.restoreAllMocks()
    clearTokens()
    document.body.innerHTML = ''
  })

  const opacityOf = (el: HTMLElement): number => Number.parseFloat(el.style.opacity)

  it('从元素当前值逐帧走到目标：两个元素同步、单调、到点只回调一次', () => {
    const { frame } = stubFrames()
    a.style.opacity = '0.01'
    b.style.opacity = '0.01'
    const done = vi.fn()
    const fade = createLayerFade(() => [a, b], { motionDisabled: () => false })

    fade.run(1, done)
    expect(opacityOf(a), '起跑帧先落回起点').toBeCloseTo(0.01, 3)

    let prev = opacityOf(a)
    for (let i = 0; i < 7; i++) {
      frame(16)
      const v = opacityOf(a)
      expect(v, '单调上升').toBeGreaterThanOrEqual(prev)
      expect(v, '没到点不到 1').toBeLessThan(1)
      expect(opacityOf(b), '压暗层与内容层同步').toBe(v)
      prev = v
    }
    expect(prev, '半程已过大半（强减速曲线）').toBeGreaterThan(0.9)
    expect(done, '没到点不回调').not.toHaveBeenCalled()

    frame(60)
    expect(opacityOf(a)).toBe(1)
    expect(opacityOf(b)).toBe(1)
    expect(done).toHaveBeenCalledTimes(1)
  })

  it('淡出：从 1 走到 0，到点元素停在 0', () => {
    const { frame } = stubFrames()
    const done = vi.fn()
    const fade = createLayerFade(() => [a], { motionDisabled: () => false })

    fade.run(0, done)
    frame(16)
    const mid = opacityOf(a)
    expect(mid).toBeGreaterThan(0)
    expect(mid).toBeLessThan(1)
    frame(200)
    expect(opacityOf(a)).toBe(0)
    expect(done).toHaveBeenCalledTimes(1)
  })

  it('量不到时长 / 动效被关掉：直接到位并同步回调', () => {
    const done = vi.fn()
    const instant = createLayerFade(() => [a], { motionDisabled: () => true })
    instant.run(0, done)
    expect(opacityOf(a)).toBe(0)
    expect(done).toHaveBeenCalledTimes(1)

    clearTokens()
    const noToken = createLayerFade(() => [a], { motionDisabled: () => false })
    const done2 = vi.fn()
    noToken.run(1, done2)
    expect(opacityOf(a)).toBe(1)
    expect(done2).toHaveBeenCalledTimes(1)
  })

  it('途中改向：从当前值续接，被打断的那次不回调', () => {
    const { frame } = stubFrames()
    const first = vi.fn()
    const second = vi.fn()
    const fade = createLayerFade(() => [a], { motionDisabled: () => false })

    fade.run(0, first)
    frame(16)
    frame(16)
    const atInterrupt = opacityOf(a)
    expect(atInterrupt).toBeLessThan(1)

    fade.run(1, second)
    expect(opacityOf(a), '改向不跳回起点').toBeCloseTo(atInterrupt, 3)
    frame(200)
    expect(opacityOf(a)).toBe(1)
    expect(first, '被打断的回调作废').not.toHaveBeenCalled()
    expect(second).toHaveBeenCalledTimes(1)
  })

  it('stop：停在当前值，不回调', () => {
    const { frame } = stubFrames()
    const done = vi.fn()
    const fade = createLayerFade(() => [a], { motionDisabled: () => false })

    fade.run(0, done)
    frame(16)
    const stopped = opacityOf(a)
    fade.stop()
    frame(300)
    expect(opacityOf(a)).toBeCloseTo(stopped, 4)
    expect(done).not.toHaveBeenCalled()
  })

  it('元素已不在文档里（层已卸载）：不抛错，直接回调', () => {
    a.remove()
    const done = vi.fn()
    const fade = createLayerFade(() => [a], { motionDisabled: () => false })
    expect(() => fade.run(0, done)).not.toThrow()
    expect(done).toHaveBeenCalledTimes(1)
  })
})
