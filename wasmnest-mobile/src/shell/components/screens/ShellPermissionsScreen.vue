<template>
  <div class="flex flex-col h-full min-h-0">
    <!-- ==================== 页头 ==================== -->
    <header class="flex items-center gap-2 px-2 pt-2 pb-1 flex-shrink-0">
      <button
        type="button"
        class="flex items-center justify-center rounded-[10px] min-w-[var(--mobile-touch-target-min)] min-h-[var(--mobile-touch-target-min)] transition-colors duration-200 active:bg-[var(--mobile-accent-muted)]"
        :aria-label="t('shell.detail.back')"
        @click="nav.back()"
      >
        <svg width="21" height="21" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
          <path d="M15 6l-6 6 6 6" />
        </svg>
      </button>
      <h1 class="shell-type-display flex-1 min-w-0 truncate">
        {{ t('shell.settings.permissions') }}
      </h1>
    </header>

    <div class="flex-1 min-h-0 overflow-y-auto pb-6 shell-content-cap">
      <!-- 待审批（需要用户动作，置顶）。审批是整单的（后端 plugin_approve：全部
           声明权限 + 内容哈希钉扎），因此这里不做逐项勾选。 -->
      <template v-if="pendingApps.length > 0">
        <ShellSection
          :title="t('shell.permissions.pending')"
          :note="t('shell.permissions.pendingNote')"
          class="shell-reveal"
        />
        <div class="px-4 pb-1 flex flex-col gap-2">
          <div
            v-for="app in pendingApps"
            :key="app.id"
            class="flex items-center gap-3 rounded-[12px] border px-3 py-3"
            :style="{
              background: 'var(--mobile-warning-muted)',
              borderColor: 'var(--mobile-warning)',
            }"
          >
            <ShellAppIcon :app="app" :size="32" />
            <div class="flex-1 min-w-0">
              <div class="shell-type-label text-[var(--mobile-text-primary)] truncate">
                {{ app.name }}
              </div>
              <div class="shell-type-caption text-[var(--mobile-text-secondary)] truncate">
                {{ t('shell.permissions.pendingBody', { count: app.permissions.length }) }}
              </div>
            </div>
            <ShellChip
              :label="t('shell.permissions.approveStart')"
              tone="accent"
              clickable
              @click="approveAndStart(app.id)"
            />
          </div>
        </div>
      </template>

      <!-- 应用权限清单：每行一个应用，摘要一行说清授予情况；完整的权限清单
           在详情页（openDetail），总览不复制明细——明细两份必然漂移 -->
      <ShellSection
        v-if="appRows.length > 0"
        :title="t('shell.permissions.appSection')"
        class="shell-reveal"
      />
      <div class="px-4">
        <ShellGroupCard v-if="appRows.length > 0">
          <button
            v-for="app in appRows"
            :key="app.id"
            type="button"
            class="flex items-center gap-3 w-full px-3 py-3 text-left transition-colors duration-200 active:bg-[var(--mobile-group-row-active)] min-h-[var(--mobile-touch-target-min)]"
            @click="nav.openDetail(app.id)"
          >
            <ShellAppIcon :app="app" :size="32" />
            <span class="flex-1 min-w-0">
              <span class="block shell-type-label text-[var(--mobile-text-primary)] truncate">
                {{ app.name }}
              </span>
              <span class="block shell-type-caption text-[var(--mobile-text-secondary)] truncate">
                {{ permissionSummary(app) }}
              </span>
            </span>
            <svg class="flex-shrink-0" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" :style="{ color: 'var(--mobile-text-secondary)' }">
              <path d="M9 6l6 6-6 6" />
            </svg>
          </button>
        </ShellGroupCard>

        <!-- 全无应用才给整体空态；全待审批时审批卡已占位，列表不重复解释 -->
        <p
          v-if="appRows.length === 0 && visibleApps.length === 0"
          class="rounded-[12px] border border-dashed border-[var(--mobile-border-hover)] px-3 py-6 text-center shell-type-caption text-[var(--mobile-text-secondary)]"
        >
          {{ t('mobile.plugin.noPermissions') }}
        </p>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
/**
 * 权限总览
 *
 * 2026-12-03 用户裁决：删除「按应用 / 按权限」双视图，总览只保留按应用的
 * 审计主视图——一行一应用，只给摘要行；完整的权限清单在应用详情（openDetail），
 * 总览不复制明细（明细两份必然漂移）。
 *
 * 权限数据全部派生自 useShellApps().apps，不新增任何权限状态。
 * 系统服务（manifest kind L1/L2）不需要用户授权：先从 apps 过滤掉，待审批
 * 分区与空态都只认 visibleApps（2026-10-23 用户裁决）。
 */
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { useToast } from '../../composables/useToast'
import { useShellApps } from '../../composables/useShellApps'
import { useShellNavigation } from '../../composables/useShellNavigation'
import type { ShellApp } from '../../types'
import { isServiceKind } from '../../utils'
import ShellAppIcon from '../ShellAppIcon.vue'
import ShellChip from '../ShellChip.vue'
import ShellGroupCard from '../ShellGroupCard.vue'
import ShellSection from '../ShellSection.vue'

const { t } = useI18n()
const toast = useToast()
const nav = useShellNavigation()
const { apps, approveApp, launch } = useShellApps()

/**
 * 需要用户授权的应用（2026-10-23 用户裁决）：系统服务（manifest kind L1/L2）
 * 不需要授权，待审批分区与应用列表都不列它们。
 */
const visibleApps = computed(() => apps.value.filter((a) => !isServiceKind(a.kind)))

/** 待审批应用：审批入口的置顶分区（批准后状态变化，卡片自然消失） */
const pendingApps = computed(() =>
  visibleApps.value.filter((a) => a.state === 'approval'),
)

/**
 * 应用权限清单
 *
 * 名称序：审计面要求顺序稳定，运行状态变化不应让整页重新排（不消费
 * sortedApps，展示排序怎么变都不影响本页）。待审批应用由上方审批卡承担
 * 展示位，列表不重复出现。
 */
const appRows = computed<ShellApp[]>(() =>
  [...visibleApps.value]
    .filter((a) => a.state !== 'approval')
    .sort((a, b) => a.name.localeCompare(b.name, 'zh-Hans-CN')),
)

/** 行尾摘要：授予/默认计数与详情页同一口径（granted/locked 双 filter） */
function permissionSummary(app: ShellApp): string {
  const granted = app.permissions.filter((p) => p.granted).length
  const locked = app.permissions.filter((p) => p.locked).length
  if (granted === 0) return t('shell.permissions.appNone')
  return locked > 0
    ? t('shell.permissions.appSummaryLocked', { granted, locked })
    : t('shell.permissions.appSummary', { granted })
}

/**
 * 批准并启动
 *
 * 批准失败（后端拒绝）时不继续启动——半途而废的「已批准」假象比直接报错更危险。
 */
async function approveAndStart(appId: string): Promise<void> {
  const approved = await approveApp(appId)
  if (!approved) {
    toast.error(t('shell.permissions.approveFailed'))
    return
  }
  const started = await launch(appId)
  if (started) nav.openApp(appId)
}
</script>