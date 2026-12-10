<template>
  <div class="flex flex-col h-full min-h-0">
    <!-- ==================== 页头（带返回：系统宫格进入的屏，不是栈底） ==================== -->
    <header class="flex items-center gap-2 px-2 pt-2 pb-1">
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
      <div class="flex-1 min-w-0">
        <h1 class="shell-type-display truncate">
          {{ t('shell.apps.title') }}
        </h1>
        <p class="shell-type-caption text-[var(--mobile-text-secondary)] truncate">
          {{ t('shell.apps.subtitle') }}
        </p>
      </div>
    </header>

    <div class="flex-1 min-h-0 overflow-y-auto pb-6 shell-content-cap">
      <!-- ==================== 统计条 ==================== -->
      <!-- 单行指标条而非三张等宽卡片：三项指标同质，拆成三栏只会拉长竖向空间并显得像模板；
           零值不再用 success 色——「0 个运行中」是中性事实，染绿会被误读为健康指示灯。
           数字只在这里出现一次：页头副标题只说范围（「本机已装」），不重复计数——
           同一屏里「N 个已安装 · N 个运行中」出现两遍会让其中一处显得多余。 -->
      <div class="px-4 pb-1">
        <div
          class="flex items-center gap-2 rounded-[12px] border border-[var(--mobile-group-border)] bg-[var(--mobile-bg-card)] px-3.5 py-3"
          :style="{ boxShadow: 'var(--mobile-card-shadow)' }"
        >
          <template v-for="(metric, index) in metrics" :key="metric.label">
            <span v-if="index > 0" class="shell-type-micro text-[var(--mobile-text-muted)]" aria-hidden="true">·</span>
            <span class="flex items-baseline gap-1.5 min-w-0">
              <b
                class="shell-type-label tabular-nums"
                :style="{ color: metric.highlight ? 'var(--mobile-success)' : 'var(--mobile-text-primary)' }"
              >
                {{ metric.value }}
              </b>
              <span class="shell-type-caption text-[var(--mobile-text-secondary)] truncate">
                {{ metric.label }}
              </span>
            </span>
          </template>
        </div>
      </div>

      <!-- ==================== 已安装应用列表（服务型 wasm 已迁往「服务管理」屏） ==================== -->
      <template v-for="group in appGroups" :key="group.id">
        <ShellSection
          v-if="group.title"
          :title="group.title"
          :data-testid="`mobile-shell-apps-group-${group.id}`"
        />
        <div class="px-4 pb-1">
          <ShellGroupCard>
            <button
              v-for="app in group.apps"
              :key="app.id"
              type="button"
              class="flex items-center gap-3 w-full px-3 py-3 text-left transition-colors duration-200 active:bg-[var(--mobile-group-row-active)] min-h-[var(--mobile-touch-target-min)]"
              @click="nav.openDetail(app.id)"
            >
              <ShellAppIcon :app="app" :size="40" />
              <span class="flex-1 min-w-0">
                <span class="flex items-center gap-1.5">
                  <b class="shell-type-label text-[var(--mobile-text-primary)] truncate">{{ app.name }}</b>
                  <ShellChip v-if="app.official" :label="t('shell.detail.official')" tone="accent" />
                  <ShellChip
                    v-if="app.state === 'running'"
                    :label="t('shell.common.running')"
                    tone="success"
                  />
                  <ShellChip
                    v-else-if="app.state === 'disabled'"
                    :label="t('shell.common.disabled')"
                    tone="neutral"
                  />
                  <ShellChip
                    v-else-if="app.state === 'error'"
                    :label="t('shell.common.error')"
                    tone="danger"
                  />
                </span>
                <span class="block shell-type-caption text-[var(--mobile-text-secondary)] truncate">
                  {{ appMeta(app) }}
                </span>
              </span>
              <svg class="flex-shrink-0" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" :style="{ color: 'var(--mobile-text-secondary)' }">
                <path d="M9 6l6 6-6 6" />
              </svg>
            </button>
          </ShellGroupCard>
        </div>
      </template>
      <div v-if="!hasApps" class="px-4 pb-1">
        <p
          class="rounded-[12px] border border-dashed border-[var(--mobile-border-hover)] px-3 py-5 text-center shell-type-caption text-[var(--mobile-text-secondary)]"
        >
          {{ t('shell.apps.empty') }}
        </p>
      </div>

      <!-- ==================== 添加应用（按数据源能力渲染） ==================== -->
      <ShellSection v-if="canInstall" :title="t('shell.apps.addTitle')" />
      <div v-if="canInstall" class="px-4 pb-2">
        <ShellGroupCard>
          <button
            type="button"
            class="flex items-center gap-3 w-full px-3 py-3 text-left transition-colors duration-200 active:bg-[var(--mobile-group-row-active)] min-h-[var(--mobile-touch-target-min)]"
            :disabled="installing"
            @click="handleInstall"
          >
            <svg class="flex-shrink-0" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" :style="{ color: 'var(--mobile-text-secondary)' }">
              <path d="M12 3v12" />
              <path d="M7 10l5 5 5-5" />
              <path d="M4 21h16" />
            </svg>
            <span class="flex-1 shell-type-label text-[var(--mobile-text-primary)]">
              {{ t('shell.apps.installLocal') }}
            </span>

          </button>
          <button
            type="button"
            class="flex items-center gap-3 w-full px-3 py-3 text-left transition-colors duration-200 active:bg-[var(--mobile-group-row-active)] min-h-[var(--mobile-touch-target-min)] border-t border-[var(--mobile-border)]"
            :disabled="installing"
            @click="openRemoteInstall"
          >
            <svg class="flex-shrink-0" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" :style="{ color: 'var(--mobile-text-secondary)' }">
              <circle cx="12" cy="12" r="9" />
              <path d="M3.6 9h16.8M3.6 15h16.8" />
              <path d="M12 3a15 15 0 010 18a15 15 0 010-18z" />
            </svg>
            <span class="flex-1 shell-type-label text-[var(--mobile-text-primary)]">
              {{ t('shell.apps.installRemote') }}
            </span>
          </button>
        </ShellGroupCard>
      </div>
    </div>

    <!-- 从 URL 安装：先下载到临时目录（出站过 egress 闸门）→ 预读 → 恢复询问 → 安装 -->
    <ConfirmDialog
      :model-value="urlPromptOpen"
      :title="t('shell.apps.installRemoteTitle')"
      :message="t('shell.apps.installRemoteHint')"
      :confirm-text="t('shell.apps.installRemoteConfirm')"
      :cancel-text="t('shell.common.cancel')"
      @update:model-value="onUrlPromptToggle"
      @confirm="handleInstallFromUrl"
    >
      <input
        v-model="installUrl"
        type="url"
        inputmode="url"
        autocapitalize="off"
        autocomplete="off"
        spellcheck="false"
        :placeholder="t('shell.apps.installRemotePlaceholder')"
        class="mt-1 w-full rounded-[10px] border border-[var(--mobile-border)] bg-[var(--mobile-input-bg)] px-3 py-2.5 shell-type-body text-[var(--mobile-text-primary)] placeholder:text-[var(--mobile-text-muted)] focus:border-[var(--mobile-accent)] focus:outline-none"
      />
      <p v-if="urlError" class="mt-2 shell-type-caption text-[var(--mobile-error)]">
        {{ urlError }}
      </p>
    </ConfirmDialog>

    <!-- 安装中：阻断式 loading 弹窗（恢复询问期间让位，避免两层弹窗叠压） -->
    <LoadingDialog :visible="installLoadingVisible" :message="t('shell.apps.installing')" />

    <!-- 旧数据恢复询问（fresh install 且同 id 留有 keep-data 旧数据）：与卸载的
         「保留应用数据」口径对称——默认不恢复（勾选才带走私有库 + KV），取消即不装。 -->
    <ConfirmDialog
      :model-value="restorePrompt !== null"
      :title="t('shell.apps.installRestoreTitle')"
      :message="t('shell.apps.installRestoreBody')"
      :confirm-text="t('shell.apps.installRestoreConfirm')"
      :cancel-text="t('shell.common.cancel')"
      @update:model-value="handleRestoreDismiss"
      @confirm="answerRestore(restoreData)"
    >
      <label
        class="mt-3 flex items-center gap-2.5 rounded-[10px] bg-[var(--mobile-input-bg)] px-3 py-2.5 shell-type-label text-[var(--mobile-text-primary)]"
      >
        <input v-model="restoreData" type="checkbox" class="accent-[var(--mobile-accent)]" />
        <span>{{ t('shell.apps.installRestoreKeep') }}</span>
      </label>
      <p v-if="!restoreData" class="mt-2 shell-type-caption text-[var(--mobile-error)]">
        {{ t('shell.apps.installRestoreDiscardHint') }}
      </p>
    </ConfirmDialog>
  </div>
</template>

<script setup lang="ts">
/**
 * WASM 应用管理
 *
 * 列表只展示平台掌握的事实（版本 / 权限项数 / 数据占用），不猜测应用内部状态。
 * 「添加应用」按数据源能力渲染：没有安装能力的形态不会出现点了没反应的按钮。
 */
import { computed, onUnmounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useToast } from '../../composables/useToast'
import { logger } from '@/utils/frontendLogger'
import { showUserError } from '@/utils/userError'
import { useShellApps } from '../../composables/useShellApps'
import { useShellNavigation } from '../../composables/useShellNavigation'
import { pluginDownloadPackage, pluginInstallFromFile } from '../../../plugin/commands'
import type { ShellApp } from '../../types'
import { formatBytes, isServiceKind } from '../../utils'
import ShellAppIcon from '../ShellAppIcon.vue'
import ShellChip from '../ShellChip.vue'
import ShellGroupCard from '../ShellGroupCard.vue'
import ShellSection from '../ShellSection.vue'
import ConfirmDialog from '../ui/ConfirmDialog.vue'
import LoadingDialog from '../ui/LoadingDialog.vue'

const { t } = useI18n()
const toast = useToast()
const nav = useShellNavigation()
const { sortedApps, supportsInstall, installFromLocalPackage, refresh } = useShellApps()

/**
 * 业务应用清单（唯一判据 = manifest kind，不硬编码 id）：服务型 wasm 已全部迁往
 * 「服务管理」屏，这里按 sortedApps 原序只投影非服务应用；标题恒空 = 不再渲染
 * 分组标题（保留分组壳以维持本页既有卡片结构，最小 diff）。
 */
const appGroups = computed(() => [
  { id: 'apps', title: '', apps: sortedApps.value.filter((app) => !isServiceKind(app.kind)) },
])
const hasApps = computed(() => appGroups.value.some((group) => group.apps.length > 0))

const installing = ref(false)

/**
 * 安装能力是「是否有数据源支持」的派生值，做成 computed 而不是在模板里
 * 直接放函数引用——放函数引用的 v-if 恒为真（函数本身永远存在）。
 */
const canInstall = computed(() => supportsInstall())

/** 指标只数本页列出的业务应用：服务已迁往服务管理页，不能把它们的数量算进「已安装」 */
const businessApps = computed(() => appGroups.value[0].apps)
const appStats = computed(() => ({
  installed: businessApps.value.length,
  running: businessApps.value.filter((app) => app.state === 'running').length,
}))

/** 总占用：任一应用未统计时显示「—」，不把缺失值当 0 累加成假数字（同样只数业务应用） */
const totalSizeLabel = computed(() => {
  const measured = businessApps.value.every((app) => typeof app.sizeBytes === 'number')
  return measured
    ? formatBytes(businessApps.value.reduce((sum, app) => sum + (app.sizeBytes ?? 0), 0))
    : t('shell.common.na')
})

/** 指标条数据项（单行展示，与顶部副标题不再重复计数——副标题只说“本机共几个”） */
const metrics = computed(() => [
  { value: String(appStats.value.installed), label: t('shell.apps.statInstalled'), highlight: false },
  {
    value: String(appStats.value.running),
    label: t('shell.apps.statRunning'),
    highlight: appStats.value.running > 0,
  },
  { value: totalSizeLabel.value, label: t('shell.apps.statSize'), highlight: false },
])

/** 列表副标题：版本 · 权限项数 · 数据占用 */
function appMeta(app: ShellApp): string {
  const parts = [app.version ? `v${app.version}` : '']
  parts.push(t('shell.apps.permissionCount', { count: app.permissions.length }))
  parts.push(formatBytes(app.sizeBytes))
  return parts.filter(Boolean).join(' · ')
}

/**
 * 「旧数据是否恢复」询问（数据源在落盘前回调；壳层负责 UI）
 *
 * 返回 true = 恢复并安装 / false = 丢弃旧数据后安装 / null = 取消安装。
 */
const restorePrompt = ref<{ pluginId: string } | null>(null)
/** 恢复勾选（默认关 = 不恢复；与卸载的「保留应用数据」默认口径相反相成） */
const restoreData = ref(false)
let resolveRestore: ((value: boolean | null) => void) | null = null

/**
 * 安装弹窗延迟显示：加载反馈应与预期等待匹配，极快的本地包安装不闪一下弹窗；
 * 选包阶段由原生选择器给出反馈，恢复询问期间弹窗让位（避免两层弹窗叠压）。
 */
const INSTALL_LOADING_DELAY_MS = 180
const installLoadingVisible = ref(false)
let installLoadingTimer: ReturnType<typeof setTimeout> | null = null

function hideInstallLoading(): void {
  if (installLoadingTimer !== null) {
    clearTimeout(installLoadingTimer)
    installLoadingTimer = null
  }
  installLoadingVisible.value = false
}

function revealInstallLoading(): void {
  hideInstallLoading()
  installLoadingTimer = setTimeout(() => {
    installLoadingTimer = null
    if (installing.value && restorePrompt.value === null) installLoadingVisible.value = true
  }, INSTALL_LOADING_DELAY_MS)
}

function decideRestore(info: { pluginId: string }): Promise<boolean | null> {
  hideInstallLoading()
  restorePrompt.value = info
  restoreData.value = false
  return new Promise((resolve) => {
    resolveRestore = resolve
  })
}

function answerRestore(restore: boolean | null): void {
  restorePrompt.value = null
  const resolve = resolveRestore
  resolveRestore = null
  resolve?.(restore)
  // 用户选择继续安装（恢复或丢弃旧数据）后，重新给弹窗计时；取消则等安装协程收口。
  if (restore !== null && installing.value) revealInstallLoading()
}

/** 关闭（取消 / 点遮罩）= 取消安装：不把「关掉弹窗」解释成「不恢复并继续」 */
function handleRestoreDismiss(open: boolean): void {
  if (!open) answerRestore(null)
}

// 翻屏（系统返回 / 路由切走）时弹窗随之消失：必须把挂起的询问判成取消，
// 否则安装协程永远 await 一个再也不会 resolve 的 Promise。
onUnmounted(() => {
  answerRestore(null)
  hideInstallLoading()
})

async function handleInstall(): Promise<void> {
  installing.value = true
  revealInstallLoading()
  try {
    const installedId = await installFromLocalPackage(decideRestore)
    // 取消选包不是失败，不弹错误
    if (installedId !== null) {
      toast.success(t('shell.apps.installSuccess'))
      await refresh()
    }
  } catch (e) {
    // 安装失败统一由错误消费层弹友好文案（ADR 0030：技术详情只进日志），
    // 不再把后端错误原文拼进 toast。
    logger.error('[Shell] install action failed', e)
    showUserError(e)
  } finally {
    installing.value = false
    hideInstallLoading()
  }
}

// ==================== 从 URL 安装 ====================

const urlPromptOpen = ref(false)
const installUrl = ref('')
const urlError = ref('')

function openRemoteInstall(): void {
  urlError.value = ''
  installUrl.value = ''
  urlPromptOpen.value = true
}

function onUrlPromptToggle(open: boolean): void {
  urlPromptOpen.value = open
  if (!open) urlError.value = ''
}

/** 只认 http/https（明显写错在此拦下）；实际出站仍过宿主 egress 闸门 */
function validRemoteUrl(raw: string): boolean {
  try {
    const parsed = new URL(raw)
    return parsed.protocol === 'http:' || parsed.protocol === 'https:'
  } catch (e) {
    logger.warn('[Shell] invalid remote install URL', e)
    return false
  }
}

/**
 * 远程安装两相链：下载到临时目录（出站过 egress）→ 预读 → 旧数据恢复询问 → 安装。
 *
 * 下载产物 `peek.path` 才是安装入口（远程包不经过系统选择器，不存在 content URI
 * 中转问题）；恢复口径与本地安装完全一致（fresh install 且留有旧数据才询问）。
 */
async function handleInstallFromUrl(): Promise<void> {
  const url = installUrl.value.trim()
  if (!url || !validRemoteUrl(url)) {
    urlError.value = t('shell.apps.installRemoteInvalid')
    return
  }
  urlPromptOpen.value = false
  installing.value = true
  revealInstallLoading()
  try {
    const peek = await pluginDownloadPackage(url)
    let restore = false
    if (!peek.installed && peek.hasRetainedData) {
      const decision = await decideRestore({ pluginId: peek.pluginId })
      if (decision === null) return
      restore = decision === true
    }
    await pluginInstallFromFile(peek.path, false, restore)
    installUrl.value = ''
    toast.success(t('shell.apps.installSuccess'))
    await refresh()
  } catch (e) {
    logger.error('[Shell] remote install failed', e)
    showUserError(e)
  } finally {
    installing.value = false
    hideInstallLoading()
  }
}
</script>
