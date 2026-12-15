/**
 * 宿主事件面 → 插件（票 15；2026-12 会话事件下沉）
 *
 * 宿主 Rust 只做插件事件帧**零解析透传**（`ws_plugin_event` = `{event, payload}`）；
 * 事件名与载荷语义归发送方 wasm 应用。本模块把原始事件按**白名单**映射为
 * `MobileHostSessionEvent`（经 mobileApi.onSessionEvent 注入），插件不裸听宿主
 * 内部事件名。
 */

import { watch } from 'vue'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import type { MobileHostSessionEvent, Disposable } from '@binblink/wasmnest-plugin-sdk-mobile'
import { logger } from '@/utils/frontendLogger'
import { useMobileConnection } from '@/composables/useMobileConnection'

/** 订阅宿主会话/连接生命周期事件；返回 Disposable（dispose 幂等） */
export function subscribeHostSessionEvents(
  handler: (event: MobileHostSessionEvent) => void,
): Disposable {
  const unlisteners: UnlistenFn[] = []
  let disposed = false

  const register = (name: string, map: (payload: any) => MobileHostSessionEvent | null): void => {
    void listen(name, (event) => {
      const mapped = map(event.payload)
      if (mapped) handler(mapped)
    })
      .then((un) => {
        if (disposed) un()
        else unlisteners.push(un)
      })
      .catch((e) => {
        // 非 Tauri 环境（单测 / dev-shell）：联动缺失不影响主链路，记日志即可
        logger.warn(`[HostEvents] listen ${name} failed:`, e)
      })
  }

  register('ws_disconnected', () => ({ type: 'disconnected' }))
  register('ws_unexpected_disconnect', () => ({ type: 'disconnected' }))

  // 连接状态归零是「手动断开 / 切换设备前置清理 / 意外断开」的统一路径（后两者不
  // 必然带 ws_disconnected 事件）：订阅该翻转，插件据此清订阅信念（幂等双保险）
  const connection = useMobileConnection()
  const stopWatch = watch(
    () => connection.isConnected.value,
    (connected) => {
      if (!connected) handler({ type: 'disconnected' })
    },
  )

  // 原始插件事件 → 会话生命周期事件（事件名是桌面应用 wire，宿主零解析）
  void listen<{ event: string; payload: any }>('ws_plugin_event', (event) => {
    const name = event.payload?.event
    const payload = event.payload?.payload
    switch (name) {
      case 'session:created':
      case 'session:status-changed':
        handler({
          type: 'session_status',
          sessionId: payload?.session?.id ?? payload?.session_id,
          newStatus: payload?.session?.status ?? payload?.new_status,
        })
        break
      case 'session:stopped':
        handler({ type: 'session_stopped', sessionId: payload?.session_id })
        break
      case 'session:removed':
        handler({ type: 'session_removed', sessionId: payload?.session_id })
        break
      default:
        break
    }
  })
    .then((un) => {
      if (disposed) un()
      else unlisteners.push(un)
    })
    .catch((e) => logger.warn('[HostEvents] listen ws_plugin_event failed:', e))

  return {
    dispose() {
      disposed = true
      stopWatch()
      for (const un of unlisteners) un()
      unlisteners.length = 0
    },
  }
}
