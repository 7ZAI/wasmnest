<template>
  <div class="flex flex-col h-full min-h-0">
    <!-- ==================== 返回行 ==================== -->
    <div class="flex items-center gap-2 px-2 pt-2 pb-1">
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
      <span class="shell-type-title text-[var(--mobile-text-primary)]">
        {{ t('shell.detail.title') }}
      </span>
    </div>

    <div v-if="app" class="flex-1 min-h-0 overflow-y-auto pb-6 shell-content-cap">
      <!-- ==================== Hero ==================== -->
      <div class="flex items-center gap-3.5 px-4 pt-2 pb-4">
        <ShellAppIcon :app="app" :size="60" />
        <div class="flex-1 min-w-0">
          <div class="flex items-center gap-2">
            <b class="shell-type-title text-[var(--mobile-text-primary)] truncate">{{ app.name }}</b>
            <ShellChip v-if="app.official" :label="t('shell.detail.official')" tone="accent" />
          </div>
          <div class="mt-0.5 shell-type-caption text-[var(--mobile-text-secondary)] truncate">
            {{ app.version ? t('shell.detail.version', { version: app.version }) : '' }}
            <span v-if="app.author"> · {{ app.author }}</span>
          </div>
          <div class="mt-1 flex items-center gap-1.5 shell-type-caption">
            <span class="w-1.5 h-1.5 rounded-full flex-shrink-0" :style="{ background: stateDot }" aria-hidden="true" />
            <span :style="{ color: 'var(--mobile-text-secondary)' }">{{ stateLabel }}</span>
            <span v-if="app.error" class="truncate" :style="{ color: 'var(--mobile-error)' }"> · {{ app.error }}</span>
          </div>
        </div>
      </div>

      <!-- ==================== 待审批（需要用户动作：整单批准 + 哈希钉扎） ==================== -->
      <div v-if="app.state === 'approval'" class="px-4 pb-1">
        <div
          class="rounded-[12px] border px-3 py-3"
          :style="{
            background: 'var(--mobile-warning-muted)',
            borderColor: 'color-mix(in srgb, var(--mobile-warning) 35%, transparent)',
          }"
        >
          <p class="shell-type-body text-[var(--mobile-text-primary)]">
            {{ t('shell.detail.approvalDesc', { count: app.permissions.length }) }}
          </p>
          <button
            type="button"
            class="mt-2.5 w-full rounded-[10px] px-4 py-2.5 shell-type-label transition-opacity duration-200 active:opacity-80 min-h-[var(--mobile-touch-target-min)]"
            :style="{ background: 'var(--mobile-accent)', color: 'var(--mobile-text-on-accent)' }"
            @click="handleApprove"
          >
            {{ t('shell.detail.approveStart') }}
          </button>
        </div>
      </div>

      <!-- ==================== 运行状态 ==================== -->
      <!-- 应用自持连接，平台不知道它的连接对端；这里只投影平台确实掌握的事实：运行态 -->
      <ShellSection :title="t('shell.detail.state')" />
      <div class="px-4 pb-1">
        <ShellGroupCard>
          <div class="flex items-center gap-3 px-3 py-3">
            <span class="w-1.5 h-1.5 rounded-full flex-shrink-0" :style="{ background: stateDot }" aria-hidden="true" />
            <div class="flex-1 min-w-0">
              <div class="shell-type-label text-[var(--mobile-text-primary)]">
                {{ app.name }}
              </div>
            </div>
            <ShellChip :label="stateLabel" :tone="stateTone" />
          </div>
        </ShellGroupCard>
      </div>

      <!-- ==================== 自启（系统服务默认开，用户可关） ==================== -->
      <template v-if="canAutostart">
        <ShellSection :title="t('shell.apps.autostart')" />
        <div class="px-4 pb-1">
          <ShellGroupCard>
            <div class="flex items-center gap-3 px-3 py-3 min-h-[var(--mobile-touch-target-min)]">
              <div class="flex-1 min-w-0">
                <div class="shell-type-label text-[var(--mobile-text-primary)]">
                  {{ t('shell.apps.autostart') }}
                </div>
              </div>
              <Toggle
                :model-value="autostart"
                :disabled="autostartBusy"
                @update:model-value="handleAutostart"
              />
            </div>
          </ShellGroupCard>
        </div>
      </template>

      <!-- ==================== 版本更新 ====================
           仅声明 manifest `update` 的业务应用出现；检查走宿主统一实现，
           更新动作在本页执行（需先停用；升级会替换目录并要求重新审批）。 -->
      <template v-if="isUpdatable">
        <ShellSection :title="t('shell.apps.update.title')" />
        <div class="px-4 pb-1">
          <ShellGroupCard>
            <div class="px-3 py-3 flex flex-col gap-2">
              <div class="flex items-center gap-3">
                <span class="flex-1 shell-type-label text-[var(--mobile-text-primary)] tabular-nums">
                  v{{ app?.version }}
                </span>
                <button
                  type="button"
                  class="rounded-[8px] border border-[var(--mobile-border)] px-3 py-1.5 shell-type-micro text-[var(--mobile-accent)] transition-opacity duration-200 active:opacity-70 disabled:opacity-40"
                  :disabled="updateBusy"
                  data-testid="mobile-app-update-check"
                  @click="onCheckUpdate"
                >
                  {{ updateBusy ? t('shell.apps.update.checking') : t('shell.apps.update.check') }}
                </button>
              </div>
              <p
                v-if="updateStatusText"
                class="shell-type-caption"
                :style="{ color: updateIsBad ? 'var(--mobile-error)' : 'var(--mobile-text-secondary)' }"
                data-testid="mobile-app-update-status"
              >
                {{ updateStatusText }}
              </p>
              <p
                v-if="updateReasonText"
                class="shell-type-caption"
                :style="{ color: 'var(--mobile-error)' }"
              >
                {{ updateReasonText }}
              </p>
              <button
                v-if="updateState?.status === 'available'"
                type="button"
                class="w-full rounded-[10px] px-4 py-2.5 shell-type-label transition-opacity duration-200 active:opacity-80 min-h-[var(--mobile-touch-target-min)] disabled:opacity-40 disabled:cursor-not-allowed"
                :style="{ background: 'var(--mobile-accent)', color: 'var(--mobile-text-on-accent)' }"
                :disabled="app?.state === 'running'"
                :title="t('shell.apps.update.stopFirst')"
                data-testid="mobile-app-update-apply"
                @click="onApplyUpdate"
              >
                {{ t('shell.apps.update.apply', { version: updateState?.latestVersion }) }}
              </button>
            </div>
          </ShellGroupCard>
        </div>
      </template>

      <!-- ==================== 权限 ====================
           双端同一口径（2026-11-04 与桌面端对齐）：权限随应用包声明，由宿主
           整单裁决（审批 / 加载），详情页只做只读呈现，不提供逐项开关。
           2026-12-03 用户裁决：详情逐条展示申请过的权限，并给出用途描述
           （与桌面端审批弹窗同口径）；系统服务（L1/L2）同样只读。 -->
      <ShellSection :title="t('shell.detail.permissions')" />
      <div class="px-4 pb-1">
        <ShellGroupCard v-if="permissionGroups.length > 0">
          <template v-for="group in permissionGroups" :key="group.id">
            <div class="px-3 pt-2.5 pb-1 shell-type-micro text-[var(--mobile-text-muted)]">
              {{ t(group.titleKey) }}
            </div>
            <div
              v-for="grant in group.items"
              :key="grant.key"
              class="flex items-center gap-3 px-3 py-2.5 min-h-[var(--mobile-touch-target-min)]"
            >
              <div class="flex-1 min-w-0">
                <div class="shell-type-label text-[var(--mobile-text-primary)]">
                  {{ permissionTitle(grant.key) }}
                  <code class="ml-1.5 shell-type-micro text-[var(--mobile-text-secondary)]">{{ grant.key }}</code>
                </div>
                <div
                  v-if="permissionDesc(grant.key)"
                  class="shell-type-caption text-[var(--mobile-text-secondary)]"
                >
                  {{ permissionDesc(grant.key) }}
                </div>
                <div v-if="grant.scope" class="shell-type-caption text-[var(--mobile-text-secondary)]">
                  {{ grant.scope }}
                </div>
              </div>
              <!-- 锁定项：只标徽标——隐藏会让用户误以为应用没有该能力 -->
              <ShellChip v-if="grant.locked" :label="t('shell.detail.permissionLocked')" tone="neutral" />
            </div>
          </template>
        </ShellGroupCard>
        <p
          v-else
          class="rounded-[12px] border border-dashed border-[var(--mobile-border-hover)] px-3 py-4 text-center shell-type-caption text-[var(--mobile-text-secondary)]"
        >
          {{ t('mobile.plugin.noPermissions') }}
        </p>
        <!-- 审批失败等动作错误：放在权限区下方沿用既有提示位，不伪造成功态 -->
        <p v-if="actionError" class="mt-2 px-1 shell-type-caption" :style="{ color: 'var(--mobile-error)' }">
          {{ actionError }}
        </p>
      </div>

      <!-- ==================== 存储 ==================== -->
      <ShellSection :title="t('shell.detail.storage')" />
      <div class="px-4 pb-1">
        <ShellGroupCard>
          <div class="flex items-center px-3 py-3 min-h-[var(--mobile-touch-target-min)]">
            <span class="flex-1 shell-type-label text-[var(--mobile-text-primary)]">
              {{ t('shell.detail.appData') }}
            </span>
            <span class="shell-type-caption text-[var(--mobile-text-secondary)]">{{ formatBytes(app.sizeBytes) }}</span>
          </div>
          <!-- 缓存行已删：后端没有缓存统计源，永远显示「—」的行属于空白项 -->
        </ShellGroupCard>
      </div>

      <!-- ==================== 操作 ==================== -->
      <!-- 停用 / 停止与卸载都是危险动作：红字红描边（不用淡粉底，淡粉底在浅色主题下
           看起来像 disabled 按钮，反而弱化了危险性）；没有可停止对象时按钮回中性灰 -->
      <div class="px-4 pt-3 flex flex-col gap-2.5">
        <button
          v-if="canReload"
          type="button"
          class="w-full rounded-[10px] border border-[var(--mobile-border)] px-4 py-3 shell-type-label text-[var(--mobile-text-primary)] transition-colors duration-200 active:bg-[var(--mobile-group-row-active)] min-h-[var(--mobile-touch-target-min)] disabled:opacity-40 disabled:cursor-not-allowed"
          :disabled="reloadBusy"
          @click="handleReload"
        >
          {{ reloadBusy ? t('shell.detail.reloading') : t('shell.detail.reload') }}
        </button>
        <button
          type="button"
          class="w-full rounded-[10px] border border-[var(--mobile-error)] px-4 py-3 shell-type-label text-[var(--mobile-error)] transition-colors duration-200 active:bg-[var(--mobile-error-muted)] min-h-[var(--mobile-touch-target-min)] disabled:opacity-40 disabled:cursor-not-allowed disabled:border-[var(--mobile-border)] disabled:text-[var(--mobile-text-disabled)] disabled:active:bg-transparent"
          :disabled="!canStop"
          @click="handleStop"
        >
          <!-- 停止动作按装配角色分词语：系统服务说「停止服务」（2026-10-23 用户裁决）。
               系统服务停止前弹确认（下方 ConfirmDialog）：服务是常驻能力，误停影响面广；
               业务应用停用保持即时生效。 -->
          {{ isService ? t('shell.detail.stopService') : t('shell.detail.disable') }}
        </button>
        <button
          v-if="canRemove"
          type="button"
          class="w-full rounded-[10px] border px-4 py-3 shell-type-label transition-colors duration-200 active:opacity-80 min-h-[var(--mobile-touch-target-min)]"
          :style="{
            borderColor: 'var(--mobile-error)',
            color: 'var(--mobile-error)',
            background: 'transparent',
          }"
          @click="confirmRemove = true; keepData = false"
        >
          {{ t('shell.detail.uninstall') }}
        </button>
      </div>
    </div>

    <!-- 应用已卸载/不存在：给出原因与出口，不留白屏 -->
    <div v-else class="flex-1 flex items-center justify-center px-8 text-center">
      <p class="shell-type-body text-[var(--mobile-text-secondary)]">
        {{ t('shell.run.notFound') }}
      </p>
    </div>

    <!-- 危险操作二次确认：复用平台通用 ConfirmDialog，不用原生对话框
         （原生 confirm 是系统弹窗，视觉与平台不一致，且不可本地化按钮）。
         放在 `v-if="app"` / `v-else` 配对之外，避免打断两者的相邻关系。 -->
    <ConfirmDialog
      :model-value="confirmRemove"
      variant="danger"
      :title="t('shell.detail.uninstall')"
      :message="app ? t('shell.apps.uninstallConfirm', { name: app.name }) : ''"
      :confirm-text="t('shell.detail.uninstall')"
      :cancel-text="t('shell.common.cancel')"
      @update:model-value="confirmRemove = $event"
      @confirm="handleRemove"
    >
      <label
        class="mt-3 flex items-center gap-2.5 rounded-[10px] bg-[var(--mobile-input-bg)] px-3 py-2.5 shell-type-label text-[var(--mobile-text-primary)]"
      >
        <input v-model="keepData" type="checkbox" class="accent-[var(--mobile-accent)]" />
        <span>{{ t('shell.detail.keepData') }}</span>
      </label>
      <p v-if="!keepData" class="mt-2 shell-type-caption text-[var(--mobile-error)]">
        {{ t('shell.detail.deleteDataHint') }}
      </p>
    </ConfirmDialog>
    <!-- 系统服务停止确认（服务是常驻能力，误停影响面广；业务应用停用不弹） -->
    <ConfirmDialog
      :model-value="confirmStop"
      variant="warning"
      :title="t('shell.detail.stopService')"
      :message="app ? t('shell.detail.stopServiceConfirm', { name: app.name }) : ''"
      :confirm-text="t('shell.detail.stopService')"
      :cancel-text="t('shell.common.cancel')"
      @update:model-value="confirmStop = $event"
      @confirm="handleStopConfirm"
    />
  </div>
</template>

<script setup lang="ts">
/**
 * 应用详情与权限
 *
 * 权限清单只读（2026-11-04 与桌面端对齐）：裁决在 Rust 端——用户安装应用
 * 整单审批 + 内容哈希钉扎，生效权限 = 批准 ∩ manifest 声明；内置应用随包受信。
 * 详情页不提供逐项开关，只呈现声明事实（词 / 用途描述 / locked / scope）。
 * 2026-12-03 用户裁决：权限用途描述恢复渲染，与桌面端审批展示同口径。
 * 分区说明 / 只读提示等次级文字仍按 docs/frontend.md §4.4「布局自解释」不渲染。
 * 授权记录没有后端读模型，不留占位区。
 */
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import ConfirmDialog from '../ui/ConfirmDialog.vue'
import Toggle from '../ui/Toggle.vue'
import { useToast } from '../../composables/useToast'
import { useAppUpdates, type AppUpdateState } from '../../composables/useAppUpdates'
import { useShellApps } from '../../composables/useShellApps'
import { useShellNavigation } from '../../composables/useShellNavigation'
import { reloadWasmPlugin } from '../../../plugin/commands'
import { showUserError } from '@/utils/userError'
import { groupPermissions, permissionDescKey, permissionTitleKey } from '../../permissions'
import { formatBytes, isServiceKind } from '../../utils'
import ShellAppIcon from '../ShellAppIcon.vue'
import ShellChip from '../ShellChip.vue'
import ShellGroupCard from '../ShellGroupCard.vue'
import ShellSection from '../ShellSection.vue'

const { t } = useI18n()
const toast = useToast()
const nav = useShellNavigation()
const {
  getApp,
  supportsRemove,
  removeApp,
  supportsAutostart,
  isAutostart,
  setAutostart,
  stop,
  approveApp,
  launch,
  refresh,
} = useShellApps()

/** 应用 id 来自导航参数（壳内导航不落 URL） */
const appId = computed(() => nav.params.value.appId ?? '')
const app = computed(() => getApp(appId.value))

const isService = computed(() => isServiceKind(app.value?.kind))
const canRemove = computed(
  () => !isService.value && (appId.value ? supportsRemove(appId.value) : false),
)
const canAutostart = computed(
  () => (appId.value ? supportsAutostart(appId.value) : false),
)
/**
 * 停止只在应用可能持有运行时实例时可用：未启动 / 已停用 / 待审批没有可停止的对象，
 * 按钮置灰而不是让用户点了没反应。error 保留可点——启动失败后仍可能需要清掉残留实例，
 * 停止失败后的重试也走这里。
 */
const canStop = computed(
  () => app.value?.state === 'running' || app.value?.state === 'error',
)
/** 重新加载只对运行中应用开放（停止 / 待审批态没有可重建的运行实例） */
const canReload = computed(() => app.value?.state === 'running')
const reloadBusy = ref(false)
const autostart = ref(false)
const autostartBusy = ref(false)

// ==================== 版本更新 ====================

const updates = useAppUpdates()
const isUpdatable = computed(() => Boolean(app.value?.update) && !isService.value)
const updateState = computed<AppUpdateState | undefined>(() =>
  app.value ? updates.states.value[app.value.id] : undefined,
)
const updateBusy = computed(
  () => updateState.value?.status === 'checking' || updateState.value?.status === 'updating',
)
const updateIsBad = computed(
  () => updateState.value?.status === 'error' || updateState.value?.status === 'incompatible',
)
const updateStatusText = computed(() => {
  const st = updateState.value
  if (!st) return ''
  switch (st.status) {
    case 'checking':
      return t('shell.apps.update.checking')
    case 'up-to-date':
      return t('shell.apps.update.upToDate', { version: st.currentVersion ?? '' })
    case 'available':
      return t('shell.apps.update.available', { version: st.latestVersion ?? '' })
    case 'incompatible':
      return t('shell.apps.update.incompatible', { version: st.latestVersion ?? '' })
    case 'updating':
      return t('shell.apps.update.updating')
    case 'error':
      return t('shell.apps.update.failed')
    default:
      return ''
  }
})
const updateReasonText = computed(() => {
  const reason = updateState.value?.reason
  if (!reason) return ''
  return t(reason.key, reason.params ?? {})
})
async function onCheckUpdate(): Promise<void> {
  if (app.value) await updates.check(app.value.id)
}
async function onApplyUpdate(): Promise<void> {
  if (!app.value) return
  const ok = await updates.applyUpdate(app.value.id)
  if (ok) await refresh()
}

/** 权限按能力域分组；未归类的新权限进「其他」组，保证不会因未归类而消失 */
const permissionGroups = computed(() =>
  groupPermissions(app.value?.permissions ?? [], 'shell.permission.group.other'),
)

/** 权限标题：复用既有本地化文案，未知权限回退原始权限词（不显示为空白） */
function permissionTitle(key: string): string {
  const i18nKey = permissionTitleKey(key)
  return i18nKey ? t(i18nKey) : key
}

/** 权限用途描述：未知权限返回空串，模板按空串隐藏描述行 */
function permissionDesc(key: string): string {
  const i18nKey = permissionDescKey(key)
  return i18nKey ? t(i18nKey) : ''
}

const stateLabel = computed(() => {
  switch (app.value?.state) {
    case 'running':
      return t('shell.common.running')
    case 'approval':
      return t('shell.common.approval')
    case 'disabled':
      return t('shell.common.disabled')
    case 'error':
      return t('shell.common.error')
    default:
      return t('shell.common.stopped')
  }
})

const stateTone = computed<'success' | 'warn' | 'danger' | 'neutral'>(() => {
  switch (app.value?.state) {
    case 'running':
      return 'success'
    case 'approval':
      return 'warn'
    case 'disabled':
      return 'warn'
    case 'error':
      return 'danger'
    default:
      return 'neutral'
  }
})

const stateDot = computed(() => {
  switch (app.value?.state) {
    case 'running':
      return 'var(--mobile-success)'
    case 'approval':
      return 'var(--mobile-warning)'
    case 'error':
      return 'var(--mobile-error)'
    default:
      return 'var(--mobile-text-disabled)'
  }
})

const actionError = ref<string | null>(null)
/** 卸载二次确认（复用平台 ConfirmDialog，见模板） */
const confirmRemove = ref(false)
/** 卸载时保留应用数据（缺省删除；勾选 = 保留私有库 + 存储） */
const keepData = ref(false)
/** 系统服务停止二次确认（复用平台 ConfirmDialog，见模板） */
const confirmStop = ref(false)
// 切换应用时清掉上一条的失败提示，避免张冠李戴；顺带读取自启偏好
watch(
  appId,
  async () => {
    actionError.value = null
    autostart.value = appId.value ? await isAutostart(appId.value) : false
  },
  { immediate: true },
)

async function handleAutostart(next: boolean): Promise<void> {
  if (!appId.value || autostartBusy.value) return
  autostartBusy.value = true
  try {
    const ok = await setAutostart(appId.value, next)
    if (ok) autostart.value = next
  } finally {
    autostartBusy.value = false
  }
}

async function handleStop(): Promise<void> {
  if (!appId.value) return
  // 系统服务是常驻能力：停止前先弹确认；业务应用停用保持即时生效
  if (isService.value) {
    confirmStop.value = true
    return
  }
  await stop(appId.value)
}

/** 服务停止确认后执行（confirmStop 弹窗的确认动作） */
async function handleStopConfirm(): Promise<void> {
  confirmStop.value = false
  if (!appId.value) return
  await stop(appId.value)
}

/**
 * 重新加载运行中的应用：前端运行面与后端实例一起重建。
 *
 * 顺序固定：`stop`（前端拆解 + 后端停用）→ `reload_wasm_plugin`（后端扫描 +
 * 激活）→ `launch`（前端模块加载与扩展点重注册）。只调后端命令会让前端
 * 继续持有旧实例，运行面不会更新。
 */
async function handleReload(): Promise<void> {
  if (!app.value || reloadBusy.value) return
  const id = app.value.id
  reloadBusy.value = true
  actionError.value = null
  try {
    await stop(id)
    await reloadWasmPlugin(id)
    const started = await launch(id)
    await refresh()
    if (started) toast.success(t('shell.detail.reloadSuccess'))
    else toast.error(t('shell.detail.reloadFailed'))
  } catch (e) {
    showUserError(e)
    toast.error(t('shell.detail.reloadFailed'))
  } finally {
    reloadBusy.value = false
  }
}

/**
 * 批准并启动
 *
 * 审批是整单的（后端 plugin_approve：全部声明权限 + 内容哈希钉扎）；批准失败时
 * 不继续启动——半途而废的「已批准」假象比直接报错更危险（权限是安全面）。
 */
async function handleApprove(): Promise<void> {
  if (!app.value) return
  const approved = await approveApp(app.value.id)
  if (!approved) {
    actionError.value = t('shell.permissions.approveFailed')
    return
  }
  const started = await launch(app.value.id)
  if (started) nav.openApp(app.value.id)
}

async function handleRemove(): Promise<void> {
  confirmRemove.value = false
  // 卸载成功后 removeApp 会清空注册表并刷新，app 计算属性随之变 undefined；
  // 后续提示必须用动作前快照，否则成功路径反而抛 "reading 'name'"。
  const target = app.value
  if (!target) return
  const ok = await removeApp(target.id, keepData.value)
  if (ok) {
    toast.success(t('shell.apps.uninstallSuccess', { name: target.name }))
    nav.back()
  } else {
    toast.error(t('shell.apps.uninstallFailed', { error: t('shell.run.notFound') }))
  }
}
</script>
