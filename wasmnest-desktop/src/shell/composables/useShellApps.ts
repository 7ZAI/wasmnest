/**
 * 壳应用面（注册表投影 + 生命周期动作收口）
 *
 * 2026-10-17 lifecycle-sync 改造后：**静态面目录改为注册表投影**——应用清单经
 * `plugin_list_with_prefs` 真通道从宿主拉取（注册表 + enabled/autostart 偏好同位，
 * 一次 IPC），每个应用卡片的运行态 /
 * 待审批 / 错误都来自真实 `PluginState`；「打开 / 关闭 / 审批 / 卸载 / 启用 /
 * 自启」动作经宿主命令面驱动真实生命周期（D2/D3）。
 *
 * 归属（AGENTS §5.1）：这里只有「注册表投影 + 动作的机械转发」，无业务编排；
 * 动作的成功/失败口径只有一份实现（状态回写 + lastError 暴露），组件只调动作。
 *
 * 与移动端壳 `useShellApps`（launch/stop/approve/remove 动作收口）同构：
 * - 打开 = preauthorize → activate（真激活，仅当前会话；跨启动只认 autostart 偏好）
 * - 关闭 = deactivate（**真停用**：guest deactivate + 权限撤销 + 总线退订 +
 *   store 随实例回收——wasm-core 机制，见宿主 lifecycle.rs 头注释）
 * - 审批 = approve（整单批准 + 内容哈希钉扎）
 * - 卸载 = uninstall（停用 → 丢私有库 → 删目录 → 清存储）
 * - 启用 = set_enabled（**主屏入口可见性**，2026-10-21 用户裁决：缺省可见，false =
 *   主屏 / 搜索隐藏入口；不触发启停、不停止已运行实例——宿主 lifecycle.rs 头注释）
 * - 自启 = set_autostart（只改持久化偏好，boot 装配生效，与启用解耦）
 */
import { computed, ref, watch } from 'vue'
import { invoke } from '@/utils/invoke'
import { logger } from '@/utils/frontendLogger'
import { ensureHostCredential, invalidateChannelToken } from '@/utils/appCommands'
import { HOST_INTERNAL_CODE, parseInvokeError, showUserError } from '@/utils/userError'
import { toneOf, type AppTone } from './state'
import { invalidateManifestFacets } from './manifestFacets'
import {
  currentHostLocale,
  hostFallbackLocale,
  resolveLocalizedName,
} from './appDisplayName'
import type { AppDisplayState } from '../types'
import type { GlobalEntryContribution } from '@binblink/wasmnest-plugin-sdk-desktop'

/**
 * 宿主 `plugin_list_loaded` 返回的插件信息形状（与 wasm-core `HostPluginInfo`
 * serde camelCase 逐字段对应；state 为 `{state, error?}` 标签形状）
 */
export interface HostPluginInfo {
  id: string
  name: string
  /** 本地化展示名（manifest `nameI18n`；缺省 = 未声明） */
  nameI18n?: Record<string, string>
  version: string
  description: string
  author: string
  main: string
  pluginType: string
  /** 装配角色（manifest `type`；business-app / internal-business / basic-service） */
  kind?: string
  rustLibrary: string
  permissions: string[]
  state: { state: string; error?: string }
  extensionPath: string
  contributes: unknown
  icon?: string
  source: string
  sizeBytes?: number
  installedAt?: number | null
  /** manifest `update` 段（缺省 = 不参与更新检查） */
  update?: PluginUpdateDecl
}

/** manifest `update` 段（应用更新源声明；与 wasm-core `PluginUpdateDecl` 同形） */
export interface PluginUpdateDecl {
  provider?: 'github-release'
  repo?: string
  tagPrefix?: string
  slug?: string
}

/**
 * 宿主壳清单条目：`plugin_list_with_prefs` 的返回形状
 *
 * = 插件字段平铺（与 `HostPluginInfo` 同形）+ 本次装配的两个偏好。偏好由宿主
 * 编排层在进程内合并（真源 = 系统分区 `plugin.enabled.*` / `plugin.autostart.*`），
 * 壳一次 IPC 取齐——逐应用两条命令在随包 6 应用时是 1+12 次串行往返。
 */
export interface HostShellPluginInfo extends HostPluginInfo {
  /** 主屏入口可见性偏好（缺省 true） */
  enabled: boolean
  /** 启动时自动激活偏好（缺省按装配角色：L1/L2 开、L3 关） */
  autostart: boolean
}

/** 壳主屏的业务应用条目（注册表投影；id = pluginId，宿主 manifest 单一事实源） */
export interface ShellAppEntry {
  /** 壳内面键（app:<id> 的 id 段 = pluginId；改名随 manifest 走，不碎卡） */
  id: string
  /** 宿主装配的应用 id（manifest 真源） */
  pluginId: string
  /** 显示名（按当前语言解析 `nameI18n`，回退 manifest.name） */
  name: string
  /** 本地化展示名原文（manifest `nameI18n`；语言切换重解析用） */
  nameI18n?: Record<string, string>
  version: string
  description?: string
  /**
   * 回退图标名（ShellIcon glyph；应用自带图标加载不出来时用）
   *
   * 应用图标真源 = 应用包自带的 `manifest.icon` 文件（见 `appIcons.ts`），这里只是
   * 降级兜底——故为机制哈希而非产品映射。
   */
  icon: string
  /** manifest 声明的图标文件名（`icon.svg` 等；缺省 = 未声明，走约定文件名） */
  iconFile?: string
  /** 图标色调档（机制哈希；仅回退 glyph 形态使用） */
  tone: AppTone
  /** 壳展示态（真实 PluginState 归并） */
  state: AppDisplayState
  /** 原始 PluginState 字符串（详情/排障用） */
  pluginState: string
  /** 装配角色（manifest `type`）：L1/L2 = 系统服务，L3 = 业务应用；缺省视为 L3 */
  kind?: string
  /** 错误详情（state=error 时非空） */
  error?: string
  /** 来源：builtin / scanned / wasm / user-installed */
  source: string
  /** manifest `update` 段（缺省 = 不参与更新检查） */
  update?: PluginUpdateDecl
  sizeBytes?: number
  permissions: string[]
  /** 主屏入口可见性偏好（缺省 true；false = 用户停用 → 主屏 / 搜索隐藏入口，真源 = 宿主 lifecycle.rs） */
  enabled: boolean
  /** 启动时自动激活偏好（缺省 false；boot 装配真源，与启用解耦） */
  autostart: boolean
  /** 宿主挂载运行面的落地路由（有前端界面的应用在 SURFACE_ROUTES 登记；无界面应用缺省 = 无挂载面） */
  route?: string
  /** 全局入口声明（contributes.globalEntries；仅 ui:globalEntry 权限门控的应用渲染） */
  globalEntries?: GlobalEntryContribution[]
}

/**
 * 宿主挂载运行面路由表（桌面 UI 宿主修正 2026-10-17）：应用前端由壳经挂载槽承载
 * 其独立构建的前端整包（机制 B，非贡献面）。每个有前端界面的挂载包都在此登记
 * （随包 10 个：bedcode / file-transfer / monitor / auth-center / net-config /
 * lanbitou / news / speech / vision / assistant；另保留 ai-chatbox 的 /chat——该应用不随
 * 宿主安装包分发，保留为 apps 开发范例，但用户已安装 / 手动构建的包仍需可运行；
 * agent-hub 已并入
 * bedcode 的 Agent 管理域）；`auth-center` / `net-config` / `monitor` / `speech` /
 * `vision` / `assistant` 住应用仓 `servers/` 分组（服务型 wasm）；无前端界面的应用无挂载路由。
 * registerSurface 契约为多应用扩展预留（防回接锁保持）。
 *
 * 插件 id 家族随 ADR 0056 全改 `com.wasmnest`（bedcode 应用豁免仅显示名 / rust
 * lib 名 / 目录 slug 三件，id 不在豁免内）——此处用改名后的终态 id；产物目录
 * 由构建脚本按 `PLUGIN_ID` 同步重建。
 */
export const TERMINAL_PLUGIN_ID = 'com.wasmnest.bedcode'
export const AI_CHATBOX_PLUGIN_ID = 'com.wasmnest.ai-chatbox'
/** 延迟基准（应用仓开发范例 / 测量仪器，不随宿主安装包分发；ai-chatbox 同款保留面） */
export const LATENCY_BENCH_PLUGIN_ID = 'com.wasmnest.latency-bench'
export const FILE_TRANSFER_PLUGIN_ID = 'com.wasmnest.file-transfer'
export const MONITOR_PLUGIN_ID = 'com.wasmnest.monitor'
/** 认证中心（服务型 wasm：L1 基础服务 / L2 内部业务，随宿主分发；应用仓 `servers/auth-center`） */
export const AUTH_CENTER_PLUGIN_ID = 'com.wasmnest.auth-center'
/** 网络配置中心（服务型 wasm：L2 内部业务；应用仓 `servers/net-config`，T18） */
export const NET_CONFIG_PLUGIN_ID = 'com.wasmnest.net-config'
/** 烂笔头（Markdown 记事本；应用仓 `apps/lanbitou`） */
export const LANBITOU_PLUGIN_ID = 'com.wasmnest.lanbitou'
/** 新闻聚合（今日 / 圈子 / 实时；应用仓 `apps/news`） */
export const NEWS_PLUGIN_ID = 'com.wasmnest.news'
/** 语音识别服务（服务型 wasm：L2 内部业务；应用仓 `servers/speech`，识别全部走远端供应商） */
export const SPEECH_PLUGIN_ID = 'com.wasmnest.speech'
/** 图像识别服务（服务型 wasm：L2 内部业务；应用仓 `servers/vision`，本地 Ollama 与国内 VLM 供应商调度） */
export const VISION_PLUGIN_ID = 'com.wasmnest.vision'
/** Nest 助手（服务型 wasm：L2 内部业务；应用仓 `servers/assistant`，对话 / 记忆 / 应用调度） */
export const ASSISTANT_PLUGIN_ID = 'com.wasmnest.assistant'

/**
 * 宿主挂载运行面路由表（桌面 UI 宿主修正 2026-10-17）：每个有前端界面的 wasm
 * app 都是**独立应用**，由壳经挂载槽装载其独立构建的前端整包（机制 B，非贡献面）。
 *
 * `landing` = 主屏点卡后落地的默认路由；`prefixes` = 该 app 在宿主 history 路由表
 * 里的路由前缀集（宿主 router 逐条声明 → AppMountSlot）。bedcode 保持既有路径
 * 与深链语义（/terminal-window/:id 独立窗口）；其余应用单面单路由（服务型
 * auth-center / monitor 同样走挂载槽）。
 *
 * 插件 id 家族随 ADR 0056 全改 `com.wasmnest`；产物目录由构建脚本按 `PLUGIN_ID`
 * 同步重建。
 */
export const SURFACE_ROUTES: Readonly<Record<string, string>> = {
  [TERMINAL_PLUGIN_ID]: '/sessions',
  [AI_CHATBOX_PLUGIN_ID]: '/chat',
  [LATENCY_BENCH_PLUGIN_ID]: '/bench',
  [FILE_TRANSFER_PLUGIN_ID]: '/transfer',
  [MONITOR_PLUGIN_ID]: '/monitor',
  [AUTH_CENTER_PLUGIN_ID]: '/auth',
  [NET_CONFIG_PLUGIN_ID]: '/network',
  [LANBITOU_PLUGIN_ID]: '/notes',
  [NEWS_PLUGIN_ID]: '/news',
  [SPEECH_PLUGIN_ID]: '/speech',
  [VISION_PLUGIN_ID]: '/vision',
  [ASSISTANT_PLUGIN_ID]: '/nest',
}

/** 每 app 的路由前缀集（pluginIdOfAppRoute 反向映射用） */
const APP_ROUTE_PREFIXES: Readonly<Record<string, string[]>> = {
  [TERMINAL_PLUGIN_ID]: [
    '/pairing',
    '/sessions',
    '/projects',
    '/tasks',
    '/settings',
    '/server',
    '/history',
    '/terminal-window',
    '/agents',
    '/orchestrations',
  ],
  [AI_CHATBOX_PLUGIN_ID]: ['/chat'],
  [LATENCY_BENCH_PLUGIN_ID]: ['/bench'],
  [FILE_TRANSFER_PLUGIN_ID]: ['/transfer'],
  [MONITOR_PLUGIN_ID]: ['/monitor'],
  [AUTH_CENTER_PLUGIN_ID]: ['/auth'],
  [NET_CONFIG_PLUGIN_ID]: ['/network'],
  [LANBITOU_PLUGIN_ID]: ['/notes'],
  [NEWS_PLUGIN_ID]: ['/news'],
  [SPEECH_PLUGIN_ID]: ['/speech'],
  [VISION_PLUGIN_ID]: ['/vision'],
  [ASSISTANT_PLUGIN_ID]: ['/nest'],
}

/** 应用 id（= pluginId）→ 挂载路由（landing）；无运行面的应用返回 undefined */
export function routeOfApp(pluginId: string): string | undefined {
  return SURFACE_ROUTES[pluginId]
}

/** 应用路由 → 属主 pluginId（faceOfRoute 反向映射用；无属主返回 undefined） */
export function pluginIdOfAppRoute(path: string): string | undefined {
  for (const [pluginId, prefixes] of Object.entries(APP_ROUTE_PREFIXES)) {
    if (prefixes.some((p) => path === p || path.startsWith(`${p}/`))) return pluginId
  }
  return undefined
}

/** 装配角色是否为系统服务（L1 基础服务 / L2 内部业务） */
export function isServiceKind(kind?: string): boolean {
  return kind === 'basic-service' || kind === 'internal-business'
}

/** PluginState 字符串 → 壳展示态（AppDisplayState 五档） */
export function mapDisplayState(pluginState: string): AppDisplayState {
  switch (pluginState) {
    case 'activated':
      return 'running'
    case 'degraded':
      // 实例活着（命令可用）但启动初始化未完成：桌面保留独立「降级」档
      return 'degraded'
    case 'needsApproval':
      return 'approval'
    case 'error':
      return 'error'
    case 'activating':
      // 激活进行中：后端未给终态，按未启动呈现，刷新后自愈
      return 'dormant'
    case 'loaded':
    case 'deactivated':
    default:
      return 'dormant'
  }
}

/** 回退图标名（机制哈希自 pluginId，非产品映射；正常路径用应用自带图标） */
function shellIconForApp(pluginId: string): string {
  const SET = ['terminal', 'ai', 'transfer', 'hub', 'folder', 'bolt']
  let h = 0
  for (let i = 0; i < pluginId.length; i++) h = (h * 31 + pluginId.charCodeAt(i)) >>> 0
  return SET[h % SET.length]
}

/** 解析 contributes.globalEntries（防御性：contributes 可能不是对象） */
function parseGlobalEntries(contributes: unknown): GlobalEntryContribution[] {
  if (!contributes || typeof contributes !== 'object') return []
  const entries = (contributes as { globalEntries?: unknown }).globalEntries
  if (!Array.isArray(entries)) return []
  return entries.filter(
    (e): e is GlobalEntryContribution =>
      e !== null && typeof e === 'object' && typeof (e as GlobalEntryContribution).id === 'string',
  )
}

/** 注册表投影：HostShellPluginInfo → ShellAppEntry（偏好随清单同位返回） */
function toEntry(info: HostPluginInfo, enabled: boolean, autostart: boolean): ShellAppEntry {
  return {
    id: info.id,
    pluginId: info.id,
    name: resolveLocalizedName(
      info.nameI18n,
      info.name,
      currentHostLocale(),
      hostFallbackLocale(),
    ),
    nameI18n: info.nameI18n,
    version: info.version,
    description: info.description || undefined,
    icon: shellIconForApp(info.id),
    iconFile: typeof info.icon === 'string' && info.icon.trim() !== '' ? info.icon : undefined,
    tone: toneOf(info.id),
    state: mapDisplayState(info.state.state),
    pluginState: info.state.state,
    kind: info.kind,
    error: info.state.error,
    source: info.source,
    update: info.update,
    sizeBytes: typeof info.sizeBytes === 'number' ? info.sizeBytes : undefined,
    permissions: info.permissions ?? [],
    enabled,
    autostart,
    route: routeOfApp(info.id),
    globalEntries: parseGlobalEntries(info.contributes),
  }
}

const plugins = ref<ShellAppEntry[]>([])
/** 最近一次清单原文：语言切换只需重投影，不再走 IPC */
let rawInfos: HostShellPluginInfo[] = []

/** 清单原文 → 壳投影（展示名按当前语言解析） */
function project(): void {
  plugins.value = rawInfos.map((info) =>
    toEntry(info, info.enabled !== false, info.autostart === true),
  )
}

// 语言切换：应用清单原文不变，仅重新解析展示名（低频动作，不重拉 IPC）
watch(currentHostLocale, () => {
  if (rawInfos.length > 0) project()
})

const loading = ref(false)
/** 是否已首次拉取落地（false = 还在拉，UI 出加载态而非空态） */
const listReady = ref(false)
/** 正在切换的应用 id（动作进行中禁用重复点击） */
const busyId = ref<string | null>(null)
/**
 * 正在激活的应用 id（跨入口单飞的事实来源）。
 *
 * 首次激活可能仍在编译 WASM，而宿主对 `Activating` 状态的重复 `plugin_activate`
 * 会幂等短路（立即返回 Ok）。若每次点击都发命令，调用方会误以为激活已完成并
 * 进入挂载面；后台 transport 租约也会在端点尚未登记时打出误导性警告。
 * 这里按 appId 合流在途请求：同一应用只发一轮 preauthorize → activate。
 */
const activatingIds = ref<string[]>([])
/** 激活中集合（`isActivating` O(1) 查找；由 activatingIds 派生） */
const activatingSet = computed<ReadonlySet<string>>(() => new Set(activatingIds.value))
const activationRuns = new Map<string, Promise<boolean>>()
/** 外部应用包安装/升级进行中（安装无属主应用，不占 busyId；安装入口据此禁用） */
const installing = ref(false)
/**
 * 最近一次动作的错误**码**（ADR 0030 信封 `code`，成功清空）。
 *
 * 只做分支判据（如「激活失败后终态是否 NeedsApproval」），**不作展示**：用户可见
 * 文案统一由 `showUserError` 走 `errors.<code>` 模板发出。此前这里是错误原文，配合
 * `String(e)` 把 Tauri 的 `{code, request_id}` 信封渲染成 `[object Object]`。
 */
const lastError = ref<string | null>(null)

/** 注册表投影：id → 条目（`appOf` O(1) 查找；随 plugins 重投影刷新） */
const appById = computed<ReadonlyMap<string, ShellAppEntry>>(
  () => new Map(plugins.value.map((a) => [a.id, a])),
)

function appOf(id: string): ShellAppEntry | undefined {
  return appById.value.get(id)
}

/** 在途清单请求（single-flight；并发入口共享同一次往返，且调用方都拿到真实结果） */
let inflight: Promise<boolean> | null = null

/** 退避等待（首拉重试用；不做动画/渲染假设，纯定时器） */
function sleep(ms: number): Promise<void> {
  return new Promise<void>((resolve) => setTimeout(resolve, ms))
}

/** 拉一次清单（不重试；返回是否成功——重试策略只归 {@link load}，动作后的刷新不重放） */
async function fetchOnce(): Promise<boolean> {
  loading.value = true
  try {
    // 清单与偏好一次取齐（宿主 `plugin_list_with_prefs`；偏好缺省取向仍归后端：
    // enabled 缺省可见 / autostart 按装配角色）。字段缺失按各 key 的保守取向容错
    // （enabled 可见 / autostart 关），不影响清单投影。
    rawInfos = (await invoke('plugin_list_with_prefs')) as HostShellPluginInfo[]
    project()
    // 刷新不清 lastError：动作的成功路径在调用 refresh 之前已清空错误；
    // 若刷新本身失败（清单拉取断链），由下方 catch 写入——不互相覆盖
    return true
  } catch (e) {
    // 清单拉取断链：只落错误码 + 日志（不 toast——主屏会停在「无应用」态，
    // 再弹一条提示只会重复暴露同一次失败）
    logger.error('[Shell] app registry projection failed', e)
    lastError.value = parseInvokeError(e).code
    return false
  } finally {
    loading.value = false
    // 无论成败都算「已尝试过」：否则拉取持续失败时主屏永远停在加载态
    listReady.value = true
  }
}

/**
 * 拉取注册表 + 偏好（单飞）
 *
 * 旧实现是「`loading` 为真就静默 return」：并发入口（壳首屏 + 装配结束事件 + 动作
 * 收尾）里后来者会拿到一个**已经 resolve 但没有数据**的 Promise，把「还没拉到」误当
 * 「拉到了」。这里改为共享同一个在途 Promise，调用方一律等真实结果。
 */
async function refreshOnce(): Promise<boolean> {
  if (inflight) return inflight
  const pending = fetchOnce()
  inflight = pending
  try {
    return await pending
  } finally {
    if (inflight === pending) inflight = null
  }
}

/** 动作后的清单刷新（失败已由 {@link fetchOnce} 落 `lastError` + 日志，这里不重试） */
async function refresh(): Promise<void> {
  await refreshOnce()
}

/** 首拉重试窗口（毫秒）：覆盖「装配门上限放行后 state 才托管」这类竞态 */
const LOAD_RETRY_WINDOW_MS = 30_000
/** 首拉重试的起始退避（毫秒；指数增长到 {@link LOAD_RETRY_MAX_MS}） */
const LOAD_RETRY_BASE_MS = 400
/** 首拉重试的退避上限（毫秒） */
const LOAD_RETRY_MAX_MS = 3_000
/** 拉取成功但清单为空的额外复检次数（随包应用恒非空；空 = 异常，快速复检即可） */
const LOAD_EMPTY_RECHECK = 3

/**
 * 首拉重试的时序参数（毫秒）。
 *
 * 默认值即生产口径；**只有单测**会传更小的值把时序压到毫秒级（不在业务代码里改，
 * 也不做成模块级可变状态——避免测试之间互相污染）。
 */
export interface LoadRetryTiming {
  /** 重试窗口：超时即停止重试并留痕 */
  windowMs?: number
  /** 起始退避 */
  baseMs?: number
  /** 退避上限 */
  maxMs?: number
}

/**
 * 首拉（幂等；刷新用 refresh）
 *
 * 为什么带重试：宿主装配在后台线程里，`host_ready` 门只是**一次性**等待点。门因上限
 * 放行、或首拉恰好撞上「state 未托管」时，一次失败就把主屏钉在「无应用」——用户只有
 * 再去安装 / 停用一个应用才会触发刷新（2026-12-07 Windows 实测：装完首启主屏空白，
 * 再装一个应用后随包应用全部出现）。这里在有限窗口内重试，把这条路径变成自愈；
 * 装配结束事件（`host://assembly-settled`）是窗口之外的兜底。
 */
async function load(timing: LoadRetryTiming = {}): Promise<void> {
  if (listReady.value && plugins.value.length > 0) return
  const windowMs = timing.windowMs ?? LOAD_RETRY_WINDOW_MS
  const maxMs = timing.maxMs ?? LOAD_RETRY_MAX_MS
  const deadline = Date.now() + windowMs
  let delay = timing.baseMs ?? LOAD_RETRY_BASE_MS
  let emptyRechecks = 0

  for (;;) {
    const ok = await refreshOnce()
    if (ok && plugins.value.length > 0) return
    if (ok) {
      // 成功但空清单：宿主扫描到 0 个应用（插件目录缺失 / 装配失败后 state 已托管）。
      // 不无限重试，几次复检足够区分「瞬时竞态」与「真的没有」。
      emptyRechecks += 1
      if (emptyRechecks >= LOAD_EMPTY_RECHECK) {
        logger.error(
          `[Shell] app registry is empty after ${emptyRechecks} fetch(es) — 检查插件目录与宿主装配日志（runtime.log）`,
        )
        return
      }
    } else if (Date.now() >= deadline) {
      logger.error(
        `[Shell] app registry fetch kept failing for ${windowMs}ms — 主屏保持空态，等待 host://assembly-settled 事件兜底`,
      )
      return
    }
    await sleep(delay)
    delay = Math.min(delay * 2, maxMs)
  }
}

/** 展示态（id → 壳展示态；壳 chip / 徽标消费） */
const displayStates = computed<Record<string, AppDisplayState>>(() => {
  const out: Record<string, AppDisplayState> = {}
  for (const a of plugins.value) out[a.id] = a.state
  return out
})

/** 图标色调表（机制哈希） */
const tones = computed<Record<string, AppTone>>(() => {
  const out: Record<string, AppTone> = {}
  for (const a of plugins.value) out[a.id] = a.tone
  return out
})

// ==================== 生命周期动作（真实命令面；成功清空 lastError 并刷新） ====================

/**
 * 生命周期命令动作公共骨架：busyId 置位（防连点）→ 命令 invoke → 成功清
 * lastError 并刷新 / 失败落 lastError 并刷新（refresh 不清 lastError，失败后重新
 * 投影让调用方按终态分流——如激活失败落 NeedsApproval 需读最新清单）→ finally
 * 复位 busyId。每个动作只剩「命令调用」这一个事实（invoke 名 + 参数），骨架只此一份。
 *
 * `refreshAfter = false` 供批量动作使用（如「全部关闭」逐张停用）：收尾由调用方
 * 统一刷一次，避免 N 张卡各刷一轮全量清单（O(N²) 往返）。
 */
async function runAction(
  appId: string,
  label: string,
  busy: boolean,
  run: () => Promise<void>,
  refreshAfter = true,
): Promise<boolean> {
  if (busy) busyId.value = appId
  try {
    await run()
    lastError.value = null
    if (refreshAfter) await refresh()
    return true
  } catch (e) {
    // ADR 0030：Tauri 的 rejection 是 `{code, request_id, params?}` 信封（普通对象，
    // 不是 Error），必须走错误消费层；toast 只出 `errors.<code>` 友好文案，技术详情
    // 由 showUserError 带 request_id 落日志。调用方不再各自 toast（否则会二次暴露码）。
    const userError = showUserError(e)
    logger.warn(`[Shell] ${label} failed: appId=${appId} code=${userError.code}`)
    lastError.value = userError.code
    if (refreshAfter) await refresh()
    return false
  } finally {
    if (busy) busyId.value = null
  }
}

/**
 * 打开应用：preauthorize（预授权/高权限位提示）→ activate（真激活，仅当前会话）。
 *
 * 同一应用的在途激活只发一轮命令：重复点击共享同一个 Promise，既不会把宿主
 * `Activating` 的幂等 Ok 当成「已启动」，也不会让主屏在长编译期反复触发动作。
 */
async function activate(appId: string): Promise<boolean> {
  const inFlight = activationRuns.get(appId)
  if (inFlight) return inFlight

  const app = appOf(appId)
  if (!app) {
    // 不可达分支（id 来自清单投影）：仍按信封码记，界面侧不会显示裸文案
    logger.error(`[Shell] activate on unknown app: appId=${appId}`)
    lastError.value = HOST_INTERNAL_CODE
    return false
  }

  const run = runAction(appId, 'activate', true, async () => {
    // 管理命令宿主面凭证门（ADR 0058 方案 A）：一个动作内两条命令共用一次取用
    const credential = await ensureHostCredential()
    // 一个动作内串行两条命令：preauthorize 拒绝直接抛错，不进入 activate
    await invoke('plugin_preauthorize', { pluginId: appId, credential })
    await invoke('plugin_activate', { pluginId: appId, credential })
  })
  activationRuns.set(appId, run)
  activatingIds.value = [...activatingIds.value, appId]
  try {
    return await run
  } finally {
    activationRuns.delete(appId)
    activatingIds.value = activatingIds.value.filter((id) => id !== appId)
  }
}

/** 该应用当前是否在激活中（主屏图块据此显示启动态、拒绝重复点击） */
function isActivating(appId: string): boolean {
  return activatingSet.value.has(appId)
}

/** 关闭应用：deactivate（**真停用**；持久化停用态，下次 boot 不复活） */
async function deactivate(appId: string, options: { refresh?: boolean } = {}): Promise<boolean> {
  if (!appOf(appId)) return false
  return runAction(
    appId,
    'deactivate',
    true,
    async () => {
      const credential = await ensureHostCredential()
      await invoke('plugin_deactivate', { pluginId: appId, credential })
      // 停用即回收通道令牌（宿主 frontend_channel 同口径）：同步清前端缓存，
      // 防止同页后续调用带着已作废令牌（挂载路径另有强制换发兜底）
      invalidateChannelToken(appId)
    },
    // 批量停用（「全部关闭」）关掉逐张刷新：调用方收尾统一刷一次
    options.refresh !== false,
  )
}

/** 批准应用权限（整单：全部声明权限 + 内容哈希钉扎；批准后仍需显式激活） */
async function approve(appId: string): Promise<boolean> {
  if (!appOf(appId)) return false
  return runAction(appId, 'approve', true, async () => {
    const credential = await ensureHostCredential()
    await invoke('plugin_approve', { pluginId: appId, credential })
  })
}

/** 卸载应用（L3；服务由宿主拒绝）。`keepData` 缺省 false（删除私有库 + KV） */
async function uninstall(appId: string, keepData = false): Promise<boolean> {
  if (!appOf(appId)) return false
  return runAction(appId, 'uninstall', true, async () => {
    const credential = await ensureHostCredential()
    await invoke('plugin_uninstall', { pluginId: appId, credential, keepData })
    // 卸载同样回收通道令牌：清前端缓存，防残留死令牌
    invalidateChannelToken(appId)
    invalidateManifestFacets(appId)
  })
}

/**
 * 安装 / 升级外部应用包（zip；无属主应用，不占 busyId，走 installing 置位）。
 *
 * `upgrade = false` 新装（同 id 已装由后端拒绝，壳层在安装前按注册表现状裁决
 * 分流）；`upgrade = true` 就地升级（宿主 install.rs：保留插件存储 / 授权记录 /
 * 审批记录，仅换代码；内容哈希失配 → 下次激活落 NeedsApproval 重新批准）。
 *
 * `restoreData` 只对 fresh install 生效：keep-data 卸载留下的旧数据是否恢复。
 * 缺省 false = 丢弃（壳层在存在旧数据时先弹窗让用户选，默认也是不恢复）。
 */
async function installFromZip(
  path: string,
  upgrade: boolean,
  restoreData = false,
): Promise<boolean> {
  installing.value = true
  try {
    const credential = await ensureHostCredential()
    await invoke<string>('plugin_install_from_file', {
      path,
      credential,
      upgrade,
      restoreData,
    })
    lastError.value = null
    invalidateManifestFacets()
    await refresh()
    return true
  } catch (e) {
    // 错误消费口径与 runAction 一致（ADR 0030）：toast 只出 errors.<code>，详情落日志
    const userError = showUserError(e)
    logger.warn(
      `[Shell] installFromZip failed: upgrade=${upgrade} restoreData=${restoreData} code=${userError.code}`,
    )
    lastError.value = userError.code
    await refresh()
    return false
  } finally {
    installing.value = false
  }
}

/** 设置启用偏好（只改持久化偏好，不触发当前进程启停） */
async function setEnabled(appId: string, enabled: boolean): Promise<boolean> {
  return runAction(appId, 'setEnabled', true, async () => {
    await invoke('plugin_set_enabled', {
      pluginId: appId,
      enabled,
      credential: await ensureHostCredential(),
    })
  })
}

/** 设置自启偏好（只改持久化偏好，下次 boot 生效） */
async function setAutostart(appId: string, autostart: boolean): Promise<boolean> {
  return runAction(appId, 'setAutostart', true, async () => {
    await invoke('plugin_set_autostart', {
      pluginId: appId,
      autostart,
      credential: await ensureHostCredential(),
    })
  })
}

/** 查询运行态（真通道；主屏 chip 之外的单点查询） */
async function isRunning(appId: string): Promise<boolean> {
  try {
    return (await invoke('plugin_is_running', { pluginId: appId })) as boolean
  } catch (e) {
    logger.warn(`[Shell] isRunning query failed: appId=${appId}`, e)
    return false
  }
}

/** 待审批应用列表（壳审批徽标 / 通知派生；真实 NeedsApproval 态） */
const approvalApps = computed<ShellAppEntry[]>(() =>
  plugins.value.filter((a) => a.state === 'approval'),
)

/** 壳应用面单例（同上：状态本身是模块级，返回对象固定一份，避免每次 setup 重建） */
const shellApps = {
  plugins,
  loading,
  listReady,
  busyId,
  activatingIds,
  isActivating,
  installing,
  lastError,
  appOf,
  load,
  refresh,
  displayStates,
  tones,
  approvalApps,
  activate,
  deactivate,
  approve,
  uninstall,
  installFromZip,
  setEnabled,
  setAutostart,
  isRunning,
}

export function useShellApps() {
  return shellApps
}
