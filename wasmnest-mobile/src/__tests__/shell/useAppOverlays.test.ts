/**
 * 壳级应用悬浮球：声明解析 / 开关 / 位置状态
 */
import { describe, expect, it, beforeEach } from 'vitest'
import { nextTick } from 'vue'
import { getShellRegistry } from '@/shell/registry'
import { useAppOverlays } from '@/shell/composables/useAppOverlays'
import type { ShellApp } from '@/shell/types'

const registry = getShellRegistry()

function app(patch: Partial<ShellApp> = {}): ShellApp {
  return {
    id: 'com.wasmnest.assistant',
    name: 'Nest AI 助手',
    version: '0.0.1',
    state: 'running',
    permissions: [{ key: 'ui:globalEntry', granted: true }],
    contributions: {
      globalOverlay: { id: 'nest', title: 'Nest AI 助手', order: 100, ballSize: 52 },
    },
    ...patch,
  }
}

beforeEach(() => {
  localStorage.clear()
  registry.clearApp('com.wasmnest.assistant')
})

describe('useAppOverlays', () => {
  it('声明 globalOverlay 且持有 ui:globalEntry 时进入可装载清单', async () => {
    registry.upsertApps('test', [app()])
    await nextTick()
    const overlays = useAppOverlays()

    expect(overlays.activeEntry.value?.appId).toBe('com.wasmnest.assistant')
    expect(overlays.enabled.value).toBe(true)
    expect(overlays.position.value).toEqual({ x: 1, y: 1 })
  })

  it('缺少 ui:globalEntry 权限时不装载', async () => {
    registry.upsertApps('test', [app({ permissions: [{ key: 'ui:globalEntry', granted: false }] })])
    await nextTick()
    const overlays = useAppOverlays()

    expect(overlays.activeEntry.value).toBeNull()
    expect(overlays.enabled.value).toBe(false)
  })

  it('开关与位置按声明键持久化', async () => {
    registry.upsertApps('test', [app()])
    await nextTick()
    const overlays = useAppOverlays()
    const key = overlays.activeEntry.value!.prefKey

    overlays.setEnabledFor(key, false)
    expect(overlays.isEnabledFor(key)).toBe(false)

    overlays.setPosition({ x: 0.25, y: 0.5 })
    expect(overlays.position.value).toEqual({ x: 0.25, y: 0.5 })

    overlays.resetPosition()
    expect(overlays.position.value).toEqual({ x: 1, y: 1 })
  })
})
