import { defineStore } from 'pinia'
import { logger } from '@/utils/frontendLogger'
import { ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { ensureHostCredential } from '@/plugin/credentials'

export interface Settings {
  network: {
    port: number
    // QR 码使用的 IP 地址（用于多网卡环境）
    qr_host?: string
  }
  ui: {
    theme: string
    /** 宿主 UI 字号（由应用设置档位映射；终端业务设置归各 wasm 应用自持） */
    terminal_font_size: number
    // 语言偏好
    language?: string
    // 是否在后台时发送通知
    notify_in_background?: boolean
    // 主色色板已于 2026-10-16 移出宿主（归各 wasm-app 自持，见 settings.accentPalette）；
    // 类型里不再有 palette 字段，loadSettings 也会把它从历史存档里剔除。
  }
}

const defaultSettings: Settings = {
  network: {
    port: 8765,
  },
  ui: {
    theme: 'system',
    terminal_font_size: 12,
    language: 'zh-CN',
    notify_in_background: true,
  },
}

export const useSettingsStore = defineStore('settings', () => {
  const settings = ref<Settings>(JSON.parse(JSON.stringify(defaultSettings)))

  async function loadSettings() {
    try {
      const loaded = await invoke<Settings>('get_app_settings')
      // ui 里显式剔除历史遗留的 palette：主色已下沉到 wasm-app 自持的 accentPalette
      // （mobile.accentPalette），宿主再留着这个键只会让旧值看起来「还在生效」。
      // 走 Record 断言是因为 Settings['ui'] 已不再声明 palette，但后端存档里可能还有。
      const { palette: _retiredPalette, ...ui } = {
        ...defaultSettings.ui,
        ...loaded.ui,
      } as Record<string, unknown> & Settings['ui']
      settings.value = {
        network: { ...defaultSettings.network, ...loaded.network },

        ui,
      }
    } catch (e) {
      logger.error('[Settings] Failed to load settings:', e)
    }
  }

  async function saveSettings(newSettings: Partial<Settings>) {
    try {
      const merged = { ...settings.value, ...newSettings }
      await invoke('save_app_settings', {
        settings: merged,
        credential: await ensureHostCredential(),
      })
      settings.value = merged
    } catch (e) {
      logger.error('[Settings] Failed to save settings:', e)
    }
  }

  return {
    settings,
    loadSettings,
    saveSettings,
  }
})
