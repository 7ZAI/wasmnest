<template>
  <Teleport to="body">
    <Transition name="shell-dlg">
      <div
        v-if="dialog"
        class="fixed inset-0 z-[var(--z-dialog)] flex items-center justify-center p-4"
        @click.self="close"
      >
        <!-- Backdrop：纯色压暗，不做 backdrop-filter（决策面不变量 ADR 0059；
             全屏模糊层在 WebKitGTK 下会整页重采样，弹窗出现时闪一下） -->
        <div class="absolute inset-0 bg-black/55" aria-hidden="true"></div>
        <div
          class="relative w-full max-w-md bg-[var(--bg-card)] border border-[var(--border-strong)] rounded-[var(--radius-sheet)] shadow-[var(--shadow-card-hover)] overflow-hidden flex flex-col max-h-[85vh] shell-dlg-in"
          role="dialog"
          aria-modal="true"
          :aria-label="dlgTitle"
        >
          <!-- ==================== 退出确认（窗口关闭走退出确认弹窗） ==================== -->
          <template v-if="dialog === 'exit'">
            <div class="dlg-h danger">
              <span class="dlg-ic"><ShellIcon name="exit" :size="15" /></span>
              <span class="t">{{ t('shell.dialog.exit.title') }}</span>
              <button
                class="dlg-x"
                :disabled="quitting"
                :aria-label="t('shell.dialog.close')"
                @click="close"
              >
                <ShellIcon name="x" :size="13" />
              </button>
            </div>
            <div class="dlg-b">
              <p class="note">{{ t('shell.dialog.exit.desc') }}</p>
              <div v-for="running in runningApps" :key="running.id" class="shell-rec">
                <span class="tg">{{ running.name }}</span>
                <span class="shell-chip warn">{{ t('shell.state.running') }}</span>
              </div>
              <template v-if="quitting">
                <p class="note" data-testid="exit-quitting">
                  {{ t('shell.dialog.exit.quitting') }}
                </p>
                <p class="note">{{ t('shell.dialog.exit.quittingHint') }}</p>
              </template>
              <p v-else-if="!runningApps.length" class="note">
                {{ t('shell.dialog.exit.none') }}
              </p>
            </div>
            <div class="dlg-f">
              <button class="shell-btn ghost" :disabled="quitting" @click="close">
                {{ t('shell.dialog.cancel') }}
              </button>
              <button class="shell-btn danger-fill" :disabled="quitting" @click="confirmExit">
                <ShellIcon name="exit" :size="13" />
                {{
                  quitting ? t('shell.dialog.exit.quittingButton') : t('shell.dialog.exit.confirm')
                }}
              </button>
            </div>
          </template>

          <!-- ==================== 关闭方式（无应用运行时：直接关闭 / 后台运行） ==================== -->
          <template v-else-if="dialog === 'close-choice'">
            <div class="dlg-h">
              <span class="dlg-ic"><ShellIcon name="exit" :size="15" /></span>
              <span class="t">{{ t('shell.dialog.closeChoice.title') }}</span>
              <button
                class="dlg-x"
                :disabled="closeChoiceBusy"
                :aria-label="t('shell.dialog.close')"
                @click="close"
              >
                <ShellIcon name="x" :size="13" />
              </button>
            </div>
            <div class="dlg-b">
              <p class="note">{{ t('shell.dialog.closeChoice.desc') }}</p>
              <label class="remember-choice">
                <input v-model="closeChoiceRemember" type="checkbox" :disabled="closeChoiceBusy" />
                <span>{{ t('shell.dialog.closeChoice.remember') }}</span>
              </label>
            </div>
            <div class="dlg-f">
              <button class="shell-btn ghost" :disabled="closeChoiceBusy" @click="close">
                {{ t('shell.dialog.cancel') }}
              </button>
              <button class="shell-btn ghost" :disabled="closeChoiceBusy" @click="chooseBackground">
                <ShellIcon name="minus" :size="13" /> {{ t('shell.dialog.closeChoice.tray') }}
              </button>
              <button
                class="shell-btn danger-fill"
                :disabled="closeChoiceBusy"
                @click="chooseDirectClose"
              >
                <ShellIcon name="exit" :size="13" /> {{ t('shell.dialog.closeChoice.quit') }}
              </button>
            </div>
          </template>

          <!-- ==================== 审批（D5：preauthorize → activate → NeedsApproval → 批准后激活） ==================== -->
          <template v-else-if="dialog === 'approval'">
            <div class="dlg-h">
              <span class="dlg-ic"><ShellIcon name="shield" :size="15" /></span>
              <span class="t">{{
                t('shell.dialog.approval.title', { name: app?.name ?? '' })
              }}</span>
              <button class="dlg-x" :aria-label="t('shell.dialog.close')" @click="close">
                <ShellIcon name="x" :size="13" />
              </button>
            </div>
            <div class="dlg-b">
              <p class="note">
                {{ t('shell.dialog.approval.desc', { perms: permsCount, risks: risksCount }) }}
              </p>
              <!-- 逐权限描述（spec §4.1：审批文案必须写明 apps:control 的语义，
                   不能只写计数。未知权限回退原始权限词，不显示为空白） -->
              <div v-if="permDescriptions.length > 0" class="perm-list">
                <div v-for="pd in permDescriptions" :key="pd.key" class="perm-item">
                  <span class="perm-key mono">{{ pd.key }}</span>
                  <span class="perm-desc">{{ pd.desc }}</span>
                </div>
              </div>
              <p class="note">{{ t('shell.dialog.approval.afterHint') }}</p>
              <div class="perm-line mono">{{ app?.pluginId }}</div>
            </div>
            <div class="dlg-f">
              <button class="shell-btn ghost" @click="close">{{ t('shell.dialog.cancel') }}</button>
              <button class="shell-btn" :disabled="busy" @click="confirmApprove">
                <ShellIcon name="shield" :size="13" /> {{ t('shell.dialog.approval.confirm') }}
              </button>
            </div>
          </template>

          <!-- ==================== 卸载（含数据清理确认；仅未启用应用可卸） ==================== -->
          <template v-else-if="dialog === 'uninstall'">
            <div class="dlg-h danger">
              <span class="dlg-ic"><ShellIcon name="trash" :size="15" /></span>
              <span class="t">{{
                t('shell.dialog.uninstall.title', { name: app?.name ?? '' })
              }}</span>
              <button class="dlg-x" :aria-label="t('shell.dialog.close')" @click="close">
                <ShellIcon name="x" :size="13" />
              </button>
            </div>
            <div class="dlg-b">
              <p class="note">{{ t('shell.dialog.uninstall.body') }}</p>
              <label class="keep-data">
                <input v-model="keepData" type="checkbox" />
                <span>{{ t('shell.dialog.uninstall.keepData') }}</span>
              </label>
              <p v-if="!keepData" class="note">{{ t('shell.dialog.uninstall.deleteDataHint') }}</p>
              <div class="perm-line mono">{{ app?.pluginId }}</div>
            </div>
            <div class="dlg-f">
              <button class="shell-btn ghost" @click="close">{{ t('shell.dialog.cancel') }}</button>
              <button class="shell-btn danger-fill" :disabled="busy" @click="confirmUninstall">
                <ShellIcon name="trash" :size="13" /> {{ t('shell.dialog.uninstall.confirm') }}
              </button>
            </div>
          </template>

          <!-- ==================== 服务停止确认（系统服务常驻能力，误停影响面广） ==================== -->
          <template v-else-if="dialog === 'stop-service'">
            <div class="dlg-h danger">
              <span class="dlg-ic"><ShellIcon name="stop" :size="15" /></span>
              <span class="t">{{
                t('shell.dialog.stopService.title', { name: app?.name ?? '' })
              }}</span>
              <button class="dlg-x" :aria-label="t('shell.dialog.close')" @click="close">
                <ShellIcon name="x" :size="13" />
              </button>
            </div>
            <div class="dlg-b">
              <p class="note">
                {{ t('shell.dialog.stopService.body', { name: app?.name ?? app?.pluginId ?? '' }) }}
              </p>
              <!-- 明确显示要停的服务名称（不是包名）：用户决定的是「停哪个服务」 -->
              <div class="shell-rec">
                <span class="tg">{{ app?.name ?? app?.pluginId }}</span>
                <span class="shell-chip warn">{{ t('shell.state.running') }}</span>
              </div>
            </div>
            <div class="dlg-f">
              <button class="shell-btn ghost" @click="close">{{ t('shell.dialog.cancel') }}</button>
              <button class="shell-btn danger-fill" :disabled="busy" @click="confirmStopService">
                <ShellIcon name="stop" :size="13" /> {{ t('shell.dialog.stopService.confirm') }}
              </button>
            </div>
          </template>

          <!-- ==================== 安装升级确认（就地升级保数据；新装不走此分支） ==================== -->
          <template v-else-if="dialog === 'install-upgrade'">
            <div class="dlg-h">
              <span class="dlg-ic"><ShellIcon name="plus" :size="15" /></span>
              <span class="t">{{
                t('shell.dialog.installUpgrade.title', { name: app?.name ?? '' })
              }}</span>
              <button class="dlg-x" :aria-label="t('shell.dialog.close')" @click="close">
                <ShellIcon name="x" :size="13" />
              </button>
            </div>
            <div class="dlg-b">
              <p class="note">{{ t('shell.dialog.installUpgrade.body') }}</p>
              <div class="perm-line mono">{{ app?.pluginId }}</div>
            </div>
            <div class="dlg-f">
              <button class="shell-btn ghost" @click="close">{{ t('shell.dialog.cancel') }}</button>
              <button class="shell-btn" :disabled="installing" @click="confirmInstallUpgrade">
                <ShellIcon name="plus" :size="13" /> {{ t('shell.dialog.installUpgrade.confirm') }}
              </button>
            </div>
          </template>

          <!-- ==================== 旧数据恢复确认（fresh install；默认不恢复） ==================== -->
          <template v-else-if="dialog === 'install-restore-data'">
            <div class="dlg-h">
              <span class="dlg-ic"><ShellIcon name="plus" :size="15" /></span>
              <span class="t">{{ t('shell.dialog.installRestore.title') }}</span>
              <button class="dlg-x" :aria-label="t('shell.dialog.close')" @click="close">
                <ShellIcon name="x" :size="13" />
              </button>
            </div>
            <div class="dlg-b">
              <p class="note">{{ t('shell.dialog.installRestore.body') }}</p>
              <div class="perm-line mono">{{ restoreTargetId }}</div>
            </div>
            <div class="dlg-f">
              <button class="shell-btn ghost" @click="close">{{ t('shell.dialog.cancel') }}</button>
              <button
                class="shell-btn ghost"
                :disabled="installing"
                @click="confirmInstallRestore(true)"
              >
                {{ t('shell.dialog.installRestore.restore') }}
              </button>
              <button
                class="shell-btn"
                :disabled="installing"
                @click="confirmInstallRestore(false)"
              >
                <ShellIcon name="plus" :size="13" /> {{ t('shell.dialog.installRestore.discard') }}
              </button>
            </div>
          </template>

          <!-- 策略二次确认（授权策略切换弹窗；预留扩展点） -->
          <template v-else-if="dialog === 'strategy-confirm'">
            <div class="dlg-h">
              <span class="dlg-ic"><ShellIcon name="shield" :size="15" /></span>
              <span class="t">{{ t('shell.dialog.strategy.title') }}</span>
              <button class="dlg-x" :aria-label="t('shell.dialog.close')" @click="close">
                <ShellIcon name="x" :size="13" />
              </button>
            </div>
            <div class="dlg-b">
              <p class="note">{{ t('shell.dialog.strategy.body') }}</p>
            </div>
            <div class="dlg-f">
              <button class="shell-btn ghost" @click="close">{{ t('shell.dialog.cancel') }}</button>
              <button class="shell-btn" @click="close">
                {{ t('shell.dialog.strategy.confirm') }}
              </button>
            </div>
          </template>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>

<script setup lang="ts">
/**
 * ShellDialogLayer — 壳内全局弹窗层（退出确认 / 审批 / 卸载 / 服务停止确认 / 安装升级确认 / 策略二次确认）
 *
 * 2026-10-17 lifecycle-sync 改造后：审批与卸载弹窗**复活为真实动作**（D2/D5）——
 * - 审批：应用激活被审批门禁拒（NeedsApproval）时打开，确认 = approveAndStart
 *   （整单批准 + 内容哈希钉扎 → 激活 → 挂载运行面）；
 * - 卸载：应用管理页「卸载」按钮，确认 = uninstallApp（停用 → 丢私有库 → 删目录
 *   → 清存储，不可恢复）；
 * - 服务停止确认（2026-10-25）：应用管理页系统服务的「停止服务」先经此弹窗确认，
 *   确认 = stopApp（服务是常驻能力，误停影响面广；业务应用停用保持即时生效）。
 * - 安装升级确认（2026-10-28）：安装外部应用包命中已装同 id（user-installed、
 *   未运行）时先确认，确认 = confirmInstallUpgrade（就地升级保数据；新装不经弹窗）。
 * - 旧数据恢复确认（2026-11-07）：新装同 id 留有 keep-data 卸载的旧数据时先确认，
 *   确认 = confirmInstallRestoreData（默认不恢复；恢复才保留私有库 + KV）。
 * - 关闭方式选择（无应用运行时）：直接关闭走 confirm_window_close；后台运行只隐藏
 *   主窗口（进程驻留系统托盘）；勾选「不再提示」把选择写入 ui.close_behavior。
 * 窗口关闭按钮与 requestClose 统一走退出确认，避免绕过会话关窗守卫。
 * 宿主侧会话守卫拦截关窗时广播 `window-close-requested`（有运行中应用场景）；
 * 无运行中应用且偏好「每次询问」时广播 `window-close-choice-requested`。
 * 本组件在主窗口自监听并打开对应确认面；确认后调 `confirm_window_close` 启动
 * **有界优雅关闭**（宿主 hooks 超时后 watchdog 强制退出），**不能再调 window.close()**
 * ——会话守卫会再次拦截，形成「点仍然退出没反应」的循环（2026-11-05 用户缺陷）。
 * 确认后进入 quitting 态：保持进度可见、禁止关闭弹窗/重复触发；命令失败才恢复。
 */
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { ensureHostCredential } from '@/utils/appCommands'
import { logger } from '@/utils/frontendLogger'
import { useSettingsStore } from '@/stores/settings'
import { isHighRisk } from '../composables/state'
import { permissionDescKey } from '../permissions'
import { useShellState } from '../composables/useShellState'
import { isServiceKind, useShellApps } from '../composables/useShellApps'
import ShellIcon from './ShellIcon.vue'

const { t } = useI18n()
const state = useShellState()
const appsStore = useShellApps()

/** 宿主关窗守卫广播的 unlisten（仅主窗口装配；独立终端窗口不消费退出确认） */
let unlistenWindowClose: UnlistenFn | null = null
/** 无应用运行时「关闭方式选择」事件的 unlisten */
let unlistenCloseChoice: UnlistenFn | null = null

/**
 * 已确认退出：宿主正在有界优雅关闭，禁止关闭弹窗 / 重复触发。
 *
 * UI 态留在组件（模板消费）；同一事实同步到壳状态 `quitInProgress`，
 * 供 `goBack()` 拦截 Esc / 返回——守卫不能只在 `close()` 里，否则键盘会
 * 直接把进度面收掉。
 */
const quitting = ref(false)
/** 同步退出态到壳状态（goBack 在组件外消费） */
function setQuitting(next: boolean): void {
  quitting.value = next
  state.quitInProgress.value = next
}

onMounted(async () => {
  // 独立终端窗口同样挂载壳根（bareWindow），但退出确认只属于主窗口。
  // 浏览器预览没有 Tauri 窗口元数据，直接跳过（事件通道也不存在）。
  try {
    if (getCurrentWindow().label !== 'main') return
  } catch {
    return
  }

  try {
    unlistenWindowClose = await listen('window-close-requested', () => {
      // 宿主已拦下未确认的关窗（session-guard：仍有存活 PTY），打开确认面；
      // 用户确认后走 confirm_window_close 启动有界优雅关闭。已确认退出后，
      // 关窗守卫的重复广播不再改写确认面（否则会回到可点击状态）。
      if (quitting.value) return
      state.dialogAppId.value = null
      state.dialog.value = 'exit'
    })
    unlistenCloseChoice = await listen('window-close-choice-requested', () => {
      // 无应用运行且偏好「每次询问」：宿主已拦下关窗，交给用户选择直接关闭或后台运行。
      if (quitting.value) return
      state.dialogAppId.value = null
      state.dialog.value = 'close-choice'
    })
  } catch (e) {
    logger.warn('[Shell] window close listener unavailable:', e)
  }
})

onUnmounted(() => {
  unlistenWindowClose?.()
  unlistenWindowClose = null
  unlistenCloseChoice?.()
  unlistenCloseChoice = null
})

const dialog = computed(() => state.dialog.value)
const app = computed(() =>
  state.dialogAppId.value ? appsStore.appOf(state.dialogAppId.value) : undefined,
)

/**
 * 退出提醒只列业务应用：系统服务（L1/L2，`isServiceKind`）是常驻能力，
 * 不算用户「未关闭的应用」（与多任务不产卡同口径，2026-10-23 裁决）。
 */
const runningApps = computed(() =>
  appsStore.plugins.value.filter(
    (p) => (p.state === 'running' || p.state === 'degraded') && !isServiceKind(p.kind),
  ),
)

const permsCount = computed(() => app.value?.permissions.length ?? 0)
const risksCount = computed(() => app.value?.permissions.filter((p) => isHighRisk(p)).length ?? 0)
/** 逐权限描述（审批弹窗展示；未知权限回退原始权限词，不显示为空白） */
const permDescriptions = computed(() => {
  const perms = app.value?.permissions ?? []
  return perms.map((key) => {
    const descKey = permissionDescKey(key)
    return { key, desc: descKey ? t(descKey) : key }
  })
})
const busy = computed(() =>
  state.dialogAppId.value ? appsStore.busyId.value === state.dialogAppId.value : false,
)
/** 安装/升级进行中（installFromZip 不占 busyId；升级确认按钮据此禁用） */
const installing = computed(() => appsStore.installing.value)

/** 待恢复旧数据的应用 id（fresh install 尚无注册表条目，不能走 `app` 投影） */
const restoreTargetId = computed(() => state.installTarget.value?.pluginId ?? '')

/** 卸载时保留应用数据（缺省删除；勾选 = 保留私有库 + 存储） */
const keepData = ref(false)
/** 「不再提示」：记住本次关闭方式（直接关闭 / 后台运行），下次不再弹选择面 */
const closeChoiceRemember = ref(false)
/** 关闭方式动作进行中：防重复点击（保存偏好 + 隐藏 / 退出都有异步往返） */
const closeChoiceBusy = ref(false)
watch(dialog, (next) => {
  if (next === 'uninstall') keepData.value = false
  if (next === 'close-choice') {
    closeChoiceRemember.value = false
    closeChoiceBusy.value = false
  }
})

const dlgTitle = computed(() => {
  switch (dialog.value) {
    case 'exit':
      return t('shell.dialog.exit.title')
    case 'close-choice':
      return t('shell.dialog.closeChoice.title')
    case 'approval':
      return t('shell.dialog.approval.title', { name: app.value?.name ?? '' })
    case 'uninstall':
      return t('shell.dialog.uninstall.title', { name: app.value?.name ?? '' })
    case 'stop-service':
      return t('shell.dialog.stopService.title', { name: app.value?.name ?? '' })
    case 'install-upgrade':
      return t('shell.dialog.installUpgrade.title', { name: app.value?.name ?? '' })
    case 'install-restore-data':
      return t('shell.dialog.installRestore.title')
    case 'strategy-confirm':
      return t('shell.dialog.strategy.title')
    default:
      return ''
  }
})

function close() {
  // 退出已确认：关闭弹窗不得中断宿主的有界优雅关闭（只限退出面）。
  if (quitting.value && dialog.value === 'exit') return
  state.dialog.value = null
  state.dialogAppId.value = null
  // 升级确认的选包目标随弹窗关闭作废（其余弹窗本就不消费它，清空无害）
  state.installTarget.value = null
}

async function confirmExit() {
  if (quitting.value) return
  // 先进入 quitting 态再 invoke：宿主命令只负责启动有界优雅关闭，命令返回时
  // 进程可能仍在跑 hooks；确认面保持可见并显示进度，直到窗口随进程退出。
  setQuitting(true)
  try {
    // 会话守卫会拦截普通 window.close()；用户已确认，先走宿主优雅关闭
    // （hooks 有总预算，超过后由宿主 watchdog 强制退出）。宿主面命令必须带
    // 宿主凭证——应用前端同 webview 可裸 invoke，无凭证就等于任意应用可退宿主。
    await invoke('confirm_window_close', { credential: await ensureHostCredential() })
  } catch (e) {
    // 命令失败必须显性：恢复确认面供重试，详情进日志。
    setQuitting(false)
    logger.error('[Shell] confirm exit failed:', e)
  }
}

/**
 * 「不再提示」勾选时把本次关闭方式写进宿主配置（ui.close_behavior）。
 * 保存失败不阻断本次动作——只是下次仍会询问（fail-visible 进日志）。
 */
async function rememberCloseChoice(behavior: 'quit' | 'tray'): Promise<void> {
  if (!closeChoiceRemember.value) return
  try {
    await useSettingsStore().saveSettings({ ui: { close_behavior: behavior } })
  } catch (e) {
    logger.error('[Shell] save close behavior failed:', e)
  }
}

/** 选择「直接关闭」：记住偏好后转入退出进度面，走宿主有界优雅关闭 */
async function chooseDirectClose(): Promise<void> {
  if (closeChoiceBusy.value || quitting.value) return
  closeChoiceBusy.value = true
  try {
    await rememberCloseChoice('quit')
    state.dialog.value = 'exit'
    await confirmExit()
  } finally {
    closeChoiceBusy.value = false
  }
}

/** 选择「后台运行」：记住偏好后仅隐藏主窗口，进程继续驻留系统托盘 */
async function chooseBackground(): Promise<void> {
  if (closeChoiceBusy.value || quitting.value) return
  closeChoiceBusy.value = true
  try {
    await rememberCloseChoice('tray')
    state.dialog.value = null
    state.dialogAppId.value = null
    await getCurrentWindow().hide()
  } catch (e) {
    logger.error('[Shell] hide to tray failed:', e)
  } finally {
    closeChoiceBusy.value = false
  }
}

/** 审批确认：批准 → 激活 → 挂载运行面（approveAndStart 收口全部状态回写） */
function confirmApprove() {
  if (!state.dialogAppId.value) return
  void state.approveAndStart(state.dialogAppId.value)
}

/** 卸载确认（`keepData` 决定应用数据是否保留；审批 / 授权始终清除） */
function confirmUninstall() {
  if (!state.dialogAppId.value) return
  void state.uninstallApp(state.dialogAppId.value, keepData.value)
}

/** 旧数据恢复确认：`restore=false`（默认）= 丢弃旧数据后安装 */
function confirmInstallRestore(restore: boolean) {
  void state.confirmInstallRestoreData(restore)
}

/**
 * 服务停止确认：确认后停用服务（stopApp 收口真实生命周期）。
 * 停止成功才收起弹窗——失败保留确认面供重试，错误提示由 showUserError 统一发出。
 */
async function confirmStopService() {
  const appId = state.dialogAppId.value
  if (!appId) return
  const ok = await state.stopApp(appId)
  if (ok) close()
}

/** 安装升级确认：确认后就地升级（confirmInstallUpgrade 收口，成功才收起弹窗） */
function confirmInstallUpgrade() {
  void state.confirmInstallUpgrade()
}
</script>

<style scoped>
.dlg-h {
  padding: 15px 16px 13px;
  display: flex;
  align-items: center;
  gap: 11px;
  flex-shrink: 0;
  border-bottom: 1px solid var(--border);
  color: var(--text-primary);
}
/* 标题图标收进 30px 图块：与通知卡 / 系统页页头同一套语言（图标块 + 标题），
   弹窗标题因此有视觉锚点，而不是一行灰字顶着左上角。破坏性动作（退出 / 卸载）
   用错误色图块——并不靠颜色单独表达（标题与按钮文案都在说这件事）。 */
.dlg-ic {
  width: 30px;
  height: 30px;
  border-radius: 9px;
  display: flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  background: var(--bg-sidebar);
  color: var(--text-secondary);
}
.dlg-h.danger .dlg-ic {
  background: var(--color-danger-light);
  color: var(--color-danger-ink);
}
.dlg-h .t {
  font-size: calc(14.5px * var(--ui-scale));
  font-weight: 600;
  letter-spacing: -0.01em;
  flex: 1;
  min-width: 0;
}
/* 关闭键：无边框圆形（弹窗头部已有描边分隔，再加一个描边按钮会挤） */
.dlg-x {
  width: 26px;
  height: 26px;
  border-radius: 50%;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--text-tertiary);
  transition:
    background-color var(--motion-duration-fast) var(--motion-ease),
    color var(--motion-duration-fast) var(--motion-ease);
}
.dlg-x:hover {
  background: var(--bg-hover);
  color: var(--text-primary);
}
.dlg-b {
  padding: 14px 16px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.dlg-f {
  padding: 11px 16px 13px;
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  flex-shrink: 0;
  border-top: 1px solid var(--border);
}
.note {
  font-size: calc(12px * var(--ui-scale));
  color: var(--text-secondary);
  line-height: 1.55;
}
.perm-line {
  font-size: calc(11.5px * var(--ui-scale));
  color: var(--text-tertiary);
}
/* 逐权限描述列表（审批弹窗）：权限词 mono + 描述正文，两列布局 */
.perm-list {
  display: flex;
  flex-direction: column;
  gap: 4px;
  margin: 8px 0;
  padding: 8px 10px;
  border-radius: var(--radius-button);
  background: var(--bg-hover);
  max-height: 200px;
  overflow-y: auto;
}
.perm-item {
  display: flex;
  align-items: baseline;
  gap: 8px;
  font-size: calc(12px * var(--ui-scale));
  line-height: 1.5;
}
.perm-key {
  flex-shrink: 0;
  min-width: 120px;
  font-size: calc(11px * var(--ui-scale));
  color: var(--text-tertiary);
}
.perm-desc {
  color: var(--text-secondary);
}
/* 保留数据勾选：与弹窗内记录行同一块状语言（可点整行，不只点 checkbox） */
.keep-data {
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 9px 11px;
  border-radius: var(--radius-button);
  background: var(--bg-hover);
  color: var(--text-primary);
  font-size: calc(12.5px * var(--ui-scale));
  cursor: pointer;
  user-select: none;
}
.keep-data input {
  accent-color: var(--color-danger-ink);
  flex-shrink: 0;
}
/* 「不再提示」勾选：常规偏好不是破坏性动作，强调色走主色 */
.remember-choice {
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 9px 11px;
  border-radius: var(--radius-button);
  background: var(--bg-hover);
  color: var(--text-primary);
  font-size: calc(12.5px * var(--ui-scale));
  cursor: pointer;
  user-select: none;
}
.remember-choice input {
  accent-color: var(--color-primary);
  flex-shrink: 0;
}
.mono {
  font-family: var(--font-mono);
}
.shell-rec {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 9px 11px;
  border-radius: var(--radius-button);
  background: var(--bg-hover);
}
.shell-rec .tg {
  flex: 1;
  min-width: 0;
  font-size: calc(12.5px * var(--ui-scale));
  color: var(--text-primary);
}
/* 弹窗遮罩（整层）**不做淡入淡出**：全屏 opacity 动画在 WebKitGTK 里结束时，
   合成层回收会让遮罩短暂回亮 1–2 帧（实测约 60ms 的整页闪白）——比「瞬间出现」
   更像故障。遮罩静态铺上；卡片入场动画（上浮 / 放大 / 淡入）在 shell.css 的
   `.shell-dlg-in` 里，只有小面积合成层，不会闪整页。 */

/* 减弱动态：弹窗 Teleport 到 body，壳根 `.shell-root *` 的统一降级够不到这里。
   保留淡入淡出（可见性反馈，压成 120ms 线性），去掉面板的缩放 / 位移入场动画。 */
@media (prefers-reduced-motion: reduce) {
  .shell-dlg-in {
    animation: none;
  }
}
</style>
