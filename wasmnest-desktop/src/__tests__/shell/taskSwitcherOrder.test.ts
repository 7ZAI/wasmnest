import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { nextTick, ref } from 'vue'
import { mount, type VueWrapper } from '@vue/test-utils'

/**
 * 多任务卡片顺序稳定（2026-12-01 用户反馈「切换后台应用时卡片抖动」）
 *
 * 切换卡会同步触发 MRU 置顶（数据层 `cards` 重排）并收起全屏层。渲染顺序若直接
 * 跟随 `cards`，离场渐隐期间整组卡会先瞬间换位——看起来就是卡片抖一下。
 * 契约：一次打开期间顺序冻结在打开那一刻；下次打开才取最新顺序。
 */

vi.mock('vue-i18n', async (importOriginal) => {
  const actual = await importOriginal<typeof import('vue-i18n')>()
  return { ...actual, useI18n: () => ({ t: (key: string) => key }) }
})

const mocks = vi.hoisted(() => ({
  state: null as unknown as Record<string, unknown>,
}))

vi.mock('@/shell/composables/useShellState', () => ({ useShellState: () => mocks.state }))
vi.mock('@/shell/composables/useShellApps', () => ({
  useShellApps: () => ({
    appOf: () => undefined,
    tones: { value: {} },
    displayStates: { value: {} },
  }),
}))

import ShellTaskSwitcher from '@/shell/components/ShellTaskSwitcher.vue'

let wrapper: VueWrapper | null = null

function cardOrder(): string[] {
  return Array.from(document.body.querySelectorAll('.ts-card .ts-nm')).map(
    (node) => node.textContent ?? '',
  )
}

beforeEach(() => {
  mocks.state = {
    recentsOpen: ref(true),
    cards: ref(['sys:a', 'sys:b', 'sys:c']),
    activeCard: ref<string | null>(null),
    cardTitleOf: (key: string) => key,
    activateCard: vi.fn(),
    closeCard: vi.fn(),
    stopAllCards: vi.fn(),
    toggleRecents: vi.fn(),
  }
  wrapper = mount(ShellTaskSwitcher, { attachTo: document.body })
})

afterEach(() => {
  wrapper?.unmount()
  wrapper = null
  document.body.innerHTML = ''
})

describe('多任务卡片顺序稳定', () => {
  it('打开期间数据层重排（MRU 置顶）不改变已显示的卡位', async () => {
    await nextTick()
    expect(cardOrder()).toEqual(['sys:a', 'sys:b', 'sys:c'])

    // 模拟点第三张卡：activateCard 同步把该卡 MRU 置顶
    ;(mocks.state.cards as { value: string[] }).value = ['sys:c', 'sys:a', 'sys:b']
    await nextTick()

    expect(cardOrder()).toEqual(['sys:a', 'sys:b', 'sys:c'])
  })

  it('下次打开取最新顺序（快照不跨会话滞留）', async () => {
    await nextTick()
    ;(mocks.state.cards as { value: string[] }).value = ['sys:c', 'sys:a', 'sys:b']
    ;(mocks.state.recentsOpen as { value: boolean }).value = false
    await nextTick()

    ;(mocks.state.recentsOpen as { value: boolean }).value = true
    await nextTick()

    expect(cardOrder()).toEqual(['sys:c', 'sys:a', 'sys:b'])
  })
})
