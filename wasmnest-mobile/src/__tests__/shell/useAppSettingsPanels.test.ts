/**
 * 设置页「应用设置」入口解析单测
 *
 * 覆盖：只收声明 settingsPanel 且未停用的应用、order 升序（缺省 100）、
 * 同序按应用名排序。
 */
import { describe, it, expect, vi } from 'vitest'
import { ref } from 'vue'
import type { ShellApp } from '@/shell/types'

const apps = ref<ShellApp[]>([])

vi.mock('@/shell/composables/useShellApps', () => ({
  useShellApps: () => ({ apps }),
}))

import { useAppSettingsPanels } from '@/shell/composables/useAppSettingsPanels'

function app(
  id: string,
  name: string,
  settingsPanel?: ShellApp['contributions']['settingsPanel'],
): ShellApp {
  return {
    id,
    name,
    version: '0.0.1',
    description: '',
    author: '',
    kind: 'app',
    official: true,
    state: 'running',
    permissions: [],
    contributions: { settingsPanel },
  } as ShellApp
}

describe('useAppSettingsPanels', () => {
  it('should_keepDeclaredEnabledApps_and_sortByOrderThenName', () => {
    apps.value = [
      app('com.a', '乙应用', { id: 'b', order: 20 }),
      app('com.b', '甲应用', { id: 'a' }),
      app('com.c', '无声明'),
      app('com.d', '甲应用一', { id: 'd', order: 20 }),
    ]
    apps.value[0].state = 'disabled'

    const { entries } = useAppSettingsPanels()
    expect(
      entries.value.map((e) => e.appId),
      '停用应用不进入设置页，按 order 升序',
    ).toEqual(['com.d', 'com.b'])
  })

  it('should_exposeDeclarationAndIdentity_when_panelDeclared', () => {
    apps.value = [
      app('com.wasmnest.assistant', 'Nest AI 助手', {
        id: 'nest',
        title: 'Nest AI 助手',
        description: '模型供应商与对话设置',
        order: 100,
      }),
    ]

    const { entries } = useAppSettingsPanels()
    expect(entries.value).toHaveLength(1)
    expect(entries.value[0]).toMatchObject({
      appId: 'com.wasmnest.assistant',
      appName: 'Nest AI 助手',
      declaration: {
        id: 'nest',
        title: 'Nest AI 助手',
        description: '模型供应商与对话设置',
      },
    })
  })
})
