import type { DefineComponent } from 'vue'

/** BackToTop 组件 props */
export interface BackToTopProps {
  /** 监听的滚动容器；切换容器后只跟随新容器 */
  target?: HTMLElement | null
  /** 无障碍名与 title（由调用方传入本地化文案） */
  label: string
  /** 测试锚点；默认 `back-to-top` */
  testId?: string
  /** 浮出阈值（scrollTop 超过它才显示），默认 240 */
  threshold?: number
}

/**
 * 回到顶部按钮（共享 UI）
 *
 * 根元素 `position: absolute`，父级容器需 `position: relative`。滚动行为：
 * 超过阈值浮出；点击按「先加速、后减速、末速为 0」的曲线回顶；系统减少动效时直接跳回。
 * 用法：
 * ```vue
 * <BackToTop :target="feedEl" :label="t('...')" test-id="feed-back-to-top" />
 * ```
 */
export declare const BackToTop: DefineComponent<BackToTopProps>

export default BackToTop