import { createApp, h } from 'vue'
import { createI18n } from 'vue-i18n'
import ShellTaskSwitcher from '../src/shell/components/ShellTaskSwitcher.vue'
import { shellState } from './mockUseShellState'

const i18n = createI18n({ legacy: false, locale: 'zh-CN', messages: { 'zh-CN': {} } })
createApp({ render: () => h(ShellTaskSwitcher) }).use(i18n).mount('#app')

declare global {
  interface Window {
    mockSwitch: (key: string) => void
    mockReorder: (key: string) => void
  }
}

window.mockSwitch = shellState.activateCard
window.mockReorder = shellState.reorderOnly