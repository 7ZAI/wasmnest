/**
 * 多任务层的淡入淡出（逐帧写 `opacity`，**不走 CSS opacity 过渡 / 动画**）
 *
 * 为什么不用 CSS transition / @keyframes / WAAPI：WebKitGTK 2.54 在**合成器驱动的
 * opacity 动画结束那一帧**会把画面回放成动画第一帧的样子——层淡入结束后又闪一帧
 * 半透明、淡出结束后卡片又闪一帧（2026-12-13 实测：最小页里 transition 2/3、WAAPI
 * 3/3、keyframes 2/3 次复现，实机录屏同样拍到；逐帧写内联 opacity 3/3 次干净）。
 * 逐帧写没有「动画结束」这件事，也就没有那一帧。
 *
 * 时长与曲线取壳的 token（`--motion-duration-fast` / `--motion-ease`），动效被全局
 * 关掉或量不到时长时直接到位。
 *
 * 只做纯 DOM 记账（可单测），不 import Tauri / 应用模块。
 */
import { isMotionDisabled, motionEasing, motionTokenMs } from './motion'

export interface LayerFade {
  /**
   * 从元素当前的透明度补间到 `to`（0..1），到点调用 `done`。
   * 补间途中再次 `run` = 改向：从当前值续接，被打断的那次 `done` 不调用。
   */
  run(to: number, done?: () => void): void
  /** 停掉补间（停在当前值，不回调） */
  stop(): void
}

/** 壳的淡入淡出时长（ms）；量不到 token → 0（调用方直接到位） */
export function layerFadeDurationMs(): number {
  return motionTokenMs('--motion-duration-fast')
}

/** 壳的缓动曲线（`--motion-ease`）；解析不了 → 线性 */
export function layerFadeEasing(): (x: number) => number {
  return motionEasing()
}

function readOpacity(el: HTMLElement): number {
  const value = Number.parseFloat(getComputedStyle(el).opacity)
  return Number.isFinite(value) ? value : 1
}

/**
 * 给一组元素做同步的透明度补间（层里的压暗层 + 内容层）。
 *
 * 内联 `opacity` 压过类规则，所以调用方只管切状态类（`is-entering` / `is-leaving`），
 * 补间自己从「此刻的计算值」起跑——中途被打断也不会跳变。
 */
export function createLayerFade(
  elements: () => Array<HTMLElement | null>,
  env: { motionDisabled?: () => boolean } = {},
): LayerFade {
  let raf = 0
  let pending: (() => void) | undefined

  const targets = (): HTMLElement[] =>
    elements().filter((el): el is HTMLElement => el !== null && el.isConnected)

  const write = (value: number): void => {
    for (const el of targets()) el.style.opacity = value.toFixed(4)
  }

  function stop(): void {
    if (raf !== 0) {
      cancelAnimationFrame(raf)
      raf = 0
    }
    pending = undefined
  }

  function run(to: number, done?: () => void): void {
    stop()
    const els = targets()
    if (els.length === 0) {
      done?.()
      return
    }
    const ms = layerFadeDurationMs()
    if (ms <= 0 || (env.motionDisabled ?? isMotionDisabled)()) {
      // 动效关掉 / 量不到时长：直接到位（内联值留着，状态类的切换晚一拍也不闪）
      write(to)
      done?.()
      return
    }
    const from = readOpacity(els[0]!)
    const ease = layerFadeEasing()
    const start = performance.now()
    pending = done
    write(from)
    const tick = (): void => {
      const p = Math.min(1, Math.max(0, (performance.now() - start) / ms))
      if (p < 1) {
        write(from + (to - from) * ease(p))
        raf = requestAnimationFrame(tick)
        return
      }
      raf = 0
      write(to)
      const finish = pending
      pending = undefined
      finish?.()
    }
    raf = requestAnimationFrame(tick)
  }

  return { run, stop }
}
