/**
 * 应用表面缩放飞行（多任务层 ↔ 挂载槽的空间连续过渡）
 *
 * 同一个实例容器只有一个 DOM 节点：它要么在挂载槽（全屏）、要么在多任务卡的
 * 缩略区（等比缩小）。没有过渡时，切换是「整页瞬移成卡片」或「卡片瞬移成整页」，
 * 中间还会露出壁纸 / 空卡片（用户看到的「闪烁 / 抖动」）。这里把这次瞬移做成
 * **缩放飞行**：按 `transform` 从当前矩形补间到目标矩形，落地后由调用方决定
 * 交给最终容器（槽 / 卡片）——落点与目标矩形一致，交接那一帧没有可见变化。
 *
 * 两种起飞方式：
 * - **搬进飞行层**（默认）：容器换父节点到全屏飞行层。适合「卡片 → 槽」；
 * - **原地飞行**（`stayIn`）：容器不动，只改 transform。适合「槽 → 卡片」：整页
 *   按应用区尺寸光栅化，重新挂载会让它头几帧整页空白（2026-12-13 实机录屏：打开
 *   多任务层时页面消失、露出壁纸），原地缩放则始终有画面。原地飞行的实例落地后
 *   继续停在容器里（parked），直到 `unpark` / 再次飞行 / 被调用方搬走。
 *
 * 补间**逐帧写 transform，不挂 CSS 过渡**：WebKitGTK 2.54 在合成器驱动的动画结束
 * 那一帧会把图层回放成动画第一帧的变换——切应用时页面在落地后又缩回卡片大小
 * （2026-12-13 实机录屏 3/3 次复现）。逐帧写没有「动画结束」，也就没有那一帧。
 * 时长与曲线取壳的 `--motion-duration-base` / `--motion-ease`（与多任务层的淡入
 * 淡出同一套 token）；`prefers-reduced-motion` 与全局「动画效果」关闭时**不飞**，
 * 直接落地（瞬时切换，不做位移）。
 *
 * 本模块只做纯 DOM 记账（可单测），不 import Tauri / 应用模块；实例的最终归属
 * 仍由 `appSurfaceRegistry` 记账（飞行 / 停靠期间 location = 'flight'）。
 */
import {
  computePreviewTransform,
  type AppSurfaceRegistry,
  type AppSurfaceSize,
} from './appSurfaceRegistry'
import { isMotionDisabled, motionEasing } from './motion'

/** 实例可见画面在视口里的矩形（px） */
export interface SurfaceBox {
  left: number
  top: number
  width: number
  height: number
}

export interface SurfaceFlightRequest {
  /** 目标盒（视口坐标）：卡片缩略区（按 contain 落位）或挂载槽（铺满） */
  to: SurfaceBox
  /** 飞行时长（ms）；≤ 0 = 不飞，直接落地 */
  durationMs: number
  /**
   * 落地回调（飞行不再持有实例，容器停在目标矩形）：调用方把它交给最终容器
   * （`attach` / `attachPreview` / `detach`）或让它继续停着。**取消**飞行时不调用。
   */
  onArrive?: () => void
  /** 原地飞行：实例不离开这个容器（坐标相对它算），容器由本模块抬到多任务层之上 */
  stayIn?: HTMLElement
}

export interface AppSurfaceFlight {
  /**
   * 让实例从当前可见矩形飞向 `to`；已在飞行中则**改向**（从当前姿态续接，不跳变）。
   * 返回 false = 没有该实例 / 量不到布局尺寸（调用方走瞬时路径）。
   */
  fly(appId: string, layout: AppSurfaceSize, req: SurfaceFlightRequest): boolean
  /** 取消飞行（不触发落地回调；容器留在原地，由调用方接手） */
  cancel(appId: string): void
  /** 结束停靠：实例已被调用方搬走 / 交给别的容器，容器不再需要被抬着 */
  unpark(appId: string): void
  isFlying(appId: string): boolean
  /** 飞行结束（落地或取消）后兑现；没有飞行时立即兑现 */
  landed(appId: string): Promise<void>
}

/** 飞行层类名（全局样式在 `AppMountSlot.vue` 的非 scoped 块里） */
export const FLIGHT_LAYER_CLASS = 'app-surface-flight-layer'
/** 原地飞行 / 停靠期间挂在容器上的类（抬到多任务层之上，且不拦点击） */
export const FLIGHT_ORIGIN_CLASS = 'is-surface-flying'

/** 落地兜底：rAF 停摆（窗口被隐藏）时到点由定时器落地，实例不能永远悬在飞行层里 */
const ARRIVE_GRACE_MS = 120

interface Offset {
  left: number
  top: number
}

/** 补间里的三个量：平移 + 等比缩放（与 CSS `translate() scale()` 的参数一一对应） */
interface Pose {
  tx: number
  ty: number
  scale: number
}

interface Running {
  host: HTMLElement
  onArrive?: () => void
  /** 坐标原点（视口坐标）：飞行层的原点，或原地飞行容器的原点 */
  offset: Offset
  /** 原地飞行的容器（null = 搬进飞行层） */
  container: HTMLElement | null
  from: Pose
  to: Pose
  /** 当前姿态（改向时从这里续接） */
  cur: Pose
  ease: (x: number) => number
  start: number
  durationMs: number
  raf: number
  timer: ReturnType<typeof setTimeout>
  waiters: Array<() => void>
}

function toBox(rect: DOMRect): SurfaceBox {
  return { left: rect.left, top: rect.top, width: rect.width, height: rect.height }
}

function relative(box: SurfaceBox, offset: Offset): SurfaceBox {
  return {
    left: box.left - offset.left,
    top: box.top - offset.top,
    width: box.width,
    height: box.height,
  }
}

/** `box` 对应的姿态：contain 等比落进盒子、居中（布局尺寸保持应用整幅） */
function poseOf(layout: AppSurfaceSize, box: SurfaceBox): Pose {
  const { x, y, scale } = computePreviewTransform(layout, box.width, box.height)
  return { tx: box.left + x, ty: box.top + y, scale }
}

const round = (value: number): number => Math.round(value * 1000) / 1000

function writePose(host: HTMLElement, pose: Pose): void {
  host.style.transformOrigin = '0 0'
  host.style.transform = `translate(${round(pose.tx)}px, ${round(pose.ty)}px) scale(${round(pose.scale)})`
}

/** 把容器摆到 `box`：布局尺寸固定为应用整幅，只动 transform（终端不 resize、不重排） */
function place(host: HTMLElement, layout: AppSurfaceSize, box: SurfaceBox): Pose {
  host.style.position = 'absolute'
  host.style.left = '0'
  host.style.top = '0'
  host.style.width = `${layout.width}px`
  host.style.height = `${layout.height}px`
  const pose = poseOf(layout, box)
  writePose(host, pose)
  return pose
}

export function createAppSurfaceFlight(
  registry: AppSurfaceRegistry,
  env: { motionDisabled?: () => boolean } = {},
): AppSurfaceFlight {
  const flights = new Map<string, Running>()
  /** 落地后仍停在容器里的实例（appId → 容器：原地飞行的槽，或飞行层） */
  const parked = new Map<string, HTMLElement>()
  let layer: HTMLElement | null = null

  function ensureLayer(): HTMLElement {
    if (layer?.isConnected) return layer
    layer = document.createElement('div')
    layer.className = FLIGHT_LAYER_CLASS
    // 纯视觉层：实例在飞行中本就 inert，飞行层不参与无障碍树
    layer.setAttribute('aria-hidden', 'true')
    document.body.appendChild(layer)
    return layer
  }

  function dropLayer(): void {
    if (flights.size > 0 || !layer) return
    // 落地后还没被调用方接手的实例仍停在飞行层里：拆层会把它连同层一起从文档里
    // 摘掉（整页消失）——宁可让层留着，等接手时再回收
    for (const holder of parked.values()) if (holder === layer) return
    layer.remove()
    layer = null
  }

  /** 容器里没有飞行 / 停靠的实例了：放回原层序 */
  function lowerIfFree(container: HTMLElement): void {
    for (const c of parked.values()) if (c === container) return
    for (const f of flights.values()) if (f.container === container) return
    container.classList.remove(FLIGHT_ORIGIN_CLASS)
  }

  function finish(appId: string, arrived: boolean): void {
    const flight = flights.get(appId)
    if (!flight) return
    flights.delete(appId)
    cancelAnimationFrame(flight.raf)
    clearTimeout(flight.timer)
    // 落地后实例仍停在容器里：原地飞行停在槽里；搬进飞行层的停在层里——都算停靠，
    // 等调用方接手（`unpark` / 再次飞行 / 被搬走）
    const holder = flight.host.parentElement
    if (holder && (holder === flight.container || (flight.container === null && holder === layer))) {
      parked.set(appId, holder)
    }
    try {
      if (arrived) flight.onArrive?.()
    } finally {
      // 落地回调抛错也不能让等待方（挂载槽换位）永远挂着
      for (const resolve of flight.waiters.splice(0)) resolve()
      dropLayer()
    }
  }

  function tick(appId: string): void {
    const flight = flights.get(appId)
    if (!flight) return
    const p = Math.min(1, Math.max(0, (performance.now() - flight.start) / flight.durationMs))
    if (p < 1) {
      const e = flight.ease(p)
      flight.cur = {
        tx: flight.from.tx + (flight.to.tx - flight.from.tx) * e,
        ty: flight.from.ty + (flight.to.ty - flight.from.ty) * e,
        scale: flight.from.scale + (flight.to.scale - flight.from.scale) * e,
      }
      writePose(flight.host, flight.cur)
      flight.raf = requestAnimationFrame(() => tick(appId))
      return
    }
    flight.cur = flight.to
    writePose(flight.host, flight.to)
    finish(appId, true)
  }

  /** 从 `from` 起跑（改向时从当前姿态续接），并挂上 rAF 停摆时的落地兜底 */
  function arm(appId: string, flight: Running, durationMs: number): void {
    cancelAnimationFrame(flight.raf)
    clearTimeout(flight.timer)
    flight.from = flight.cur
    flight.start = performance.now()
    flight.durationMs = durationMs
    flight.raf = requestAnimationFrame(() => tick(appId))
    flight.timer = setTimeout(() => finish(appId, true), durationMs + ARRIVE_GRACE_MS)
  }

  return {
    fly(appId, layout, req) {
      const surface = registry.get(appId)
      if (!surface) return false
      if (!(layout.width > 0) || !(layout.height > 0)) return false
      const host = surface.host
      const running = flights.get(appId)
      const instant = req.durationMs <= 0 || (env.motionDisabled ?? isMotionDisabled)()
      if (instant) {
        // 不飞：直接落地。原地飞行（stayIn）必须把实例摆到目标矩形并停靠——
        // 调用方（多任务层入场）依赖「落地后实例停在卡片位置」，否则前台页会
        // 以全屏尺寸留在槽里被层盖住，卡片只剩品牌占位。
        if (running) finish(appId, false)
        parked.delete(appId)
        const stayInEl = req.stayIn ?? null
        if (stayInEl) {
          const offset = {
            left: stayInEl.getBoundingClientRect().left,
            top: stayInEl.getBoundingClientRect().top,
          }
          host.inert = true
          host.style.removeProperty('transition')
          if (host.parentElement !== stayInEl) stayInEl.appendChild(host)
          place(host, layout, relative(req.to, offset))
          stayInEl.classList.add(FLIGHT_ORIGIN_CLASS)
          registry.markFlight(appId)
          parked.set(appId, stayInEl)
        }
        req.onArrive?.()
        // 停靠到容器后飞行层已空：回收（仍停在层里的实例要留着，见 dropLayer）
        if (host.parentElement !== layer) dropLayer()
        return true
      }

      if (running) {
        // 已在飞行：从当前姿态改向新目标（打断不跳变），落地回调换成最新意图
        running.onArrive = req.onArrive
        running.to = poseOf(layout, relative(req.to, running.offset))
        arm(appId, running, req.durationMs)
        return true
      }

      const from = host.getBoundingClientRect()
      if (!host.isConnected || !(from.width > 0) || !(from.height > 0)) {
        // 后台实例（不在文档里）或量不到矩形：没有「从哪来」可飞，直接落地
        req.onArrive?.()
        return true
      }

      const container = req.stayIn ?? null
      const offset: Offset = container
        ? { left: container.getBoundingClientRect().left, top: container.getBoundingClientRect().top }
        : { left: 0, top: 0 }
      parked.delete(appId)

      // 先把起始矩形落成内联 transform（实例从当前可见矩形起飞，不跳变），再搬进
      // 飞行层 / 抬起容器；目标姿态由逐帧补间写过去
      host.inert = true
      host.style.removeProperty('transition')
      const start = place(host, layout, relative(toBox(from), offset))
      if (container) container.classList.add(FLIGHT_ORIGIN_CLASS)
      else ensureLayer().appendChild(host)
      registry.markFlight(appId)

      const flight: Running = {
        host,
        onArrive: req.onArrive,
        offset,
        container,
        from: start,
        to: poseOf(layout, relative(req.to, offset)),
        cur: start,
        ease: motionEasing(),
        start: 0,
        durationMs: req.durationMs,
        raf: 0,
        timer: 0 as unknown as ReturnType<typeof setTimeout>,
        waiters: [],
      }
      flights.set(appId, flight)
      arm(appId, flight, req.durationMs)
      return true
    },

    cancel(appId) {
      finish(appId, false)
    },

    unpark(appId) {
      const container = parked.get(appId)
      if (!container) return
      parked.delete(appId)
      lowerIfFree(container)
      // 飞行层里没有飞行 / 停靠的实例了才回收
      dropLayer()
    },

    isFlying(appId) {
      return flights.has(appId)
    },

    landed(appId) {
      const flight = flights.get(appId)
      if (!flight) return Promise.resolve()
      return new Promise<void>((resolve) => {
        flight.waiters.push(resolve)
      })
    },
  }
}
