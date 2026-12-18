/**
 * 壳状态（模块级单例 composable）— 主屏 + 全屏面 + 卡片 MRU + 覆层 + 通知
 *
 * 2026-10-17 lifecycle-sync 改造后：
 * - 路由是唯一事实源：'/' = 主屏；'/sys/*' = 系统页全屏；app 路由 = 应用界面全屏；
 * - cards = 打开过的面清单 ∪ 运行中的应用（MRU；打开/切面驱动 + 清单 watcher 补自启动卡；
 *   主屏不展示，工具栏多任务面板消费；服务型应用 L1/L2 不产卡，见 isServiceFace）；
 * - **打开 / 关闭走真实生命周期**：openApp = preauthorize → activate（真激活，
 *   仅当前会话，不写启动复活快照）+ 挂载运行面；closeCard / stopApp = deactivate
 *   （**真停用**）成功后才摘面
 *   （D2/D5；动作经 useShellApps 收口到宿主命令面）；
 * - 审批：未授权激活落 NeedsApproval → 壳审批弹窗（approval 分支）→ 批准后激活；
 * - 通知：审批通知从待审批应用派生（真实数据源，不再是恒空桩）；
 * - 返回（2026-11-21）：覆层按 z 序 → **应用内部返回**（`AppMountHandle.back`）→
 *   系统页二级页回父页 → 服务面回进入前的面 → 主屏。应用返回到自己的根页面后
 *   再返回才由平台退面，分工与移动端系统返回一致。
 */
import { computed, nextTick, ref } from 'vue'
import { useToast } from '@/composables/useToast'
import { invoke } from '@/utils/invoke'
import { showUserError } from '@/utils/userError'
import i18n from '@/i18n'
import { getRouter } from '@/router/instance'
import { forgetAppRoute, lastRouteOf } from '../mount/appSession'
import { appSurfaces } from '../mount/appSurfaceRegistry'
import {
  appCardKey,
  cardId,
  cardKind,
  isHighRisk,
  mruActivate,
  mruRemove,
  notifCount,
  sysCardKey,
  sysPageOf,
  sysParentRouteOf,
} from './state'
import { isServiceKind, pluginIdOfAppRoute, useShellApps } from './useShellApps'
import type { CardKey, HostNotif, ShellCtxMenu, ShellDialogKind, ShellScreen } from '../types'

const toast = useToast()
const t = i18n.global.t

// ==================== 主屏 + 面 ====================

const screen = ref<ShellScreen>('home')
/** 面清单（MRU 最新在前；打开过 ∪ 运行中（自启动补卡）；工具栏多任务面板与「全部关闭」消费） */
const cards = ref<CardKey[]>([])
/** 当前全屏面（screen === 'card' 时非空；由路由同步） */
const activeCard = ref<CardKey | null>(null)
/**
 * 最近一次同步的宿主路由路径（`syncFromRoute` 写入）。
 *
 * 返回键要判「系统页二级页 → 父页」，而 `useShellState` 的单测不装真 router；
 * 把路径随面态同步记在这里，返回消费序与面态同源，不另读 router。
 */
const currentPath = ref('/')
/**
 * 进入服务面前所在的面（服务不产卡，返回要回到来处）。
 *
 * 2026-11-20 用户裁决：从「服务管理」页点服务进入后，返回应回服务管理页而不是主屏。
 * null = 从主屏进入 → 返回仍回主屏；只在「从别的面切入」时记录，路由回环不覆盖。
 */
const serviceReturnCard = ref<CardKey | null>(null)

// ==================== 覆层（不产卡；Esc 逐层收） ====================

const panelOpen = ref(false)
/** 快捷设置面板（工具栏「快捷设置」入口；2026-10-19 与通知中心拆分） */
const quickSettingsOpen = ref(false)
/** 多任务全屏层（工具栏「多任务」入口；后台运行的应用在此切换 / 关闭） */
const recentsOpen = ref(false)
const ctxMenu = ref<ShellCtxMenu | null>(null)
const dialog = ref<ShellDialogKind | null>(null)
/** 弹窗关联的应用 id（审批 / 卸载弹窗的目标） */
const dialogAppId = ref<string | null>(null)
/** 退出已确认：宿主正在有界优雅关闭；确认面是进度面，Esc / 返回不得收起 */
const quitInProgress = ref(false)
/** 策略二次确认的资源（授权策略切换弹窗预留） */
const dialogResource = ref<string | null>(null)
/** 主屏 type-to-search 查询串 */
const homeQ = ref('')
/** 待升级 / 待数据恢复确认的外部应用包（选包识别结果；确认 / 取消即清） */
const installTarget = ref<{
  path: string
  pluginId: string
  hasRetainedData: boolean
} | null>(null)

// ==================== 通知（机制面） ====================

const notifs = ref<HostNotif[]>([])
let notifSeq = 100

/**
 * 通知到达脉冲：pushNotif 落一条新通知时自增一次（清除 / 关闭不动它）。
 * 「有新通知」的判定收口在 pushNotif 单点，防滑措施（清除、单条关闭、
 * 面板开合）都不会误触发；消费方（工具栏铃铛）watch 脉冲做提醒动效。
 */
const notifPulse = ref(0)

function pushNotif(
  n: Omit<HostNotif, 'id' | 'mins' | 'sticky'> & { mins?: number; sticky?: boolean },
): void {
  const { mins = 0, sticky = false, ...rest } = n
  notifs.value = [{ id: 'n' + ++notifSeq, mins, sticky, ...rest }, ...notifs.value]
  notifPulse.value++
}

function dismissNotif(id: string): void {
  notifs.value = notifs.value.filter((n) => n.id !== id)
}

/** 清除全部：驻留项（sticky）不动，只清可清除的普通通知 */
function clearNotifs(): void {
  notifs.value = notifs.value.filter((n) => n.sticky)
}

/**
 * 审批通知：从待审批应用动态派生（真实 NeedsApproval 态；批准后自然消失，
 * 无独立生命周期——与「宿主只承载机制面、文案由来源方给出」同口径）
 *
 * 用 computed 缓存：原先每次调用都重新 `.map` 分配对象数组，`notifCountTotal`
 * 与通知面板的 `approvals` 各自调用 → 同一份数据被反复重建。
 */
/**
 * 审批通知：从待审批应用动态派生（真实 NeedsApproval 态；批准后自然消失，
 * 无独立生命周期——与「宿主只承载机制面、文案由来源方给出」同口径）
 */
function approvalNotifs(): HostNotif[] {
  const apps = useShellApps()
  return apps.approvalApps.value.map((app) => ({
    id: 'approval:' + app.id,
    kind: 'info',
    icon: 'shield',
    source: t('shell.notif.hostSource'),
    app: app.id,
    title: t('shell.notif.approval.title'),
    body: t('shell.notif.approval.body', {
      perms: app.permissions.length,
      risks: app.permissions.filter((p) => isHighRisk(p)).length,
    }),
    mins: 0,
    actions: [{ id: 'go', label: t('shell.notif.approval.go') }],
    sticky: true,
  }))
}

/** 铃铛角标 = 通知条数 + 待审批数（审批是真实动作入口，必须可见） */
const notifCountTotal = computed(() => notifCount(notifs.value) + approvalNotifs().length)

// ==================== 面动作（路由驱动 + 真实生命周期） ====================

/**
 * 面 key → 落地路由。
 *
 * 应用卡优先回**上次停在那页**（app 自报，见 appSession）：实例仍在后台运行时
 * 「切回应用」应当续接，而不是每次都把人丢回落地页；没记录过才用落地路由。
 */
function routeOf(key: CardKey): string {
  if (cardKind(key) === 'app') {
    const appId = cardId(key)
    return lastRouteOf(appId) ?? useShellApps().appOf(appId)?.route ?? '/'
  }
  const sys = sysPageOf(cardId(key))
  return sys ? `/sys/${sys.id}` : '/'
}

/** 路由 → 面 key（反向；未知路由回主屏） */
function faceOfRoute(path: string): CardKey | null {
  if (path === '/') return null
  if (path.startsWith('/sys/')) return sysCardKey(path.split('/')[2] ?? '')
  const pluginId = pluginIdOfAppRoute(path)
  return pluginId ? appCardKey(pluginId) : null
}

/**
 * 服务型应用面（L1/L2，`isServiceKind`）不入卡（2026-10-23 裁决，keepalive spec §3.3）：
 * 多任务切换器与「全部关闭」只消费 `cards`，服务型应用不产卡 → 不出现在切换器、
 * 也不会被「全部关闭」误杀；关闭唯一入口 = 应用管理页的「停用」。
 */
function isServiceFace(key: CardKey | null): key is CardKey {
  return !!key && cardKind(key) === 'app' && isServiceKind(useShellApps().appOf(cardId(key))?.kind)
}

/**
 * 某应用当前是否有壳内会话（打开过且未真停用 = 卡片还在）。
 *
 * 主屏绿点的必要条件之一（`state.ts#appDotState`）：角色驱动的后台实例没有卡片，
 * 不算用户打开过，不画绿点；显式自启的应用另由 autostart 放行。
 */
function hasAppSession(appId: string): boolean {
  return cards.value.some((key) => cardKind(key) === 'app' && cardId(key) === appId)
}

/**
 * 运行中应用补齐多任务卡（2026-11-01 用户裁决）
 *
 * 自启动应用（宿主启动即 activated）在本次前端会话里从未「打开过」，`cards` 里没有它
 * → 多任务切换器看不到。卡片的语义从「打开过的面」扩为「打开过的面 ∪ 运行中的应用」
 * （服务型应用仍不产卡，§3.3；系统页卡不受影响）。
 *
 * - **只增不删**：停用由 closeCard / stopAllCards / 应用管理页自己的刷新路径负责；
 * - 追加到 MRU 末尾（不打断用户最近打开的面顺序）；幂等（已有卡不重复）；
 * - 由 `ShellHost` 的清单 watcher 调用：自启动应用在清单首拉后才出现，与路由无关。
 */
function syncRunningCards(): void {
  const apps = useShellApps()
  const carded = new Set(
    cards.value.filter((key) => cardKind(key) === 'app').map((key) => cardId(key)),
  )
  const additions = apps.plugins.value
    .filter(
      (app) =>
        !carded.has(app.id) &&
        (app.state === 'running' || app.state === 'degraded') &&
        !isServiceKind(app.kind),
    )
    .map((app) => appCardKey(app.id))
  if (additions.length > 0) cards.value = [...cards.value, ...additions]
}

/** 进入一个面（MRU 置顶 + 切 card 屏；幂等：重复进入只重排不重复产卡） */
function enterFace(key: CardKey | null): void {
  // 已经离开服务面：服务返回目标随之作废（避免下次从主屏进服务时误回旧面）
  serviceReturnCard.value = null
  if (!key) {
    screen.value = 'home'
    activeCard.value = null
    return
  }
  cards.value = mruActivate(cards.value, key)
  activeCard.value = key
  screen.value = 'card'
  panelOpen.value = false
  quickSettingsOpen.value = false
  recentsOpen.value = false
  ctxMenu.value = null
}

/**
 * 进入服务型应用面：与 enterFace 唯一差异 = 不动 `cards`（不产卡不重排）。
 * 服务型应用回主屏后靠「服务管理」页 / 路由再次进入，不在多任务里切换。
 *
 * 2026-11-20：记录来处面（如「服务管理」系统页卡），返回时回到那里；
 * `openApp` 之后的 `router.push` 会经 `syncFromRoute` 再进一次本函数，
 * 此时 activeCard 已是本服务，不会覆盖来处。
 */
function enterServiceFace(key: CardKey): void {
  if (activeCard.value !== key) serviceReturnCard.value = activeCard.value
  activeCard.value = key
  screen.value = 'card'
  panelOpen.value = false
  quickSettingsOpen.value = false
  recentsOpen.value = false
  ctxMenu.value = null
}

/** 路由变化 → 壳状态同步（ShellHost watch route.path 调用） */
function syncFromRoute(path: string): void {
  currentPath.value = path
  const key = faceOfRoute(path)
  if (isServiceFace(key)) {
    // 服务路由（含 openApp 的 router.push 回环、外部直达）：进全屏但不补卡
    enterServiceFace(key)
    return
  }
  enterFace(key)
}

/**
 * 最近一次应用打开意图的序号。
 *
 * 首次激活可能花几十秒编译 WASM；期间用户可能已经点开别的应用或离开主屏。
 * 激活完成时只有**最后一次意图**可以导航，否则先点 A、等不及点 B，A 编译完
 * 会把用户从 B 抢回 A。
 */
let openIntentSeq = 0
let latestOpenIntentSeq = 0

/**
 * 开应用面：**真实激活**（preauthorize → activate，仅当前会话、不写启动快照）+
 * 产卡 + 进入应用界面路由。失败时按终态分流：NeedsApproval → 审批弹窗；其余 toast 错误。
 * 无宿主运行面的应用（如 ai-chatbox / file-transfer）只激活不产卡——壳诚实呈现
 * 「已运行但无挂载视图」（主屏网格状态 chip 可见）。
 * 服务型应用（L1/L2）激活后进全屏面但**不产卡**（§3.3，见 isServiceFace）。
 *
 * 已在后台运行的应用再点图标 = **续接**：进入它上次停留的页面（app 自报记录），
 * 不重置到落地页——这是「记住运行中应用的状态」的落点。
 *
 * 返回值：true = 已激活（无论有没有挂载面）；false = 应用不存在 / 激活失败
 * （调用方如需 fail-visible 错误，据此自行点名，例：应用调用桥的 `open()`）。
 */
async function openApp(appId: string): Promise<boolean> {
  const apps = useShellApps()
  const app = apps.appOf(appId)
  if (!app) return false

  const seq = ++openIntentSeq
  latestOpenIntentSeq = seq
  const startedPath = getRouter().currentRoute.value.path

  const ok = await apps.activate(appId)
  if (!ok) {
    const failed = apps.appOf(appId)
    if (failed?.state === 'approval') {
      // 未授权激活被审批门禁拒 → 壳审批弹窗（D5：preauthorize → activate →
      // NeedsApproval → plugin_approve → 激活）
      dialog.value = 'approval'
      dialogAppId.value = appId
    }
    // 其余失败已由 useShellApps.runAction → showUserError 统一 toast（ADR 0030），
    // 这里不再二次提示：lastError 是错误码，铺到 toast 上就是给用户看 code
    return false
  }

  // 已激活：若期间有更新的打开意图，或用户主动离开发起面，则安静保留运行态，
  // 不把当前界面切走（激活本身仍完成，主屏 / 多任务可见运行状态）。
  if (latestOpenIntentSeq !== seq || getRouter().currentRoute.value.path !== startedPath) {
    return true
  }

  if (!app.route) {
    // 无宿主运行面：激活成功但无界面可挂载（运行态在主屏网格 chip 可见）
    return true
  }

  // 服务型应用（L1/L2）不入卡：只进全屏面，多任务切换器 / 「全部关闭」都不见它
  if (isServiceKind(app.kind)) {
    enterServiceFace(appCardKey(appId))
  } else {
    enterFace(appCardKey(appId))
  }
  void getRouter().push(lastRouteOf(appId) ?? app.route)
  return true
}

/** 开系统页卡（sub = 二级页段：同一张系统页卡内切子路由，不另产卡，如外观） */
function openSys(pageId: string, sub?: string): void {
  const sys = sysPageOf(pageId)
  if (!sys) return
  enterFace(sysCardKey(pageId))
  void getRouter().push(sub ? `/sys/${pageId}/${sub}` : `/sys/${pageId}`)
}

/**
 * 多任务面板开合（工具栏入口）。
 *
 * 与通知中心 / 快捷设置互斥：三者都是占满视野的浏览面，同时开只会互相遮挡；
 * 打开多任务即收起通知中心、快捷设置与右键菜单。
 */
function toggleRecents(open = !recentsOpen.value): void {
  recentsOpen.value = open
  if (!open) return
  panelOpen.value = false
  quickSettingsOpen.value = false
  ctxMenu.value = null
}

/**
 * 快捷设置面板开合（工具栏入口；与通知中心拆分的独立浏览面）。
 *
 * 与多任务 / 通知中心互斥（同 toggleRecents 口径）；打开时收掉其余浏览面。
 */
function toggleQuickSettings(open = !quickSettingsOpen.value): void {
  quickSettingsOpen.value = open
  if (!open) return
  panelOpen.value = false
  recentsOpen.value = false
  ctxMenu.value = null
}

/** 激活卡片（多任务面板点行）：MRU 置顶 + 切到对应路由（应用续接上次页面） */
function activateCard(key: CardKey): void {
  enterFace(key)
  void getRouter().push(routeOf(key))
}

/**
 * 关卡片：应用卡 = **真停用**（deactivate 成功后才摘面——失败留卡，错误提示由
 * `showUserError` 统一发出，不静默丢运行中实例）；系统页卡 = 只关页面。
 * 关的是当前全屏面 → 切 MRU 次卡路由；移除最后一张卡（无论是否为当前面）
 * 一律回主屏，不把多任务层留在空态。
 *
 * 返回是否真的关掉（true = 卡已摘 / 页已关；false = 停用失败，卡片与运行面保留）。
 * 调用方（stopApp → 服务停止确认弹窗）据此决定是否收起确认面。
 */
async function closeCard(key: CardKey, _silent = false): Promise<boolean> {
  if (cardKind(key) === 'app') {
    const appId = cardId(key)
    const apps = useShellApps()
    const ok = await apps.deactivate(appId)
    if (!ok) {
      // 失败提示已由 showUserError 统一发出（ADR 0030）；lastError 是错误码，不可展示
      return false // 停用失败：卡片与运行面保留（不留「关了还在跑」的假象）
    }
    // 实例已停用 = 用户关掉了这个应用：页面记忆随之作废（下次是全新开始），
    // 否则「关了再开」会莫名其妙跳回上次那页
    forgetAppRoute(appId)
  }
  cards.value = mruRemove(cards.value, key)
  if (cards.value.length === 0) {
    goHome()
    return true
  }
  if (activeCard.value === key) {
    activateCard(cards.value[0])
  }
  return true
}

/** 回主屏（清面态 + 路由回 '/'；后台实例与它们的页面记忆都保留） */
function goHome(): void {
  screen.value = 'home'
  activeCard.value = null
  serviceReturnCard.value = null
  panelOpen.value = false
  quickSettingsOpen.value = false
  recentsOpen.value = false
  ctxMenu.value = null
  homeQ.value = ''
  currentPath.value = '/'
  void getRouter().push('/')
}

/**
 * 返回：覆层按 z 序先收 → 应用内部返回 → 系统页二级页回父页 → 全屏面 → 主屏
 *
 * 应用面先问应用（`AppMountHandle.back`）：应用内部逐页回退，到应用根页面返回
 * false 才由平台退面——桌面等价于移动端系统返回的「应用层在前、平台兜底」分工，
 * 因此「退到应用根页面后再退一次」才是回平台主页面。系统页二级页同理先回父页。
 */
function goBack(): void {
  if (dialog.value) {
    // 退出已确认：宿主正在优雅关闭，Esc / 返回不得收起进度面
    // （与 ShellDialogLayer.close 的 quitting 守卫同一口径）。
    if (quitInProgress.value && dialog.value === 'exit') return
    dialog.value = null
    return
  }
  if (ctxMenu.value) {
    ctxMenu.value = null
    return
  }
  if (panelOpen.value) {
    panelOpen.value = false
    return
  }
  if (quickSettingsOpen.value) {
    quickSettingsOpen.value = false
    return
  }
  if (recentsOpen.value) {
    recentsOpen.value = false
    return
  }
  if (screen.value !== 'home') {
    const face = activeCard.value
    // 应用内返回优先：应用自己决定「什么算上一页」（内部路由 / 应用内浮层）。
    // 应用未实现 back 或已在根页面 → false，继续走平台兜底。
    if (face && cardKind(face) === 'app' && appSurfaces.back(cardId(face))) return

    // 系统页二级页：先回父页（与 ShellCardScreen 页头返回按钮同一判据）
    const parentRoute = sysParentRouteOf(currentPath.value)
    if (face && cardKind(face) === 'sys' && parentRoute) {
      void getRouter().push(parentRoute)
      return
    }

    // 服务面不产卡：返回到进入服务前的面（2026-11-20 用户裁决，如「服务管理」系统页），
    // 而不是一律回主屏；从主屏进入服务时来处为空 → 仍回主屏。
    if (isServiceFace(activeCard.value) && serviceReturnCard.value) {
      const target = serviceReturnCard.value
      serviceReturnCard.value = null
      if (isServiceFace(target)) {
        // 服务 → 服务：直接回上一个服务面，不叠出往返栈
        enterServiceFace(target)
        serviceReturnCard.value = null
        void getRouter().push(routeOf(target))
      } else {
        activateCard(target)
      }
      return
    }
    goHome()
  }
}

/**
 * 是否有可返回的目标（工具栏返回键 / 悬浮导航返回的可用判据）
 *
 * 与 `goBack` 的消费序同源：覆层按 z 序 → 应用内部返回 / 系统页父页 → 全屏面 → 主屏。
 * 放在这里而不是各组件各写一份，免得两处判据漂移成「按钮亮着却说没东西可退」。
 *
 * 全屏面（含应用面）恒为 true：应用内已到根页面时，返回仍会把用户带回平台主屏——
 * 平台兜底始终是最后一级，按钮不会因为在应用根页面就变成死键。
 */
const canGoBack = computed(() => {
  // 退出已确认（宿主正在优雅关闭）：`goBack` 对该确认面是 no-op（见其守卫），
  // 判据必须同步为 false，否则返回键亮着却点不动。
  if (quitInProgress.value && dialog.value === 'exit') return false
  return (
    dialog.value !== null ||
    ctxMenu.value !== null ||
    panelOpen.value ||
    quickSettingsOpen.value ||
    recentsOpen.value ||
    screen.value !== 'home'
  )
})

/**
 * 全部关闭：一键清场——每个应用卡真停用（失败保留该卡并 toast），系统页卡直关；
 * 全部成功后回主屏 + 落一条事件通知。
 *
 * **为什么单飞（2026-12-06 实机问题）**：多任务层「全部关闭」没有跨实例的进行中
 * 守卫时，快速连点会并发跑两批停用——日志表现为同一应用被两条命令线程同时
 * `plugin_deactivate`，第二批在第一批已经撤销权限后继续触发 guest 清理，
 * 卡片列表被两批结果互相覆盖，用户看到「点一次没反应，点第二次才关掉」。
 * 进行中句柄放在模块级（`useShellState` 单例），第二次点击直接复用同一 Promise。
 *
 * **为什么逐张摘卡**：N 个应用串行停用要等 N 次 IPC + 一次清单刷新，期间卡片
 * 一直可见，同样会被读成「没关掉」。每张成功停用后立即从 cards 移除（失败保留），
 * 视觉与真实状态同拍；最后统一刷一次清单、收口事件通知与回主屏。
 */
let stopAllPromise: Promise<void> | null = null

async function stopAllCardsInner(): Promise<void> {
  const keys = [...cards.value]
  if (!keys.length) return
  const apps = useShellApps()
  let closedCount = 0
  let stoppedAny = false
  const closedKeys = new Set<CardKey>()
  try {
    for (const key of keys) {
      // 迭代期间被单关 / 别的收口路径摘掉的卡：不重复停用
      if (!cards.value.includes(key)) continue
      if (cardKind(key) === 'sys') {
        closedCount += 1
        closedKeys.add(key)
        cards.value = mruRemove(cards.value, key)
        continue
      }
      const appId = cardId(key)
      const ok = await apps.deactivate(appId, { refresh: false })
      stoppedAny = true
      if (ok) {
        closedCount += 1
        closedKeys.add(key)
        // 实例停用 = 应用被关掉：页面记忆随之作废
        forgetAppRoute(appId)
        cards.value = mruRemove(cards.value, key)
      }
    }
  } finally {
    if (stoppedAny) await apps.refresh()
    // 清单 watcher（syncRunningCards，「只增不删」）可能在 refresh 后按旧状态把
    // 刚停用的卡补回：等 Vue 调度落地后，以本次真实关闭结果做最终收口。
    await nextTick()
    if (closedKeys.size > 0) {
      cards.value = cards.value.filter((key) => !closedKeys.has(key))
    }
    if (closedCount > 0) {
      pushNotif({
        kind: 'event',
        icon: 'layers',
        source: t('shell.notif.hostSource'),
        title: t('shell.notif.closeAll.title', { count: closedCount }),
        body: t('shell.notif.closeAll.body'),
      })
      toast.success(t('shell.notif.closeAll.toast', { count: closedCount }))
    }
    if (!cards.value.length) goHome()
  }
}

/** 全部关闭（单飞：进行中重复调用复用同一 Promise，不产生第二批停用命令） */
function stopAllCards(): Promise<void> {
  if (stopAllPromise) return stopAllPromise
  const pending = stopAllCardsInner().finally(() => {
    if (stopAllPromise === pending) stopAllPromise = null
  })
  stopAllPromise = pending
  return pending
}

/** 卡片标题（应用卡取应用名；系统页卡取系统页名） */
function cardTitleOf(key: CardKey): string {
  if (cardKind(key) === 'app') {
    return useShellApps().appOf(cardId(key))?.name ?? cardId(key)
  }
  const sys = sysPageOf(cardId(key))
  return sys ? t(sys.nameKey) : cardId(key)
}

// ==================== 审批 / 停用动作（真实生命周期；ShellDialogLayer / ContextMenu 消费） ====================

/**
 * 批准并启动（审批弹窗确认动作）：整单批准 → 激活 → 挂载运行面。
 * 批准成功后审批通知随派生源消失（无独立生命周期）。
 */
async function approveAndStart(appId: string): Promise<boolean> {
  const apps = useShellApps()
  const ok = await apps.approve(appId)
  if (!ok) {
    // 失败文案由 useShellApps → showUserError 统一发出（ADR 0030）；lastError 是错误码
    return false
  }
  dialog.value = null
  dialogAppId.value = null
  toast.success(t('shell.dialog.approval.success', { name: apps.appOf(appId)?.name ?? appId }))
  await openApp(appId)
  return true
}

/**
 * 停用应用（真实动作：deactivate 真停用 + 摘运行面）。
 *
 * 返回真实结果——true = 实例已停；false = 实例仍在运行（卡片 / 服务保留；
 * 错误提示由 showUserError 统一发出，ADR 0030）。服务停止确认弹窗
 * （ShellDialogLayer stop-service 分支）据此决定是否收起。
 */
async function stopApp(appId: string): Promise<boolean> {
  const key = appCardKey(appId)
  if (cards.value.includes(key)) {
    return closeCard(key)
  }
  // 无卡运行（后台运行但未产卡 / 服务型应用不入卡）：直接真停用
  const apps = useShellApps()
  const ok = await apps.deactivate(appId)
  if (ok) {
    forgetAppRoute(appId)
  }
  return ok
}

/** 卸载应用（`keepData` = 保留应用数据；确认面由 ShellDialogLayer uninstall 分支呈现） */
async function uninstallApp(appId: string, keepData = false): Promise<void> {
  const apps = useShellApps()
  const ok = await apps.uninstall(appId, keepData)
  dialog.value = null
  dialogAppId.value = null
  if (ok) {
    forgetAppRoute(appId)
    // 同停用：应用没了，它的运行面不能留在栈里（否则返回时只剩「应用不存在」）
    cards.value = mruRemove(cards.value, appCardKey(appId))
    if (activeCard.value === appCardKey(appId)) {
      if (cards.value.length) activateCard(cards.value[0])
      else goHome()
    }
    const app = apps.appOf(appId)
    toast.success(t('shell.dialog.uninstall.success', { name: app?.name ?? appId }))
  }
  // 失败提示由 showUserError 统一发出（ADR 0030）；此处只负责关闭弹窗与摘卡
}

// ==================== 外部应用包安装（宿主装配面） ====================

/**
 * 安装外部 wasm 应用：选包（原生对话框，Rust 侧顺带 peek 应用 id）→ 按注册表
 * 现状裁决——新 id 直接安装；同 id 已装且可升级（user-installed、未运行）进
 * 就地升级确认（升级保数据，安装清数据，两条语义不混用）；内置应用 / 运行中
 * fail-visible 先行拦截（后端同判据兜底，前端拦截只为给出准确文案）。
 *
 * 新 id 若留有 keep-data 卸载的旧数据，先弹「是否恢复旧应用数据」（默认不恢复）——
 * 两态都走正式安装；恢复把私有库 + KV 带进新装，不恢复则丢弃。
 * 用户取消选包 = 无事发生；安装/识别失败由 showUserError 统一提示。
 */
async function installApp(): Promise<void> {
  const apps = useShellApps()
  let picked: { path: string; pluginId: string; hasRetainedData: boolean } | null
  try {
    picked = (await invoke('plugin_pick_app_package')) as {
      path: string
      pluginId: string
      hasRetainedData: boolean
    } | null
  } catch (e) {
    showUserError(e)
    return
  }
  if (!picked) return
  const existing = apps.appOf(picked.pluginId)
  if (!existing) {
    if (picked.hasRetainedData) {
      installTarget.value = picked
      dialogAppId.value = picked.pluginId
      dialog.value = 'install-restore-data'
      return
    }
    const ok = await apps.installFromZip(picked.path, false)
    if (ok) {
      toast.success(
        t('shell.dialog.install.success', {
          name: apps.appOf(picked.pluginId)?.name ?? picked.pluginId,
        }),
      )
    }
    return
  }
  if (existing.source !== 'user-installed') {
    toast.error(t('errors.shell.install.builtinConflict', { name: existing.name }))
    return
  }
  if (existing.state === 'running' || existing.state === 'degraded') {
    toast.error(t('errors.shell.install.runningConflict', { name: existing.name }))
    return
  }
  installTarget.value = picked
  dialog.value = 'install-upgrade'
  dialogAppId.value = picked.pluginId
}

/**
 * 就地升级确认（ShellDialogLayer install-upgrade 分支）：升级保数据（插件存储 /
 * 授权记录保留，仅换代码）。失败保留确认面供重试（同 stop-service 口径），
 * 错误提示由 showUserError 统一发出。
 */
async function confirmInstallUpgrade(): Promise<void> {
  const target = installTarget.value
  if (!target) return
  const apps = useShellApps()
  const ok = await apps.installFromZip(target.path, true)
  if (ok) {
    dialog.value = null
    dialogAppId.value = null
    installTarget.value = null
    toast.success(
      t('shell.dialog.install.upgradeSuccess', {
        name: apps.appOf(target.pluginId)?.name ?? target.pluginId,
      }),
    )
  }
}

/**
 * 旧数据恢复确认（ShellDialogLayer install-restore-data 分支）：两者都是 fresh
 * install，唯一差异是 `restore`——false（默认）丢弃旧私有库 + KV，true 保留。
 * 失败保留确认面供重试，错误提示由 showUserError 统一发出。
 */
async function confirmInstallRestoreData(restore: boolean): Promise<void> {
  const target = installTarget.value
  if (!target) return
  const apps = useShellApps()
  const ok = await apps.installFromZip(target.path, false, restore)
  if (ok) {
    dialog.value = null
    dialogAppId.value = null
    installTarget.value = null
    toast.success(
      t('shell.dialog.install.success', {
        name: apps.appOf(target.pluginId)?.name ?? target.pluginId,
      }),
    )
  }
}

/**
 * 壳状态单例（模块级：所有状态本身已是模块级 ref / 函数，返回对象也固定一份——
 * 30+ 处组件 setup / composable 各调一次时不再每次新建字面量，也避免下游把
 * 「一次调用」误当「一份独立状态」）。
 */
const shellState = {
  screen,
  cards,
  activeCard,
  syncRunningCards,
  hasAppSession,
  panelOpen,
  quickSettingsOpen,
  toggleQuickSettings,
  recentsOpen,
  toggleRecents,
  ctxMenu,
  dialog,
  dialogAppId,
  dialogResource,
  quitInProgress,
  homeQ,
  notifs,
  notifPulse,
  notifCountTotal,
  pushNotif,
  dismissNotif,
  clearNotifs,
  approvalNotifs,
  openApp,
  openSys,
  activateCard,
  closeCard,
  goHome,
  goBack,
  canGoBack,
  stopAllCards,
  approveAndStart,
  stopApp,
  uninstallApp,
  installTarget,
  installApp,
  confirmInstallUpgrade,
  confirmInstallRestoreData,
  cardTitleOf,
  syncFromRoute,
  routeOf,
}

export function useShellState() {
  return shellState
}
