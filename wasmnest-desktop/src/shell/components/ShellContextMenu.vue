<template>
  <Teleport to="body">
    <div
      v-if="menu"
      class="shell-ctx-root shell-glass fixed z-[var(--z-menu)] min-w-[168px] p-1.5 border border-[var(--border-strong)] rounded-[var(--radius-card)] shadow-[var(--shadow-card-hover)]"
      :style="{ left: left, top: top }"
      role="menu"
      :aria-label="t('shell.ctx.aria')"
      @contextmenu.prevent
    >
      <button
        v-if="running && !service"
        class="it"
        role="menuitem"
        @click="act(stopApp)"
      >
        <ShellIcon name="stop" :size="13" />
        {{ t('shell.ctx.stop') }}
      </button>
      <!-- 启动只看运行态（服务未运行照样可开）；运行中的服务应用两个启停项都不渲染 -->
      <button v-else-if="!running" class="it" role="menuitem" @click="act(openApp)">
        <ShellIcon name="play" :size="13" />
        {{ t('shell.ctx.startOpen') }}
      </button>
      <button class="it" role="menuitem" @click="act(manage)">
        <ShellIcon name="info" :size="13" /> {{ t('shell.ctx.manage') }}
      </button>
      <button class="it" role="menuitem" @click="act(perms)">
        <ShellIcon name="shield" :size="13" /> {{ t('shell.ctx.perms') }}
      </button>
      <div v-if="removable" class="sep"></div>
      <button
        v-if="removable"
        class="it danger"
        role="menuitem"
        :disabled="running"
        :title="t('shell.apps.uninstallDisabled')"
        @click="act(uninstallApp)"
      >
        <ShellIcon name="trash" :size="13" /> {{ t('shell.ctx.uninstall') }}
      </button>
    </div>
  </Teleport>
</template>
<script setup lang="ts">
/**
 * ShellContextMenu — 应用图标右键菜单（启动/停用 / 管理 / 权限 / 卸载）
 *
 * 2026-10-17 lifecycle-sync 改造后：停用 / 卸载语义**复活为真实动作**（D2）——
 * 停用 = deactivate 真停用 + 摘运行面；卸载 = 数据清理确认弹窗（仅用户安装）。
 * 运行中的应用不可卸载（后端门禁同口径，前端先行置灰避免无反馈点击）。
 *
 * 服务型应用（L1/L2，`isServiceKind`）不渲染「停用」（2026-10-23 裁决，
 * keepalive spec §3.3）：关闭唯一入口 = 应用管理页；「启动」只看运行态不受限，
 * 运行中的服务应用两个启停项都不渲染。
 */
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { useShellState } from '../composables/useShellState'
import { isServiceKind, useShellApps } from '../composables/useShellApps'
import ShellIcon from './ShellIcon.vue'

const { t } = useI18n()
const state = useShellState()
const appsStore = useShellApps()

const menu = computed(() => state.ctxMenu.value)
const app = computed(() => (menu.value ? appsStore.appOf(menu.value.appId) : null))
const running = computed(
  () => app.value?.state === 'running' || app.value?.state === 'degraded',
)
const service = computed(() => isServiceKind(app.value?.kind))
/** L3 业务应用可卸载（内置随包应用同样支持；服务不提供卸载面） */
const removable = computed(() => Boolean(app.value) && !service.value)
/** 贴边约束（菜单不超出视口） */
const left = computed(() => {
  const m = menu.value
  return m ? Math.min(m.x, window.innerWidth - 190) + 'px' : '0px'
})
const top = computed(() => {
  const m = menu.value
  return m ? Math.min(m.y, window.innerHeight - 160) + 'px' : '0px'
})

function act(fn: () => void | Promise<void>) {
  state.ctxMenu.value = null
  void fn()
}
function openApp() {
  if (app.value) void state.openApp(app.value.id)
}
function stopApp() {
  if (app.value) void state.stopApp(app.value.id)
}
/** 管理：打开系统页「应用管理」（选中态由管理页自行拉取清单） */
function manage() {
  state.openSys('apps')
}
function perms() {
  state.openSys('perms')
}
function uninstallApp() {
  if (app.value) {
    state.dialog.value = 'uninstall'
    state.dialogAppId.value = app.value.id
  }
}
</script>
<style scoped>
.it {
  display: flex;
  align-items: center;
  gap: 9px;
  width: 100%;
  padding: 7px 9px;
  border-radius: var(--radius-button);
  font-size: calc(12.5px * var(--ui-scale));
  color: var(--text-primary);
  cursor: pointer;
  transition: background-color var(--motion-duration-fast) var(--motion-ease);
}
/* 图标降一档灰：菜单项的主语是文字，图标只做识别锚点（同色同重会跟文字抢注意力） */
.it svg {
  color: var(--text-secondary);
  flex-shrink: 0;
}
.it:hover {
  background: var(--bg-hover);
}
.it.danger {
  color: var(--color-danger-ink);
}
.it.danger svg {
  color: inherit;
}
.it.danger:hover {
  background: var(--color-danger-light);
}
.sep {
  height: 1px;
  margin: 4px 2px;
  background: var(--border);
}
.it:disabled {
  opacity: 0.4;
  cursor: default;
}
.it:disabled:hover {
  background: none;
}
/* 菜单入场：从左上角（弹出点）轻微放大到位——菜单是「从指针长出来」的东西，
   纯淡入会像一块早就存在的面板突然显形 */
.shell-ctx-root {
  transform-origin: top left;
  animation: ctx-in var(--motion-duration-fast) var(--motion-ease);
}
@keyframes ctx-in {
  from {
    opacity: 0;
    transform: scale(0.96);
  }
  to {
    opacity: 1;
    transform: none;
  }
}

/* 菜单 Teleport 到 body，壳根的统一降级规则够不到：减弱动态下只保留瞬时显形，
   不做从指针位置长出来的缩放。 */
@media (prefers-reduced-motion: reduce) {
  .shell-ctx-root {
    animation: none;
  }
}
</style>
