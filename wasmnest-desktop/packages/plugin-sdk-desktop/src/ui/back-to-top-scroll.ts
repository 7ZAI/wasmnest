/**
 * 回到顶部的滚动曲线：前半程匀加速、后半程匀减速，终点速度为 0。
 *
 * 0 → 1 的进度映射到 0 → 1 的位移比例；端点固定，便于动画结束时精确落到顶部。
 */
export function easeInOutCubic(t: number): number {
  if (t <= 0) return 0
  if (t >= 1) return 1
  return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2
}

/** 距离越远时长略长，但收在 320–560ms：长列表不拖沓，短距离也不会一闪而过。 */
export function scrollDuration(distance: number): number {
  return Math.min(560, Math.max(320, 200 + Math.sqrt(Math.max(0, distance)) * 6))
}