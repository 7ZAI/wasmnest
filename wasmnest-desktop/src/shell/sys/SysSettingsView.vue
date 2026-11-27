<template>
  <!-- ==================== 外观入口（2026-10-28 用户裁决） ====================
       背景与所有样式调整项（明暗模式 / 语言 / 字号 / 动画 / 壁纸 / 主题预设）收进
       「外观」二级页（SysAppearanceView，/sys/settings/appearance，同一张系统页卡
       内切子路由），本页只留入口卡与功能分组。 -->
  <ShellCard :title="t('shell.settings.appearanceEntry.title')" icon="theme">
    <div class="row-sw">
      <div class="lb">
        <b>{{ t('shell.settings.appearanceEntry.desc') }}</b>
      </div>
      <button class="shell-mini" @click="state.openSys('settings', 'appearance')">
        <ShellIcon name="theme" :size="12" />
        {{ t('shell.settings.appearanceEntry.open') }}
      </button>
    </div>
  </ShellCard>

  <!-- ==================== 快捷键入口（2026-10-28） ====================
       壳层键盘快捷键的查看 / 录制 / 恢复默认在二级页（/sys/settings/shortcuts，
       同一张系统页卡内切子路由），与外观入口同构。 -->
  <ShellCard :title="t('shell.settings.shortcutsEntry.title')" icon="bolt">
    <div class="row-sw">
      <div class="lb">
        <b>{{ t('shell.settings.shortcutsEntry.desc') }}</b>
      </div>
      <button class="shell-mini" @click="state.openSys('settings', 'shortcuts')">
        <ShellIcon name="bolt" :size="12" />
        {{ t('shell.settings.shortcutsEntry.open') }}
      </button>
    </div>
  </ShellCard>

  <!-- ==================== 导航（悬浮导航开关，与移动端「导航」分组同构） ====================
       液体玻璃的回主屏 / 多任务胶囊，默认关闭；开关直写壳偏好（floatingNav），
       落地渲染由 ShellHost 的 ShellFloatingNav 承担。 -->
  <ShellCard :title="t('shell.settings.nav.title')" icon="recents">
    <div class="row-sw">
      <div class="lb">
        <b>{{ t('shell.settings.nav.label') }}</b>
      </div>
      <label class="shell-sw">
        <input
          type="checkbox"
          role="switch"
          :checked="prefs.floatingNav === true"
          :aria-checked="prefs.floatingNav === true"
          :aria-label="t('shell.settings.nav.label')"
          @change="prefs.floatingNav = ($event.target as HTMLInputElement).checked"
        />
        <span class="track"></span><span class="knob"></span>
      </label>
    </div>
  </ShellCard>

  <!-- ==================== 应用设置模块区域（通用机制） ====================
       声明 contributes.settingsPanel 的应用在此渲染设置卡；壳只提供卡片、
       全局悬浮开关与面板装载点，供应商 / 模型等业务设置由应用自绘。 -->
  <SettingsAppPanelsSection />

  <!-- ==================== 系统 / 日志（复用既有设置分组组件，零重写） ====================
       链路加密策略属于应用（2026-11-04 裁决）：每个应用在自己的设置页决定，
       宿主不设整机下限、没有开关；本页的链路加密分组只是只读审计（应用策略 +
       本机指纹），便于用户看见明文暴露面。
       应用贡献的动态扩展设置项渲染在「系统设置」卡内（SettingsSystemSection），
       无独立「扩展设置」分组（用户 2026-10-22 裁决）。 -->
  <SettingsSystemSection />
  <SettingsLinkCryptoSection />
  <SettingsLoggingSection />

  <!-- 授权管理入口（一级系统页互切，spec-c §3） -->
  <ShellCard :title="t('shell.settings.permsEntry.title')" icon="shield">
    <div class="row-sw">
      <div class="lb">
        <b>{{ t('shell.settings.permsEntry.desc') }}</b>
      </div>
      <button class="shell-mini" @click="state.openSys('perms')">
        <ShellIcon name="shield" :size="12" /> {{ t('shell.settings.permsEntry.open') }}
      </button>
    </div>
  </ShellCard>

  <!-- 恢复初始设置（破坏性操作：清授权记录 + 还原默认配置，弹窗确认） -->
  <SettingsResetSection />

  <!-- 关于固定收尾（用户 2026-10-20 裁决）：版本 / 更新等只读信息放在所有可操作
       分组之后，避免破坏性复位按钮把「关于」夹在中间。 -->
  <SettingsAboutSection />
</template>

<script setup lang="ts">
/**
 * SysSettingsView — 系统页「设置」（壳内实现）
 *
 * 2026-10-28 用户裁决：背景与所有样式调整项收进「外观」二级页（SysAppearanceView），
 * 本页顶部留「外观」入口卡（与授权入口同构：desc + 打开按钮，openSys 子路由段），
 * 之后是功能分组——系统 / 日志 / 授权入口 / 复位 / 关于（关于固定最后）。
 * 授权管理入口互切到「权限与授权」系统页卡（spec-c §3 同构卡片）。
 * 行控件行样式在 shell.css（`.row-sw`，与外观 / 快捷键二级页共用）。
 */
import { useI18n } from 'vue-i18n'
import SettingsSystemSection from '@/shell/settings/SettingsSystemSection.vue'
import SettingsLinkCryptoSection from '@/shell/settings/SettingsLinkCryptoSection.vue'
import SettingsLoggingSection from '@/shell/settings/SettingsLoggingSection.vue'
import SettingsAboutSection from '@/shell/settings/SettingsAboutSection.vue'
import SettingsResetSection from '@/shell/settings/SettingsResetSection.vue'
import SettingsAppPanelsSection from '@/shell/settings/SettingsAppPanelsSection.vue'
import { useShellState } from '../composables/useShellState'
import { useShellSettings } from '../composables/useShellSettings'
import ShellIcon from '../components/ShellIcon.vue'
import ShellCard from '../components/ShellCard.vue'

const { t } = useI18n()
const state = useShellState()
const { prefs } = useShellSettings()
</script>
