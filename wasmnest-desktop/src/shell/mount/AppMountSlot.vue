<template>
  <!-- 应用挂载槽（机制 B：同窗口挂载独立构建的 app 整包）：
       槽只占壳标题栏（ShellToolbar，固定常驻）以下的区域——wasm-app 不入侵标题栏；
       装载失败 / 契约不匹配 → 显性报错面（fail-visible，不白屏）；
       挂载中 → 加载面（宽限期后才出现、只淡入淡出，不闪一下）。

       **DOM 所有权分层（2026-10-21 修）**：应用的挂载容器与宿主的状态层必须分开。
       Vue 的 `app.mount(container)` 会先 `container.innerHTML = ''`——若状态层也在
       同一个容器里，挂载瞬间宿主自己的 DOM 会被清空（vdom 仍引用着它们），宿主随后
       patch 该容器时拿到失效容器 → `TypeError: null is not an object (evaluating
       't.insertBefore')` → 壳弹「发生了未知错误，详见日志」（dev:host 实测）。
       故：容器只放应用自己的 DOM，状态层是它的兄弟节点（覆在其上）。 -->
  <div class="app-mount-wrap">
    <!-- 应用整包的专用挂载容器（宿主不在里面放任何自己的 DOM） -->
    <div ref="slotEl" class="app-mount-slot"></div>
    <Transition name="app-mount-face">
      <div v-if="showLoadingFace" class="app-mount-status" role="status">
        <span class="app-mount-spinner"></span>
        <span>{{ t('shell.apps.loading') }}</span>
      </div>
    </Transition>
    <div v-if="status === 'error'" class="app-mount-status app-mount-error" role="alert">
      <p>{{ t('shell.apps.mountFailed') }}</p>
      <button class="app-mount-retry" @click="retry">{{ t('errors.retry') }}</button>
    </div>
  </div>
</template>

<script setup lang="ts">
/**
 * AppMountSlot — 宿主应用挂载槽（内容区在壳标题栏之下）
 *
 * 生命周期（两种变化必须分开处理，混在一起就会出现「切了应用还是旧界面」）：
 * - **同一 app 内换页**（/sessions → /tasks）：props.route 变化 → notifyAppRoute →
 *   应用内存路由自己消化，实例不重建；
 * - **换 app**（bedcode ↔ ai-chatbox 等）：props.**appId** 变化 → **摘掉旧实例**
 *   （detach，不销毁）+ 复用 / 重挂新实例。注意壳里本组件常驻（`ShellHost` 不再按路由
 *   分支销毁它），路由切换只换 props——所以 appId 必须有自己的 watcher。
 * - **离开应用面**（回主屏 / 进系统页）：只 `detachAppBundle`（容器脱离文档、实例
 *   与 DOM 保留），**不卸载**；停用 / 卸载由 `ShellHost` 的运行态 disposer 调
 *   `disposeAppBundle`（唯一销毁点）。
 *
 * 布局：壳标题栏是常驻 chrome，槽只吃它以下的剩余高度（见 style 注释）；应用包
 * 的根元素由槽拉满，app 侧不应再按 100vh 定高，也不应自绘标题栏 / 窗口控制。
 *
 * DOM 所有权：应用前端由**另一个 Vue 实例**挂进来（`app.mount(container)`），而
 * Vue 的 mount 会先 `container.innerHTML = ''`。故挂载容器（`.app-mount-slot`）里
 * 只放应用自己的 DOM，宿主的状态层（加载 / 失败）是它的兄弟节点——两者同层时，
 * 挂载瞬间宿主 DOM 会被清空而 vdom 仍引用着它们，宿主随后 patch 拿到失效容器 →
 * TypeError（2026-10-21 dev:host 实测）。
 */
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import {
  useAppMount,
  MOUNT_CONTRACT,
  mountAppMonitorPanel,
  whenAppSurfaceLanded,
  type AppMountEnv,
  type MonitorPanelEnv,
} from '@/shell/mount/useAppMount'
import { MONITOR_PLUGIN_ID, useShellApps } from '@/shell/composables/useShellApps'
import { useShellOverlays } from '@/shell/composables/useShellOverlays'
import { useAppUpdates } from '@/shell/composables/useAppUpdates'
import { rememberAppRoute } from '@/shell/mount/appSession'
import { useSettingsStore } from '@/stores/settings'
import { usePlatform } from '@/composables/usePlatform'
import {
  appInvoke,
  appStorageGet,
  appStorageSet,
  appStorageDelete,
  appLinkCryptoGet,
  appLinkCryptoSet,
  refreshChannelToken,
} from '@/utils/appCommands'
import { whitelistedHostInvoke } from '@/shell/mount/invokeWhitelist'
import { createAppControlBridge } from '@/shell/mount/appControlBridge'
import { useShellState } from '@/shell/composables/useShellState'
import { logger } from '@/utils/frontendLogger'

const props = defineProps<{
  appId: string
  route: string
}>()

const { t } = useI18n()
const router = useRouter()
const {
  mountAppBundle,
  hasAppSurface,
  attachAppSurface,
  detachAppBundle,
  notifyAppRoute,
  notifyAppOverlayState,
} = useAppMount()
const overlays = useShellOverlays()

/**
 * 当前应用应看到的壳级浮层状态（挂载快照 + 变化通知共用）。
 *
 * 只有「该应用是当前浮层属主」才 supported；壳级浮层已就绪才 enabled，
 * 装载失败 / 关闭时回落应用内浮球，不让用户同时失去两个入口。
 */
function overlayStateFor(appId: string): {
  supported: boolean
  enabled: boolean
  reason?: 'unsupported' | 'disabled' | 'load-failed'
} {
  const entry = overlays.activeEntry.value
  if (!entry || entry.appId !== appId) return { supported: false, enabled: false }
  if (!overlays.enabled.value) return { supported: true, enabled: false, reason: 'disabled' }
  if (overlays.phase.value === 'failed') {
    return { supported: true, enabled: false, reason: 'load-failed' }
  }
  return { supported: true, enabled: overlays.phase.value === 'ready' }
}

watch(
  () => {
    const state = overlayStateFor(props.appId)
    return `${state.supported}:${state.enabled}:${state.reason ?? ''}`
  },
  () => notifyAppOverlayState(props.appId, overlayStateFor(props.appId)),
)

const slotEl = ref<HTMLElement | null>(null)
const status = ref<'idle' | 'loading' | 'mounted' | 'error'>('idle')

/**
 * 加载面宽限：装载在宽限期内完成就不显示加载面。
 *
 * 多数装载（bundle 已缓存 + 一次令牌 IPC）在一两百毫秒内完成，立刻显示 spinner
 * 只会闪一下；只有真的慢下来才告诉用户「还在加载」。
 */
const LOADING_FACE_GRACE_MS = 200
const showLoadingFace = ref(false)
let loadingFaceTimer: ReturnType<typeof setTimeout> | null = null

function clearLoadingFaceTimer(): void {
  if (loadingFaceTimer) {
    clearTimeout(loadingFaceTimer)
    loadingFaceTimer = null
  }
}

watch(status, (next) => {
  clearLoadingFaceTimer()
  if (next !== 'loading') {
    showLoadingFace.value = false
    return
  }
  loadingFaceTimer = setTimeout(() => {
    loadingFaceTimer = null
    if (status.value === 'loading') showLoadingFace.value = true
  }, LOADING_FACE_GRACE_MS)
})

/**
 * 装载代次：连续切应用（多任务面板连点两张卡）时会有并发装载，
 * 旧代次的装载结果必须丢弃——否则晚回来的旧 app 会盖住新 app 的界面。
 */
let loadSeq = 0

/**
 * 本槽当前挂着的 appId（缺省 = 槽里没有实例）。
 *
 * 必须自己记账而不是复用 `props.appId`：换应用时 props 已经指向新 app，而槽里
 * 还留着旧实例（首次装载期要继续显示它，见 {@link mount}）——按 props 摘槽会
 * 把「正在占位的旧页面」当新页面摘掉。
 */
let attachedAppId: string | null = null

/** 把槽里的实例摘掉（只 detach，实例保留在注册表里，可随时 attach 回来） */
function detachCurrent(): void {
  if (!attachedAppId) return
  detachAppBundle(attachedAppId)
  attachedAppId = null
}

/** 构建挂载环境：令牌一次性获取；失败 = 显性报错（fail-closed） */
async function buildEnv(initialRoute: string, appId: string): Promise<AppMountEnv> {
  const settingsStore = useSettingsStore()
  const { platformInfo } = usePlatform()
  // 插件面令牌（挂载 = 身份重绑点：一律换发，不信任页面内存里的旧缓存——
  // 插件停用再启用后旧令牌已被宿主回收，复用会让进入应用的第一批命令全被拒）；
  // app 未运行 / 未授权时取不到 → 显性报错，不静默降级
  await refreshChannelToken(appId)
  const env: AppMountEnv = {
    appId,
    mountContract: MOUNT_CONTRACT,
    invoke: (command, args) => whitelistedHostInvoke(command, args),
    appUpdate: {
      check: async () => {
        const updates = useAppUpdates()
        await updates.check(appId)
        const state = updates.states.value[appId]
        if (!state) return { status: 'error' }
        return {
          status: state.status === 'updating' ? 'checking' : state.status,
          latestVersion: state.latestVersion,
          currentVersion: state.currentVersion,
          reason: state.reason,
        }
      },
    },
    appInvoke: (command, ...args) => appInvoke(appId, command, ...args),
    appStorageGet: (key) => appStorageGet(appId, key),
    appStorageSet: (key, value) => appStorageSet(appId, key, value),
    appStorageDelete: (key) => appStorageDelete(appId, key),
    appLinkCryptoGet: () => appLinkCryptoGet(appId),
    appLinkCryptoSet: (policy) => appLinkCryptoSet(appId, policy),
    locale: settingsStore.settings.ui.language || 'zh-CN',
    theme: settingsStore.settings.ui.theme || 'dark',
    platform: platformInfo.value.isDesktop ? 'desktop' : 'mobile',
    initialRoute,
    overlay: overlayStateFor(appId),
    // 自定义监控面板装载：只对 monitor 注入；面板实现住提供方 app bundle。
    // monitor 只拿容器 + 句柄，不直接 import 他人 bundle / 不拼 asset URL。
    mountMonitorPanel:
      appId === MONITOR_PLUGIN_ID
        ? async (root, targetAppId, panelId) => {
            // 面板用提供方自己的通道；提供方未运行 / 无令牌时**不阻断装载**：
            // 面板元数据不依赖激活（未运行的应用也要能列出面板），面板自己渲染
            // 「应用未运行」态；命令面失败由面板的 appInvoke 拒绝暴露，宿主不代猜。
            // 只 warn 留痕，不像挂载主界面那样把宿主面凭证缺失升为装载失败。
            try {
              await refreshChannelToken(targetAppId)
            } catch (e) {
              logger.warn(
                `[AppMount] panel provider channel token unavailable (${targetAppId}), ` +
                  `mounting panel anyway: ${panelId}`,
                e,
              )
            }
            const panelEnv: MonitorPanelEnv = {
              appId: targetAppId,
              panelId,
              appInvoke: (command, ...args) => appInvoke(targetAppId, command, ...args),
              appStorageGet: (key) => appStorageGet(targetAppId, key),
              locale: settingsStore.settings.ui.language || 'zh-CN',
              theme: settingsStore.settings.ui.theme || 'dark',
              platform: platformInfo.value.isDesktop ? 'desktop' : 'mobile',
            }
            return await mountAppMonitorPanel(root, panelEnv)
          }
        : undefined,
    onEvent: (type, payload) => {
      // 'navigate'：应用请求宿主导航（壳路由跳转 / 深链开面）
      if (type === 'navigate' && typeof payload === 'string') {
        void router.push(payload)
      }
      // 'route'：应用自报内部当前页 → 记成「回来时那一页」。应用跑内存路由，
      // 宿主 history 看不到它的内部跳转，只能由应用上报；记录归 shell/mount/appSession，
      // 回主屏保留、停用 / 卸载时清掉（见 useShellState 的关闭路径）。
      if (type === 'route') {
        const path = (payload as { path?: unknown } | null)?.path
        if (typeof path === 'string') rememberAppRoute(appId, path)
      }
    },
  }
  // 通用应用调用桥（票 02 / spec §4.2）：仅 manifest 声明 apps:control 时注入。
  // 未声明 = 字段缺省（不注入空壳对象），应用必须显性提示「未授权」。
  // 新增可选字段不 bump MOUNT_CONTRACT。
  const appEntry = useShellApps().appOf(appId)
  if (appEntry?.permissions.includes('apps:control')) {
    env.apps = createAppControlBridge(appId, (targetId) => useShellState().openApp(targetId))
  }
  return env
}

async function mount(initialRoute: string): Promise<void> {
  const appId = props.appId
  if (!slotEl.value || !appId) {
    detachCurrent()
    status.value = 'idle'
    return
  }
  const seq = ++loadSeq
  const slot = slotEl.value
  try {
    // 已保活实例（切回来）：同一实例放回槽位——不重建、不换发通道令牌、**不经过加载面**
    // （保活的意义就是原样回来；闪一下加载面等于告诉用户它被重载了）
    if (hasAppSurface(appId)) {
      // 目标实例可能正从多任务卡缩放飞回槽（多任务层点卡切换）：等它落地再换位，
      // 否则飞行中的页面会被摘走 / 旧页面先被摘掉
      await whenAppSurfaceLanded(appId)
      if (seq !== loadSeq) return
      // 同一个 app 重复进 mount（重试 / 幂等调用）不能先摘再挂：那会让应用闪一下
      if (attachedAppId && attachedAppId !== appId) detachCurrent()
      if (!attachAppSurface(slot, appId)) {
        throw new Error(`app surface registry lost instance: ${appId}`)
      }
      attachedAppId = appId
      status.value = 'mounted'
      // 后台期间宿主路由可能变过：回来时先同步当前路由（实例内存路由自己消化）
      await notifyAppRoute(appId, initialRoute)
      return
    }

    status.value = 'loading'
    const env = await buildEnv(initialRoute, appId)
    if (seq !== loadSeq) return // 期间已切到别的应用：本次装载作废
    // 首次装载走暂存：新实例已落进槽里按应用区尺寸布局，但绝对定位 + 不可见、
    // 不参与 flex 布局；旧实例继续占满槽位。装载完成后再同一帧换位——
    // 几百毫秒的装载期里界面不会空成壁纸（用户反馈的「切换闪屏」根因）。
    await mountAppBundle(slot, env, { staged: true })
    if (seq !== loadSeq) {
      // 装载完成时才发现过期：实例已属于运行中的应用 → 只摘槽，不销毁
      detachAppBundle(appId)
      return
    }
    // 原前台页可能正从多任务卡缩放飞回槽顶位（目标应用首次装载）：等它落地再换位
    if (attachedAppId) {
      await whenAppSurfaceLanded(attachedAppId)
      if (seq !== loadSeq) {
        detachAppBundle(appId)
        return
      }
    }
    detachCurrent()
    if (!attachAppSurface(slot, appId)) {
      throw new Error(`app surface registry lost instance: ${appId}`)
    }
    attachedAppId = appId
    status.value = 'mounted'
  } catch (e) {
    if (seq === loadSeq) {
      status.value = 'error'
      // 失败面必须显性（ADR 0030）：旧页面不留在后面假装「切换成功」
      detachCurrent()
    }
    // ADR 0030：技术详情只进日志。此前把 `e.message` 直接铺在界面上，用户看到的是
    // 浏览器原文（`Importing a module script failed.`）与 ABI/linker 错误——既不可读，
    // 也让「哪个环节坏了」无处可查（日志里带 appId，排障看这里）。
    logger.error(`[AppMount] mount failed: appId=${appId} route=${initialRoute}`, e)
  }
}

/** 宿主路由变化：同一 app 内换页 → 通知应用消化（实例不重建） */
watch(
  () => props.route,
  (r) => {
    // status = 'mounted' 即「本槽持有实例」（首次装载或保活 attach 都算）；
    // 实例是否已被运行态 disposer 回收由 notifyAppRoute 内部判定，不在这里猜。
    if (status.value === 'mounted' && props.appId) {
      void notifyAppRoute(props.appId, r)
    }
  },
)

/**
 * 换应用：摘掉旧实例（保留）+ 复用 / 装载新实例。
 *
 * 必须单独盯 `props.appId`：ShellHost 里本组件常驻，两个应用路由之间切换时
 * Vue 会**复用同一个实例**（只改 props，onMounted 不会触发）。
 *
 * 旧实例的摘除不在 watcher 里抢先做：首次装载要让它继续占位到新实例就绪
 * （见 `mount` 的暂存换位）；否则装载期槽里空着，切换瞬间会闪一下壁纸。
 */
watch(
  () => props.appId,
  async (newId) => {
    if (!newId) {
      loadSeq += 1
      detachCurrent()
      status.value = 'idle'
      return
    }
    await mount(props.route)
  },
)

function retry(): void {
  void mount(props.route)
}

onMounted(() => {
  void mount(props.route)
})

onBeforeUnmount(() => {
  // 作废在途装载，并把实例从槽里摘掉（保留实例：ShellHost 卸载 ≠ 应用停用）
  loadSeq += 1
  clearLoadingFaceTimer()
  if (attachedAppId) {
    detachAppBundle(attachedAppId)
    attachedAppId = null
  }
})

defineExpose({ status })
</script>

<style scoped>
/* 槽的外壳：壳根 flex 里的那一个可伸缩项（槽本体降为它的子项，状态层是槽的兄弟） */
.app-mount-wrap {
  position: relative;
  width: 100%;
  /* 壳根是定高纵向 flex（.shell-root），上方还有一行常驻标题栏（height = --toolbar-h）：
     槽只吃**剩余**高度（flex: 1 1 0 + min-height: 0）。此前写 height: 100% 是按壳根
     整高算的，加标题栏后应用界面会整体下沉 44px、底边被窗口裁掉。 */
  flex: 1 1 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  /* 壳根统一关掉文本选中（误拖会把整屏文字染成蓝底）；应用内容仍要可选/可复制 */
  user-select: text;
}

.app-mount-slot {
  position: relative;
  width: 100%;
  flex: 1 1 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

/* 应用包根元素是另一个 Vue 实例挂进来的（不带本组件的 scoped 属性），必须显式拉满
   槽高：app 侧的 height: 100% / h-full 才有确定参照，不必各自写 100vh（写了就
   溢出到标题栏下方的窗口外）。 */
.app-mount-slot > :deep(*) {
  flex: 1 1 auto;
  min-height: 0;
}
/* 状态层（加载 / 失败）：覆在槽之上而非占布局（占了就与应用容器抢高度）。
   绝对定位的父级是 .app-mount-wrap（position: relative）。 */
.app-mount-status {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 12px;
  color: var(--text-secondary);
  font-size: calc(14px * var(--ui-scale, 1));
}
/* 加载面：宽限期后才出现（见脚本），出现 / 收起只淡入淡出 opacity。
   收起时不再拦点击——应用已就绪，淡出的遮罩不该吞掉用户的第一下点击。 */
.app-mount-face-enter-active,
.app-mount-face-leave-active {
  transition: opacity var(--motion-duration-fast) var(--motion-ease);
}
.app-mount-face-enter-from,
.app-mount-face-leave-to {
  opacity: 0;
}
.app-mount-face-leave-active {
  pointer-events: none;
}
@media (prefers-reduced-motion: reduce) {
  .app-mount-face-enter-active,
  .app-mount-face-leave-active {
    transition: none;
  }
}
.app-mount-spinner {
  width: 22px;
  height: 22px;
  border-radius: 50%;
  border: 2px solid var(--bg-hover);
  border-top-color: var(--color-primary);
  animation: app-mount-spin 0.8s linear infinite;
}
@keyframes app-mount-spin {
  to {
    transform: rotate(360deg);
  }
}
.app-mount-retry {
  padding: 6px 16px;
  border-radius: var(--radius-button);
  /* token 必须是 style.css 里真实存在的（此前写的 --border-color / --bg-elevated
     全仓零定义，浏览器静默回退成透明边框 + 无底色） */
  border: 1px solid var(--border-strong);
  background: var(--bg-card);
  color: var(--text-primary);
  font-size: calc(12px * var(--ui-scale, 1));
  cursor: pointer;
}
.app-mount-retry:hover {
  background: var(--bg-hover);
}
</style>

<style>
/* 应用实例保活容器（`useAppMount` 创建；跨挂载槽移动，容器由独立 Vue 实例挂载，
   节点不带本组件的 scoped 属性，故规则必须是全局的）。 */
.app-instance-host {
  display: flex;
  flex-direction: column;
  width: 100%;
  height: 100%;
  min-height: 0;
  overflow: hidden;
}
/* 应用包根元素拉满容器：app 侧的 height: 100% / h-full 才有确定参照 */
.app-instance-host > * {
  flex: 1 1 auto;
  min-height: 0;
}

/* 换应用装载期（首次打开新 app）：新实例先以暂存态落进槽里——按应用区尺寸布局，
   但绝对定位 + 不可见、不参与 flex 布局。旧实例继续占满槽位，装载完成后
   `attach` 摘掉本类，新旧实例在同一帧换位：切换过程不露壁纸、不闪。
   `visibility: hidden` 仍保留布局，应用首帧量到的就是最终应用区尺寸。 */
.app-instance-host.app-instance-staged {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  visibility: hidden;
  pointer-events: none;
}

/* 多任务层打开期间：槽里的实例让位给层。
   只用于**没有多任务卡的服务型应用**（有卡的前台应用在层入场时缩放飞进自己的卡，
   见 `appSurfaceFlight.ts`，槽里不留东西）。类由 `ShellTaskSwitcher` 经
   `veilAppSurfaceSlot` 开合。
   **不做淡出过渡**：WebKitGTK 在合成器驱动的 opacity 动画结束那一帧会回放动画第一帧
   （淡出结束后整页又闪一帧半透明，见 `layerFade.ts`）；这里直接切换。 */
.app-mount-slot.is-shell-veiled > .app-instance-host {
  opacity: 0;
}

/* 原地飞行 / 停靠期间的挂载槽：前台页在槽里缩放飞进多任务卡（不重新挂载），
   槽必须压在多任务层之上才看得见；它本身透明且不拦点击（卡片仍可点）。 */
.app-mount-slot.is-surface-flying {
  z-index: calc(var(--z-switcher) + 1);
  pointer-events: none;
}

/* 缩放飞行层（`appSurfaceFlight.ts` 动态创建，挂在 body 上）：多任务层与挂载槽之间
   过渡时，实例临时住在这里。层序压在多任务层之上、模态对话框 / 启动屏 / 授权闸门之下；
   纯视觉层，不拦点击、不进无障碍树。 */
.app-surface-flight-layer {
  position: fixed;
  inset: 0;
  z-index: calc(var(--z-switcher) + 1);
  overflow: hidden;
  pointer-events: none;
}
</style>
