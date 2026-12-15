import { describe, it, expect, vi } from 'vitest'
import { nextTick, reactive, ref } from 'vue'
import { shallowMount } from '@vue/test-utils'

/**
 * 系统页换页时页体回到顶部
 *
 * 页体（`.sys-body`）是所有系统页共用的同一个滚动容器：上一页滚到一半，换页后
 * 新页会停在同一个滚动位置（一进来就在半腰），看起来像切换没切干净。契约：换
 * 系统页 / 二级页时页体回到顶部；同一页内不动。
 */
const route = reactive({
  params: { pageId: 'settings', sub: undefined as string | undefined },
  path: '/sys/settings',
})

vi.mock('vue-router', () => ({
  useRoute: () => route,
  useRouter: () => ({ push: vi.fn() }),
}))
vi.mock('vue-i18n', async (importOriginal) => {
  const actual = await importOriginal<typeof import('vue-i18n')>()
  return { ...actual, useI18n: () => ({ t: (key: string) => key }) }
})
vi.mock('@/shell/composables/useAppSettingsPanels', () => ({
  useAppSettingsPanels: () => ({ entries: ref([]) }),
}))

import ShellCardScreen from '@/shell/components/ShellCardScreen.vue'

describe('系统页换页滚动位置', () => {
  it('换系统页 / 二级页时页体回到顶部', async () => {
    const wrapper = shallowMount(ShellCardScreen, { attachTo: document.body })
    const body = wrapper.find('.sys-body').element as HTMLElement

    body.scrollTop = 120
    // 前置：滚动位置在测试环境里可写（否则下面的断言恒真，等于没测）
    expect(body.scrollTop).toBe(120)
    route.params.pageId = 'apps'
    await nextTick()
    expect(body.scrollTop, '换系统页应回到顶部').toBe(0)

    body.scrollTop = 80
    route.params.pageId = 'settings'
    route.params.sub = 'appearance'
    await nextTick()
    expect(body.scrollTop, '进二级页应回到顶部').toBe(0)

    wrapper.unmount()
  })
})
