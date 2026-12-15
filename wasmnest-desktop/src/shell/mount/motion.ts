/**
 * 壳的动效 token 与缓动（缩放飞行与层的淡入淡出共用）
 *
 * 时长 / 曲线的真源是壳的 CSS 变量（`--motion-duration-fast` / `--motion-duration-base` /
 * `--motion-ease`）：脚本只读、不另立一套；量不到就退回「没有动效」（时长 0、线性
 * 曲线），不替壳猜数值。
 *
 * 只做纯计算（可单测），不 import Tauri / 应用模块。
 */

/** 动效是否被全局关掉（系统减弱动态 / 设置页「动画效果」关闭） */
export function isMotionDisabled(): boolean {
  if (typeof window === 'undefined' || typeof document === 'undefined') return true
  if (
    typeof window.matchMedia === 'function' &&
    window.matchMedia('(prefers-reduced-motion: reduce)').matches
  ) {
    return true
  }
  return document.documentElement.classList.contains('anim-disabled')
}

/** 读时长 token（ms，`130ms` / `0.2s` 两种写法都认）；量不到 / 非正数 → 0 */
export function motionTokenMs(token: string): number {
  if (typeof document === 'undefined') return 0
  const raw = getComputedStyle(document.documentElement).getPropertyValue(token).trim()
  const value = Number.parseFloat(raw)
  if (!Number.isFinite(value) || value <= 0) return 0
  return raw.endsWith('ms') ? value : value * 1000
}

/** `cubic-bezier(x1, y1, x2, y2)` 的 y(x)：牛顿迭代，失败退二分 */
export function cubicBezier(
  x1: number,
  y1: number,
  x2: number,
  y2: number,
): (x: number) => number {
  const cx = 3 * x1
  const bx = 3 * (x2 - x1) - cx
  const ax = 1 - cx - bx
  const cy = 3 * y1
  const by = 3 * (y2 - y1) - cy
  const ay = 1 - cy - by
  const sx = (t: number): number => ((ax * t + bx) * t + cx) * t
  const sy = (t: number): number => ((ay * t + by) * t + cy) * t
  const dx = (t: number): number => (3 * ax * t + 2 * bx) * t + cx
  return (x: number): number => {
    if (!(x > 0)) return 0
    if (x >= 1) return 1
    let t = x
    for (let i = 0; i < 8; i++) {
      const err = sx(t) - x
      if (Math.abs(err) < 1e-5) return sy(t)
      const d = dx(t)
      if (Math.abs(d) < 1e-6) break
      t -= err / d
    }
    let lo = 0
    let hi = 1
    t = x
    for (let i = 0; i < 24; i++) {
      const v = sx(t)
      if (Math.abs(v - x) < 1e-5) break
      if (v < x) lo = t
      else hi = t
      t = (lo + hi) / 2
    }
    return sy(t)
  }
}

/** 壳的缓动曲线（`--motion-ease`）；量不到 / 解析不了 → 线性 */
export function motionEasing(): (x: number) => number {
  if (typeof document === 'undefined') return (x) => x
  const raw = getComputedStyle(document.documentElement)
    .getPropertyValue('--motion-ease')
    .trim()
  const m = /cubic-bezier\(\s*(-?[\d.]+)\s*,\s*(-?[\d.]+)\s*,\s*(-?[\d.]+)\s*,\s*(-?[\d.]+)\s*\)/.exec(
    raw,
  )
  if (!m) return (x) => x
  const [x1, y1, x2, y2] = [Number(m[1]), Number(m[2]), Number(m[3]), Number(m[4])]
  if (![x1, y1, x2, y2].every((n) => Number.isFinite(n))) return (x) => x
  return cubicBezier(x1, y1, x2, y2)
}
