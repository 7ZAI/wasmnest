import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import {
  createAppSurfaceRegistry,
  type AppSurfaceHandle,
  type AppSurfaceRegistry,
} from '@/shell/mount/appSurfaceRegistry'
import {
  createAppSurfaceFlight,
  FLIGHT_LAYER_CLASS,
  FLIGHT_ORIGIN_CLASS,
} from '@/shell/mount/appSurfaceFlight'

/**
 * 缩放飞行（槽 ↔ 多任务卡）契约
 *
 * 锁住的是「瞬移变补间」的不变量：
 * - 实例先按**当前可见矩形**落成内联 transform（不跳变），再逐帧补间到目标矩形；
 * - 补间**不挂 CSS 过渡**（WebKitGTK 在合成器动画结束那一帧会回放动画第一帧的变换），
 *   到点由主线程落地；rAF 停摆时有兜底定时器；
 * - 落地时调用方还没接手的实例停在飞行层里，层不拆（拆层会连实例一起摘掉 = 整页消失）；
 * - 飞行中 `landed()` 的等待方一定会被兑现（挂载槽换位等它）；
 * - 动效被全局关掉 / 实例不在文档里时**不飞**，直接落地。
 */

const APP = 'com.wasmnest.bedcode'
const LAYOUT = { width: 1280, height: 800 }
/** 卡片缩略区：正好 0.5 倍 */
const CARD_BOX = { left: 100, top: 50, width: 640, height: 400 }
/** 挂载槽（应用区整幅） */
const SLOT_BOX = { left: 0, top: 44, width: 1280, height: 800 }

function makeHandle(): AppSurfaceHandle & { unmount: ReturnType<typeof vi.fn> } {
  return { unmount: vi.fn(async () => {}) }
}

function layer(): HTMLElement | null {
  return document.body.querySelector<HTMLElement>(`.${FLIGHT_LAYER_CLASS}`)
}

function scaleOf(host: HTMLElement): number {
  const m = /scale\(([\d.]+)\)/.exec(host.style.transform)
  return m ? Number(m[1]) : Number.NaN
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

describe('应用表面缩放飞行', () => {
  let registry: AppSurfaceRegistry
  let host: HTMLElement
  let slot: HTMLElement
  let flight: ReturnType<typeof createAppSurfaceFlight>
  let frames: { frame: (ms?: number) => void }

  beforeEach(() => {
    vi.useFakeTimers()
    document.body.innerHTML = ''
    document.documentElement.style.setProperty('--motion-ease', 'cubic-bezier(0.23, 1, 0.32, 1)')
    slot = document.createElement('div')
    slot.className = 'app-mount-slot'
    document.body.appendChild(slot)
    registry = createAppSurfaceRegistry()
    host = document.createElement('div')
    host.className = 'app-instance-host'
    registry.register(APP, host, makeHandle())
    registry.attach(APP, slot)
    // 槽里的可见矩形 = 应用区整幅（happy-dom 不做布局，手工给）
    host.getBoundingClientRect = () => SLOT_BOX as DOMRect
    // 默认「动效开着」：显式给出，不依赖测试环境对 matchMedia / anim-disabled 的实现
    flight = createAppSurfaceFlight(registry, { motionDisabled: () => false })
    frames = stubFrames()
  })

  afterEach(() => {
    vi.useRealTimers()
    vi.unstubAllGlobals()
    vi.restoreAllMocks()
    document.documentElement.removeAttribute('style')
    document.body.innerHTML = ''
  })

  it('从当前矩形起飞：实例进飞行层、记账为飞行态、起点就是当前可见矩形', () => {
    const onArrive = vi.fn()
    expect(flight.fly(APP, LAYOUT, { to: CARD_BOX, durationMs: 200, onArrive })).toBe(true)

    expect(host.parentElement, '飞行期间实例由飞行层代管').toBe(layer())
    expect(layer()?.getAttribute('aria-hidden')).toBe('true')
    expect(registry.get(APP)?.location).toBe('flight')
    expect(host.inert, '飞行中的实例不可交互').toBe(true)
    // 布局尺寸保持应用整幅（不重排 / 终端不 resize），只动 transform
    expect(host.style.width).toBe('1280px')
    expect(host.style.height).toBe('800px')
    expect(host.style.transform, '起跑帧 = 当前可见矩形（不跳变）').toBe('translate(0px, 44px) scale(1)')
    expect(host.style.transition, '逐帧写 transform，不挂 CSS 过渡').toBe('')
    expect(flight.isFlying(APP)).toBe(true)
    expect(onArrive, '没落地不回调').not.toHaveBeenCalled()
  })

  it('逐帧补间：从起点单调走到目标，到点回调；调用方接手后回收飞行层', () => {
    const onArrive = vi.fn(() => {
      // 调用方把实例交给最终容器（槽），再结束停靠
      slot.appendChild(host)
      flight.unpark(APP)
    })
    flight.fly(APP, LAYOUT, { to: CARD_BOX, durationMs: 200, onArrive })

    const scales: number[] = []
    for (let i = 0; i < 7; i++) {
      frames.frame(16)
      scales.push(scaleOf(host))
    }
    for (let i = 1; i < scales.length; i++) expect(scales[i], '单调缩小').toBeLessThan(scales[i - 1]!)
    expect(scales[0]!, '头一帧（8% 时间）已走完三成（强减速曲线）').toBeLessThan(0.9)
    expect(scales[scales.length - 1]!, '半程已接近落点').toBeLessThan(0.56)
    expect(scales[scales.length - 1]!, '没到点不到目标').toBeGreaterThan(0.5)
    expect(onArrive, '时长没到不抢跑').not.toHaveBeenCalled()

    frames.frame(100)
    expect(onArrive).toHaveBeenCalledTimes(1)
    expect(host.style.transform, '落点 = 目标矩形').toBe('translate(100px, 50px) scale(0.5)')
    expect(flight.isFlying(APP)).toBe(false)
    expect(layer(), '没有飞行了、实例也已被接手就不留飞行层').toBeNull()
  })

  it('落地时调用方没接手：实例停在飞行层里，层不拆（拆层会连实例一起从文档里摘掉）', () => {
    flight.fly(APP, LAYOUT, { to: CARD_BOX, durationMs: 200 })

    frames.frame(200)

    expect(host.parentElement, '实例仍在飞行层里，没有被悄悄摘走').toBe(layer())
    expect(host.isConnected).toBe(true)

    // 接手后层才回收
    slot.appendChild(host)
    flight.unpark(APP)
    expect(layer()).toBeNull()
  })

  it('rAF 停摆（窗口被隐藏）：兜底定时器照样落地（状态正确性不依赖逐帧回调）', () => {
    const onArrive = vi.fn()
    flight.fly(APP, LAYOUT, { to: CARD_BOX, durationMs: 200, onArrive })

    vi.advanceTimersByTime(200)
    expect(onArrive, '时长没到不抢跑').not.toHaveBeenCalled()

    vi.advanceTimersByTime(120)
    expect(onArrive).toHaveBeenCalledTimes(1)
    expect(flight.isFlying(APP)).toBe(false)
  })

  it('landed()：飞行中挂起，落地后兑现；没有飞行时立即兑现', async () => {
    expect(await flight.landed('ghost')).toBeUndefined()

    const onArrive = vi.fn()
    flight.fly(APP, LAYOUT, { to: CARD_BOX, durationMs: 200, onArrive })
    let settled = false
    const pending = flight.landed(APP).then(() => {
      settled = true
    })
    await Promise.resolve()
    expect(settled).toBe(false)

    frames.frame(200)
    await pending
    expect(settled).toBe(true)
  })

  it('飞行中改向（层收起时目标从卡片改回槽）：同一节点从当前姿态续接，落地回调换成最新意图', () => {
    const first = vi.fn()
    const second = vi.fn()
    flight.fly(APP, LAYOUT, { to: CARD_BOX, durationMs: 200, onArrive: first })
    frames.frame(50)
    const mid = scaleOf(host)

    expect(flight.fly(APP, LAYOUT, { to: SLOT_BOX, durationMs: 200, onArrive: second })).toBe(true)
    expect(host.parentElement, '改向不重新搬运').toBe(layer())
    expect(scaleOf(host), '改向不跳变：此刻仍是改向前的姿态').toBe(mid)

    frames.frame(200)
    expect(host.style.transform).toBe('translate(0px, 44px) scale(1)')
    expect(first, '旧意图作废').not.toHaveBeenCalled()
    expect(second).toHaveBeenCalledTimes(1)
  })

  it('取消：不触发落地回调，但等待方必须被兑现', async () => {
    const onArrive = vi.fn()
    flight.fly(APP, LAYOUT, { to: CARD_BOX, durationMs: 200, onArrive })
    frames.frame(32)
    const pending = flight.landed(APP)

    flight.cancel(APP)

    expect(onArrive).not.toHaveBeenCalled()
    expect(flight.isFlying(APP)).toBe(false)
    await expect(pending).resolves.toBeUndefined()
    // 取消后定时器 / 逐帧回调都不得再补一次落地
    vi.advanceTimersByTime(1000)
    frames.frame(1000)
    expect(onArrive).not.toHaveBeenCalled()
  })

  it('原地飞行（stayIn）：实例不离开容器、不进飞行层，容器被抬起；落地后停靠', () => {
    const onArrive = vi.fn()
    expect(
      flight.fly(APP, LAYOUT, { to: CARD_BOX, durationMs: 200, onArrive, stayIn: slot }),
    ).toBe(true)

    expect(host.parentElement, '原地：容器不换父节点（不触发整页重新光栅化）').toBe(slot)
    expect(layer(), '原地飞行不需要飞行层').toBeNull()
    expect(slot.classList.contains(FLIGHT_ORIGIN_CLASS), '容器抬到多任务层之上').toBe(true)
    expect(registry.get(APP)?.location).toBe('flight')

    frames.frame(200)

    expect(onArrive).toHaveBeenCalledTimes(1)
    expect(host.style.transform, '目标矩形相对容器原点').toBe('translate(100px, 50px) scale(0.5)')
    expect(host.parentElement, '落地后继续停在容器里（停靠）').toBe(slot)
    expect(slot.classList.contains(FLIGHT_ORIGIN_CLASS), '停靠期间保持抬起').toBe(true)
    expect(flight.isFlying(APP)).toBe(false)

    flight.unpark(APP)
    expect(slot.classList.contains(FLIGHT_ORIGIN_CLASS), '接手后放回原层序').toBe(false)
  })

  it('原地飞行途中改向：仍在容器里，从当前姿态续接', () => {
    flight.fly(APP, LAYOUT, { to: CARD_BOX, durationMs: 200, stayIn: slot })
    frames.frame(50)

    expect(
      flight.fly(APP, LAYOUT, { to: SLOT_BOX, durationMs: 200, stayIn: slot }),
    ).toBe(true)
    expect(host.parentElement).toBe(slot)
    frames.frame(200)
    expect(host.style.transform, '回到槽位（相对容器原点）').toBe('translate(0px, 44px) scale(1)')
  })

  it('unpark 没停靠的实例是空操作', () => {
    expect(() => flight.unpark('ghost')).not.toThrow()
    expect(slot.classList.contains(FLIGHT_ORIGIN_CLASS)).toBe(false)
  })

  it('动效被全局关掉：不飞、不搬 DOM，直接落地', () => {
    const instant = createAppSurfaceFlight(registry, { motionDisabled: () => true })
    const onArrive = vi.fn()

    expect(instant.fly(APP, LAYOUT, { to: CARD_BOX, durationMs: 200, onArrive })).toBe(true)

    expect(onArrive).toHaveBeenCalledTimes(1)
    expect(host.parentElement, '瞬时路径不做无谓的 DOM 搬运').toBe(slot)
    expect(layer()).toBeNull()
    expect(registry.get(APP)?.location).toBe('slot')
  })

  it('动效被全局关掉 + 原地飞行：摆到目标矩形并停靠（卡片位置不能只剩品牌占位）', () => {
    const instant = createAppSurfaceFlight(registry, { motionDisabled: () => true })
    const onArrive = vi.fn()

    expect(
      instant.fly(APP, LAYOUT, { to: CARD_BOX, durationMs: 200, onArrive, stayIn: slot }),
    ).toBe(true)

    expect(onArrive).toHaveBeenCalledTimes(1)
    expect(host.parentElement, '原地飞行不换父节点').toBe(slot)
    expect(host.style.transform, '瞬时落地也要摆到目标矩形').toBe(
      'translate(100px, 50px) scale(0.5)',
    )
    expect(slot.classList.contains(FLIGHT_ORIGIN_CLASS), '停靠期间保持抬起').toBe(true)
    expect(registry.get(APP)?.location).toBe('flight')
    expect(instant.isFlying(APP)).toBe(false)

    instant.unpark(APP)
    expect(slot.classList.contains(FLIGHT_ORIGIN_CLASS), '接手后放回原层序').toBe(false)
  })

  it('实例不在文档里（后台）：没有「从哪来」可飞，直接落地', () => {
    registry.detach(APP)
    const onArrive = vi.fn()

    expect(flight.fly(APP, LAYOUT, { to: CARD_BOX, durationMs: 200, onArrive })).toBe(true)

    expect(onArrive).toHaveBeenCalledTimes(1)
    expect(layer()).toBeNull()
  })

  it('未知实例 / 量不到布局尺寸：返回 false（调用方走瞬时路径）', () => {
    expect(flight.fly('ghost', LAYOUT, { to: CARD_BOX, durationMs: 200 })).toBe(false)
    expect(flight.fly(APP, { width: 0, height: 0 }, { to: CARD_BOX, durationMs: 200 })).toBe(false)
  })

  it('多个实例同时飞行互不干扰；全部落地且都被接手后飞行层才回收', () => {
    const other = document.createElement('div')
    registry.register('com.wasmnest.other', other, makeHandle())
    registry.attach('com.wasmnest.other', slot)
    other.getBoundingClientRect = () => SLOT_BOX as DOMRect

    flight.fly(APP, LAYOUT, { to: CARD_BOX, durationMs: 200 })
    flight.fly('com.wasmnest.other', LAYOUT, { to: CARD_BOX, durationMs: 200 })
    expect(layer()?.children).toHaveLength(2)

    frames.frame(200)
    expect(layer()?.children, '都落地了，但都还没被接手').toHaveLength(2)

    slot.appendChild(host)
    flight.unpark(APP)
    expect(layer(), '还停着一个').not.toBeNull()

    slot.appendChild(other)
    flight.unpark('com.wasmnest.other')
    expect(layer()).toBeNull()
  })
})
