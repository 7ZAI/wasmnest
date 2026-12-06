/**
 * @binblink/wasmnest-plugin-sdk-mobile 类型定义
 *
 * 移动端插件开发者可用的所有公开类型
 */

// ==================== 基础类型 ====================

/** Disposable 接口 */
export interface Disposable {
  dispose(): void
}

/** 插件类型 */
/**
 * 插件产物形态（语言无关三形态，2026-10-26 语义重定义，wasmnest-apps#21）
 *
 * 词汇只表达形态（是否携带 wasm 后端 / 前端产物），不表达后端语言。
 * 旧值 rust / rust-ts / ts-only / wasm 已退役：scaffold 校验点名拒绝并给出迁移出路。
 */
export type PluginType = 'frontend' | 'backend' | 'full'

/** 插件运行时状态
 *
 * 取值口径（2026-10-14 对齐）：真源 = 共享 crate `wasmnest-wasm-core/src/manifest.rs` 的
 * `PluginState`，其 serde 属性为 `#[serde(tag = "state", rename_all = "camelCase")]`——
 * 线上 JSON 是 **camelCase**（`{state:'activated'}` / `{state:'needsApproval'}` …）。
 * 旧声明写成 PascalCase（`'Activated'`），与后端序列化不一致：宿主前端按 PascalCase 分支
 * 判断时永远命中不了，表现为「应用明明在跑，壳里显示 0 个运行中 / 未启动」。
 * 改动词表时先改共享 crate，再同步本类型与两端消费者。 */
export type PluginState =
  | { state: 'loaded' }
  | { state: 'activating' }
  | { state: 'activated' }
  | { state: 'degraded'; error: string }
  | { state: 'needsApproval' }
  | { state: 'deactivated' }
  | { state: 'error'; error: string }

/**
 * 适配平台（manifest `platform` 字段，必填）
 *
 * 三值：`desktop`（仅桌面）/ `mobile`（仅移动）/ `both`（双端适配）。
 * 宿主在加载 / zip 安装期按本端校验：桌面拒 `mobile`、移动拒 `desktop`，
 * `both` 两端均可装载（真源 SDK `rust/src/types.rs::PluginPlatform`）。
 */
export type PluginPlatform = 'desktop' | 'mobile' | 'both'

/** manifest `update` 段：应用更新源声明（缺省 = 不参与更新检查） */
export interface PluginUpdateDecl {
  /** 更新来源类型；当前只支持 `github-release` */
  provider?: 'github-release'
  /** GitHub 仓库 `owner/name`；缺省 = 官方应用仓 `7ZAI/wasmnest-apps` */
  repo?: string
  /** Release tag 前缀（完整形态 `<tagPrefix>v<X.Y.Z>`）；缺省 `<slug>-` */
  tagPrefix?: string
  /** Release 资产前缀（`<slug>-<end>-v<version>.zip`）；缺省 = 插件 id 末段 */
  slug?: string
}

/** 插件描述文件结构 */
export interface PluginManifest {
  id: string
  name: string
  /** 本地化展示名（只影响宿主壳展示，不参与寻址） */
  nameI18n?: Record<string, string>
  version: string
  /**
   * 适配平台：`desktop`（仅桌面）/ `mobile`（仅移动）/ `both`（双端适配）。
   *
   * **必填**（与 id/name/version 同档）：宿主加载 / 安装时校验声明必须覆盖
   * 当前端，不匹配即 fail-visible 拒绝装载。
   */
  platform: PluginPlatform
  description: string
  author: string
  main: string
  pluginType: PluginType
  permissions: string[]
  contributes: MobilePluginContributes
  /** 插件图标：emoji、内联 <svg> 标记或相对插件目录的图片路径，缺省时前端生成字母头像回退 */
  icon?: string
  wasmHash?: string
  rustLibrary?: string
  /** 启用前预授权目录（宿主 preauthorize 统一弹窗，支持 ${downloads} 模板） */
  preauthDirs?: string[]
  /** 外网访问预授权 URL 声明（Egress L2 glob：`[scheme://][*.]host[:port][/path-prefix]`） */
  preauthUrls?: string[]
  /**
   * 应用更新源声明（manifest `update`；缺省 = 不参与更新检查）
   *
   * 宿主按本段解析 GitHub 发布仓 / tag 前缀 / 资产 slug；缺省字段收敛到官方
   * 应用仓命名约定。第三方应用可声明自己的 repo / tagPrefix / slug。
   */
  update?: PluginUpdateDecl
}

/** 移动端扩展点声明 */
export interface MobilePluginContributes {
  commands: CommandContribution[]
  views: ViewContribution[]
  terminal?: TerminalContribution
  navTab?: NavTabContribution
  settings?: SettingsContribution
  /** 动态路由扩展点（activate 时经 ui.registerRoute 注册，宿主 addRoute） */
  routes?: RouteContribution[]
  configuration?: PluginConfiguration
  lifecycle?: LifecycleContribution
  /** 自定义监控面板声明（monitor 统一壳消费；实现住提供方应用工程） */
  monitorPanels?: MonitorPanelContribution[]
  /**
   * 应用设置面板声明：应用在宿主「设置 → 应用设置」模块区域登记一块设置面板。
   * 壳只提供入口与装载环境，面板内容由应用包可选导出 `mountSettings` 提供。
   */
  settingsPanel?: SettingsPanelContribution
  /**
   * 助手能力描述符（通用应用调用桥，票 01 / spec §4.2）：本应用声明「可被系统助手
   * 调用」的命令。宿主据此在 `AppControlAPI.list()` 暴露给持有 `apps:control` 的应用，
   * 并在 `invoke()` 做白名单校验。描述符不含任何 AI / 人格 / 会话 / 模型字段。
   */
  assistantTools?: AssistantToolDescriptor[]
  /**
   * 全局入口声明（`ui:globalEntry` 权限门控，票 01 / spec §4.3）：本应用在壳的
   * 全局入口区登记一个入口。入口只对「已安装、已启用、激活成功」的应用渲染；
   * 停用 / 卸载 / 未声明权限 / 用户关闭即消失。
   */
  globalEntries?: GlobalEntryContribution[]
  /**
   * 全局悬浮球声明（`ui:globalEntry` 权限门控）：应用在壳级浮层区登记一个
   * 常驻快捷入口。壳负责开关 / 位置持久化 / 装载应用导出的 `mountOverlay`；
   * 浮球外观与点击行为归应用。
   */
  globalOverlay?: GlobalOverlayContribution
}

/** 自定义监控面板声明（只登记元数据） */
export interface MonitorPanelContribution {
  id: string
  title: string
  /** 排序权重（小者靠前；缺省 100） */
  order?: number
}

/** 应用设置面板声明（只登记元数据） */
export interface SettingsPanelContribution {
  id: string
  /** 入口标题（缺省用应用显示名） */
  title?: string
  /** 排序权重（小者靠前；缺省 100） */
  order?: number
  /** 面板摘要（设置入口副标题） */
  description?: string
}

/** 助手能力风险等级（应用声明；助手策略只能升不能降，spec §5.6） */
export type AssistantToolRisk = 'read' | 'ui' | 'write' | 'danger'

/** 助手能力输出形状 */
export type AssistantToolOutput = 'text' | 'json'

/**
 * 助手能力描述符（`contributes.assistantTools` 条目）
 *
 * 纯通用「应用能力描述」：不含人格 / 会话 / 模型字段。`command` 必须是本应用
 * `contributes.commands` 里已声明的命令 id（构建期校验）；`argsSchema` 为 JSON Schema
 * （object），映射为 agent 工具的 parameters；`risk` 决定助手侧确认策略。
 */
export interface AssistantToolDescriptor {
  /** 应用内唯一；建议 `<slug>.<verb>`，助手侧再按 appId 去重 */
  id: string
  title: string
  description: string
  /** 目标应用自己的命令 id（必须存在于 contributes.commands） */
  command: string
  /** JSON Schema（object）；映射为 agent 工具的 parameters */
  argsSchema: Record<string, unknown>
  risk: AssistantToolRisk
  output?: AssistantToolOutput
}

/** 应用种类（与宿主 `isServiceKind` 口径一致） */
export type AppKind = 'business-app' | 'internal-business' | 'basic-service'

/** 应用描述符（`AppControlAPI.list()` 返回条目）；不含任何 AI / 会话 / 模型字段 */
export interface AssistantAppDescriptor {
  id: string
  name: string
  version: string
  kind: AppKind
  /** 运行态（如 'running' / 'stopped'；宿主按实际装载状态填充） */
  state: string
  tools: AssistantToolDescriptor[]
}

/**
 * 通用应用调用桥（`apps:control` 权限门控）
 *
 * 只有 manifest `permissions` 含 `apps:control` 时宿主才注入本对象；否则字段缺省，
 * 应用必须显性提示「未授权」。宿主做白名单与审计，不解释工具结果、不持有 AI 状态。
 */
export interface AppControlAPI {
  /** 列已安装 / 已加载应用及其声明给助手的工具 */
  list(): Promise<AssistantAppDescriptor[]>
  /** 调目标应用已声明的命令；未运行 / 未声明 / 参数不合 schema 各自点名拒绝 */
  invoke<T = unknown>(appId: string, command: string, args?: unknown): Promise<T>
  /** 打开 / 切到目标应用（用户可见动作；目标未安装 / 已停用 fail-visible） */
  open(appId: string): Promise<void>
}

/** 全局入口声明（`contributes.globalEntries` 条目） */
export interface GlobalEntryContribution {
  id: string
  title: string
  icon?: string
  /** 排序权重（缺省 100；小者靠前） */
  order?: number
}

/**
 * 全局悬浮球声明（`contributes.globalOverlay` 条目）
 *
 * 一个应用至多声明一个浮球；多应用同时声明时壳按 `order` 最小者装载，其余抑制。
 */
export interface GlobalOverlayContribution {
  id: string
  title: string
  /** 壳内置图标名（设置卡用） */
  glyph?: string
  /** 应用自带图标文件名（壳回退用） */
  icon?: string
  /** 排序权重（缺省 100；小者优先） */
  order?: number
  /** 浮球直径（px；缺省 52） */
  ballSize?: number
}

/** 命令扩展点 */
export interface CommandContribution {
  id: string
  title: string
  icon?: string
}

/** 视图扩展点 */
export interface ViewContribution {
  id: string
  type: 'toolbox'
  title: string
  component: string
}

/** 底部导航 Tab 扩展点 */
export interface NavTabContribution {
  id: string
  title: string
  icon: string
  component: string
  order?: number
}

/** 设置页扩展点 */
export interface SettingsContribution {
  section: string
  component: string
}

/** 路由扩展点声明（manifest 声明，宿主按 id 命名空间挂载动态路由） */
export interface RouteContribution {
  id: string
  title?: string
  component: string
}

/** 终端扩展点（inputHandlers/outputParsers 已随票 15 阶段 B 退役——terminal-hooks 删面） */
export interface TerminalContribution {
  toolbarItems: TerminalToolbarItemContribution[]
}

/** 终端工具栏按钮 */
export interface TerminalToolbarItemContribution {
  id: string
  title: string
  icon: string
}

/** 插件配置声明 */
export interface PluginConfiguration {
  title: string
  properties: Record<string, ConfigProperty>
}

/** 配置属性 */
export interface ConfigProperty {
  type: 'string' | 'number' | 'boolean'
  title: string
  description?: string
  default?: any
}

/** 生命周期声明（onTerminalInput/onTerminalOutput 已随票 15 阶段 B 退役） */
export interface LifecycleContribution {
  onStartup?: boolean
  onShutdown?: boolean
  onAuthSuccess?: boolean
  onDisconnect?: boolean
  onSessionCreated?: boolean
  onSessionStopped?: boolean
}

// ==================== UI 描述符 ====================
//
// 票 2026-10-10 批次 C2：`ToolboxPageDescriptor` / `TerminalViewContribution` /
// `NavTabDescriptor` / `TerminalToolbarItemDescriptor` 及其对应注册方法已整面退役
// （宿主壳只认 `registerSurface` 一种运行面形态）。保留位仅供旧版本插件对照报错。

/** 插件路由描述符：整体路由由插件决定（openPage 跳转）；id 即路径段，可含 '/' 支持深路径 */
export interface PluginRouteDescriptor {
  /** 路由 id（路径段），宿主挂到 /mobile/plugins/{pluginId}/{id} */
  id: string
  /** 宿主页头标题（header 为真时展示） */
  title?: string
  component: any
  /** 是否渲染宿主页头（back + title），默认 true；false 时插件自带布局 */
  header?: boolean
}

// ==================== 宿主壳（Host Shell）贡献描述符 ====================
// 契约形状与宿主 `src/shell/types.ts` 逐字段一致（插件侧不 import 宿主代码，
// 数据经宿主壳 registry 双写投影）。appId 一律 = 插件 id，由宿主 context 代填。

/** 宿主壳运行面：应用在壳（/mobile/shell）内被打开时挂载的整页界面 */
export interface ShellSurfaceContribution {
  /** 运行面组件；壳透传 { app } prop（应用元数据，可忽略） */
  component: any
  /** 应用自带主题色（仅作用于应用内部，绝不写回平台 token） */
  accent?: string
}

/**
 * 应用内入口意图（宿主 → 本应用运行面）
 *
 * 宿主**不解释** `key` / `payload`：只负责把应用给的意图原样投递给同一应用的
 * 运行面（`context.ui.onSurfaceIntent`）。载荷留在同进程，不做序列化，可传任意
 * 对象；形状与含义全归应用自持（宿主判据 B1–B6 均不命中）。
 */
export interface ShellSurfaceIntent {
  /** 应用自定义入口键（如 'session' / 'settings'） */
  key: string
  /** 应用自定义载荷（宿主不读取、不复制） */
  payload?: unknown
}

/** 宿主壳首页快捷卡片（应用自持内容，如「N 个活跃会话」） */
export interface ShellSlotContribution {
  id: string
  /**
   * 卡片组件；壳透传 { app } prop。
   *
   * 卡片外观建议用 `@binblink/wasmnest-plugin-sdk-mobile/ui/quick-card` 的
   * QuickCard（与宿主 token / 字号 / 明暗一致）。壳把整张卡渲染成按钮并负责
   * 点击打开本应用——卡片内不得再放按钮 / 链接（嵌套交互会抢点击）。
   * 宿主按自身展示上限截断（当前取注册顺序前若干张并自动轮播）。
   */
  component: any
  /** 排序权重，小者靠前；缺省 100 */
  order?: number
  /**
   * 点击卡片时应用要进入的内部位置（按**点击时刻**现算，可随数据变化）。
   *
   * 宿主照常「启动并打开本应用」，再把返回值经 `context.ui.onSurfaceIntent`
   * 投递给运行面；返回 null / undefined = 只打开应用（旧行为）。卡片内仍不得
   * 自带交互——本回调就是卡片点击的唯一出口，宿主按钮才是点击落点。
   */
  onPress?: () => ShellSurfaceIntent | null | undefined
}

/** 宿主壳胶囊菜单附加项（平台项 order：权限 10 / 停用 30，应用用中间值插入） */
export interface ShellCapsuleItem {
  id: string
  label: string
  /** SVG path d（24×24 视框，stroke 风格）；缺省用平台通用图标 */
  icon?: string
  order?: number
  onSelect?: (appId: string) => void | Promise<void>
}

/** 日志 API */
export interface LoggerAPI {
  info(message: string): void
  debug(message: string): void
  warn(message: string): void
  error(message: string): void
}

// ==================== 移动端宿主能力 ====================

/** 连接引擎状态（与宿主 useMobileConnection ConnectionStatus 一一对应） */
export type MobileConnectionStatus =
  | 'disconnected'
  | 'connecting'
  | 'connected'
  | 'pairing'
  | 'paired'
  | 'error'

/** 连接目标设备（最小形状；mobileApi.connectDevice 入参） */
export interface MobileDeviceTarget {
  address: string
  port: number
  name?: string
}

/**
 * `connectDevice` 行为选项。
 *
 * `pairingOnly`：只把目标写入连接引擎 / 设好 HTTP base（供后续 `/api/auth/*`
 * 配对请求使用），**不**先探测 `/api/health`。首次经隧道配对时探测会消费掉
 * 一次性配对票据（隧道准入先放行再判 403），随后真正的认证请求反而无票可用；
 * 因此配对流程必须用本模式，认证成功后再走普通 `connectDevice`。
 */
export interface MobileConnectOptions {
  pairingOnly?: boolean
}

/** 连接历史条目（宿主连接域引擎事实） */
export interface MobileConnectionHistoryItem {
  address: string
  name: string
  /** ISO 时间字符串 */
  lastConnected?: string
}

/** 连接生命周期事件（引擎事实面，与宿主 ws_reconnecting 等逐一对应） */
export type MobileHostConnectionEvent =
  | { type: 'reconnecting'; retry: number; maxRetry: number }
  | { type: 'reconnected' }
  | { type: 'unexpected_disconnect' }
  | { type: 'reauth_rejected'; reason: string }
  | { type: 'reconnect_failed'; reason: string }
  | { type: 'event_channel_ready' }

/** mDNS 发现到的服务（与宿主 useMdnsDiscovery DiscoveredService 同形状） */
export interface MobileMdnsService {
  instance_name: string
  host_name: string
  address: string
  port: number
  txt_records: Record<string, string>
  platform: string
  device_name: string
}

/** 生物凭证状态（与宿主 useMobileCommands BiometricKeyStatus 同形状） */
export interface MobileBiometricKeyStatus {
  deviceSupported: boolean
  deviceReason: number
  hasKey: boolean
}

/** HTTP API 结果（与宿主 useHttpApi 同构） */
export interface MobileHttpResult<T = any> {
  code: number
  message: string
  data?: T
}

/** 通用对端 REST 请求选项（宿主注入 JWT / 链路加密 / 错误归一化） */
export interface MobileHttpRequestOptions {
  method?: string
  body?: any
  headers?: Record<string, string>
}

/** 终端输出流句柄（openTerminalStream 返回；dispose = 注销本代页面通道）
 *
 * 注销携带登记时拿到的页面令牌：同一会话重复 open 时，旧句柄的 dispose 不会
 * 摘掉新通道（宿主按令牌只摘当前代）。 */
export interface TerminalStreamHandle {
  dispose(): void
}

/** 宿主会话/连接生命周期事件（onSessionEvent 投递；宿主白名单封装，插件不裸听 Tauri 事件名） */
export interface MobileHostSessionEvent {
  /** disconnected：连接断开（含意外断开）；session_status：会话状态变化；session_stopped：会话停止；session_removed：会话移除 */
  type: 'disconnected' | 'session_status' | 'session_stopped' | 'session_removed'
  /** 会话相关事件携带的会话 id（disconnected 无） */
  sessionId?: string
  /** session_status 的新状态（如 'running'） */
  newStatus?: string
}

/** 移动端宿主连接/HTTP 能力（共享运行时 mobileApi 模块）
 *
 * 通用能力层：连接状态 + 对端桌面端 REST 请求通道 + 终端流/主题/本地设置只读投影
 * （票 15 扩展：openTerminalStream / isDark / mobileSettings / onSessionEvent / mockSessionId）。
 * 具体插件业务端点（任务队列 / 会话模式 / 任务历史 / 定时任务等）
 * 由各插件基于 httpRequest 自行封装，SDK 不感知插件领域细节。
 */
export interface MobileHostApi {
  /** 当前活动会话 id（响应式 ref，可 watch / computed） */
  activeSessionId: import('vue').Ref<string | null>
  /** 活跃会话列表（响应式 ref） */
  activeSessions: import('vue').Ref<any[]>
  /** 会话配置列表（响应式 ref） */
  sessionConfigs: import('vue').Ref<any[]>
  /** 是否已连接对端桌面端（响应式 ref，可 watch / computed）
   *
   * 注意语义边界：**只表示传输层已连**（connected/pairing/paired）。未认证的连接不能
   * 访问需要 JWT 的端点（会话 / 任务等），凡是要发受保护请求前先判 {@link isPaired}。 */
  isConnected: import('vue').Ref<boolean>
  /** 是否已完成对端认证（paired，即持有可用的 JWT；响应式 ref）
   *
   * 与 `isConnected` 的区别：连上传输层 ≠ 已认证。用宿主持有的凭据静默换新 JWT 后、
   * 或配对 / QR / 生物认证成功后置 true。 */
  isPaired: import('vue').Ref<boolean>
  /** 通用对端 REST 请求；返回 { code, message, data } 形状 */
  httpRequest<T = any>(path: string, options?: MobileHttpRequestOptions): Promise<MobileHttpResult<T>>
  /** 拉取/刷新活跃会话列表（宿主连接域机制；结果写入 activeSessions ref） */
  loadActiveSessions(): Promise<void>
  /** 拉取/刷新会话配置列表（结果写入 sessionConfigs ref） */
  loadSessionConfigs(): Promise<void>
  /** 会话配置是否已加载过（宿主连接域状态投影） */
  hasLoadedConfigs: import('vue').Ref<boolean>
  /** 会话配置是否加载中（宿主连接域状态投影） */
  isLoadingConfigs: import('vue').Ref<boolean>
  /** 打开终端输出字节流：宿主创建页面 Channel 并登记（terminal_page_subscribe），输出按序裸字节回调；
   *  返回句柄，dispose 注销（terminal_page_unsubscribe）。链路订阅由插件命令面负责，本通道只承载页面接收 */
  openTerminalStream(sessionId: string, onBytes: (bytes: Uint8Array) => void): Promise<TerminalStreamHandle>
  /** 当前 App 是否深色（响应式 ref；终端主题解析依据） */
  isDark: import('vue').Ref<boolean>
  /** 移动端本地设置只读投影（vibrate / maxOpenTerminals 等；平台项由宿主设置页写入，
   *  业务项由插件设置面经下方 KV 桥写入后反映到此） */
  mobileSettings: import('vue').Ref<Record<string, unknown>>
  /** 读全部设置键值（扁平表 `{ key: value }`；通用机制，插件自持哪些键是自己的设置项） */
  readAllSettings(): Promise<Record<string, string>>
  /** 写单个设置键（通用机制面：命中宿主已知键写穿其响应式单例，未命中直落 KV） */
  writeSetting(key: string, value: string): Promise<void>
  /** 会话/连接生命周期事件（断线 / 会话状态 / 停止 / 移除）；Disposable.dispose = 取消订阅 */
  onSessionEvent(handler: (event: MobileHostSessionEvent) => void): Disposable
  // ── 连接引擎面（票 2026-10-09：宿主页下沉 bedcode 应用，引擎事实与动作）──

  /** 连接引擎状态（disconnected/connecting/connected/pairing/paired/error） */
  connectionStatus: import('vue').Ref<MobileConnectionStatus>
  /** 是否正在连接（连接中禁止重复点击） */
  isConnecting: import('vue').Ref<boolean>
  /** 当前连接目标设备 */
  currentDevice: import('vue').Ref<MobileDeviceTarget | null>
  /** 连接历史（此前尝试连接过的桌面端端点；宿主连接域引擎事实） */
  connectionHistory: import('vue').Ref<MobileConnectionHistoryItem[]>
  /** 建立到目标桌面的连接（HTTP base url 探测 + WS 事件通道建链；宿主引擎动作）
   *
   * `pairingOnly=true`：仅设置目标（不探测），供首次配对/扫码先走 `/api/auth/*`；
   * 认证成功后再调用默认模式建立事件通道。 */
  connectDevice(device: MobileDeviceTarget, options?: MobileConnectOptions): Promise<void>
  /** 取消进行中的连接 */
  cancelConnection(): Promise<void>
  /** 用宿主持有的凭据静默换新 JWT（返回用户免配对；凭据零过境，插件拿不到 token）
   *
   * - 宿主无凭据 / 桌面端拒绝 → false（由配对流程接管）
   * - 成功 → `isPaired` 翻转 true，宿主广播 ws_paired */
  authenticateWithStoredToken(): Promise<boolean>
  /** 断开当前连接 */
  disconnect(): Promise<void>
  /** 刷新连接历史（force=true 忽略已加载标记） */
  loadConnectionHistory(force?: boolean): Promise<void>
  /** 清空连接历史 */
  clearConnectionHistory(): Promise<void>
  /** 从连接历史移除单条 */
  removeFromConnectionHistory(address: string): Promise<void>
  /** 写入/更新一条连接历史（去重后置顶，宿主域上限 10 条；认证成功时由连接页调用） */
  addToConnectionHistory(address: string, name?: string): Promise<void>
  /** 连接生命周期事件白名单（reconnecting/reconnected/unexpected_disconnect/reauth_rejected/reconnect_failed/event_channel_ready） */
  onConnectionEvent(handler: (event: MobileHostConnectionEvent) => void): Disposable

  // ── mDNS 主机发现引擎事实（原始发现事实投影；派生列表归插件自持）──

  /** 已发现服务列表（响应式 ref） */
  mdnsServices: import('vue').Ref<MobileMdnsService[]>
  /** 是否扫描中（响应式 ref） */
  mdnsScanning: import('vue').Ref<boolean>
  /** 启动扫描（keepResults=true 保留既有列表续扫） */
  mdnsStart(options?: { keepResults?: boolean }): Promise<void>
  /** 停止扫描 */
  mdnsStop(): Promise<void>
  /** 重新拉取已发现服务 */
  mdnsRefresh(): Promise<void>

  // ── 生物凭证引擎面（C4 凭据零过境：只投状态与绑定动作，材料留宿主）──

  getBiometricKeyStatus(): Promise<MobileBiometricKeyStatus>
  bindBiometricCredential(): Promise<boolean>
  unbindBiometricCredential(): Promise<boolean>

  /** DEV mock 会话 id（生产为 null；终端 UI 据此进入本地 mock 渲染） */
  mockSessionId: string | null
}

// ==================== 对话框 ====================

/** 对话框选项 */
export interface DialogOptions {
  title?: string
  message?: string
  /** 视觉风格（默认 info） */
  variant?: 'info' | 'warning' | 'danger'
  confirmText?: string
  cancelText?: string
  /** showPrompt 时：输入框 placeholder */
  inputPlaceholder?: string
  /** showPrompt 时：输入框默认值 */
  inputValue?: string
  /** 是否可点击背景关闭（默认 false） */
  dismissible?: boolean
}

/** 对话框结果 */
export interface DialogResult {
  action: 'confirm' | 'cancel'
  value?: string
}

/** 对话框 API — 宿主渲染移动端样式弹窗 */
export interface DialogAPI {
  /** 通用对话框：返回用户操作结果 */
  showDialog(options: DialogOptions): Promise<DialogResult>
  /** 确认框：返回是否确认 */
  showConfirm(options: DialogOptions): Promise<boolean>
  /** 输入框：返回输入值；取消返回 null */
  showPrompt(options: DialogOptions): Promise<string | null>
  /** 轻提示（宿主 toast） */
  showToast(message: string, type?: 'info' | 'success' | 'warning' | 'error'): void
}

// ==================== 通知 ====================

/** 系统通知 API — 走宿主 tauri-plugin-notification */
export interface NotificationAPI {
  notify(title: string, body?: string): Promise<void>
}

// ==================== 状态上报 ====================

/** 插件状态上报 API — 启用时通过生命周期函数上报启动成功/失败 */
export interface StatusAPI {
  /** 显式上报启动成功（activate 隐式成功之外的自愈通道：Error → Activated） */
  reportReady(): Promise<void>
  /** 上报启动/运行失败，宿主置 Error 状态并持久化未启用 */
  reportError(error: string): Promise<void>
}

// ==================== PluginContext API ====================

/** 命令注册表 */
export interface CommandRegistry {
  register(id: string, handler: (...args: any[]) => any): Disposable
  execute(id: string, ...args: any[]): Promise<any>
}

/** 会话 API */
export interface SessionAPI {
  list(): Promise<any[]>
  get(sessionId: string): Promise<any>
  onStatusChange(handler: (event: any) => void): Disposable
}

// ==================== 全局弹窗（宿主通用能力，与桌面端 SDK 同构） ====================

/** 弹窗动作按钮（预设模式，Label 文案由插件经自身 i18n 生成后传入） */
export interface PluginDialogAction {
  label: string
  /** 视觉变体：默认 / 主按钮 / 危险 / 幽灵 */
  kind?: 'default' | 'primary' | 'danger' | 'ghost'
  /** 点击回调（可异步）；成功返回后自动关闭弹窗（抛错则保持打开以便重试） */
  onClick?: () => void | Promise<void>
  /** 点击后经宿主 router 跳转的目标路由（先关弹窗再跳转） */
  navigateTo?: string
  /** 动作进行中禁用（如提交中防重复点击）；经 handle.update() 联动 */
  disabled?: boolean
}

/**
 * 全局弹窗选项（宿主统一渲染：遮罩/卡片/z-index/定时关闭/按钮/路由跳转）
 *
 * 两种模式：
 * - 预设模式：title + message + icon + actions，常见「确认/拒绝」类请求开箱即用；
 * - 组件模式：content 传入任意 Vue 组件（经 provide('pluginContext') 渲染），
 *   props 可经 handle.update() 热更新。
 * 定时关闭为可选能力：仅当 timeoutSec / deadlineAt 之一提供时生效。
 */
export interface PluginDialogOptions {
  /** 自定义内容组件（组件模式）；缺省用 title/message/icon/actions 预设渲染 */
  content?: any
  /** 内容组件 props（组件模式；handle.update() 可热更新） */
  props?: Record<string, unknown>
  /** 预设模式：标题 */
  title?: string
  /** 预设模式：正文 */
  message?: string
  /** 预设模式：图标（SVG path d，随文字颜色渲染） */
  icon?: string
  /** 预设模式：动作按钮组（缺省无按钮；顺序即展示顺序） */
  actions?: PluginDialogAction[]
  /** 定时自动关闭（可选）：相对秒数，从弹窗弹出起算 */
  timeoutSec?: number
  /** 定时自动关闭（可选）：绝对截止时间戳 ms（迟到打开 / 排队续算更准确，优先于 timeoutSec） */
  deadlineAt?: number
  /** 倒计时文案模板，{seconds} 占位（如 '{seconds} 秒后自动拒绝'）；缺省不显示倒计时 */
  countdownLabel?: string
  /** 超时回调（自动关闭前触发）；缺省仅关闭 */
  onTimeout?: () => void
  /** 是否可手动关闭（右上角关闭按钮 / Escape / 遮罩点击），默认 true */
  closable?: boolean
  /** 点击遮罩是否关闭，默认 true（closable=false 时无效） */
  closeOnBackdrop?: boolean
  /** 卡片宽度（Tailwind max-w-* 类），默认 max-w-md */
  widthClass?: string
  /** 内容区 padding（Tailwind 类），默认 p-0（组件模式自带内距，预设模式内部处理） */
  bodyClass?: string
  /** 关闭后回调（按钮 / 遮罩 / Escape / 超时 / close() / 排队项被取消 均触发） */
  onClose?: () => void
}

/** 全局弹窗句柄：调用方据此关闭或热更新当前弹窗 */
export interface PluginDialogHandle {
  /** 关闭当前弹窗（幂等）；队列中下一个弹窗自动接替 */
  close(): void
  /** 热更新选项（props / 文案 / 按钮 / 倒计时等） */
  update(options: Partial<PluginDialogOptions>): void
}

/** 监控面板环境（收窄只读面；面板实现住提供方应用工程） */
export interface MonitorPanelEnv {
  appId: string
  panelId: string
  /** 本应用插件面命令（与主界面同一权限；只在面板内只读取数） */
  appInvoke: <T = any>(command: string, ...args: any[]) => Promise<T>
  /** 本应用插件 KV 只读访问 */
  appStorageGet: <T = any>(key: string) => Promise<T | undefined>
  locale: string
  theme: string
  platform?: string
}

/** 监控面板句柄（monitor 切换页签 / 卸载时销毁） */
export interface MonitorPanelHandle {
  unmount(): Promise<void>
}

/** 提供方模块可选导出；未导出 = 没有该面板实现（不是错误） */
export type MountMonitorPanel = (
  root: HTMLElement,
  env: MonitorPanelEnv,
) => Promise<MonitorPanelHandle>

/** 应用设置面板装载环境（业务语义归应用，宿主只提供容器与能力面） */
export interface MountSettingsEnv {
  appId: string
  /** 本应用插件面命令（与主界面同一权限） */
  appInvoke: <T = any>(command: string, ...args: any[]) => Promise<T>
  /** 本应用插件 KV 读写（应用界面偏好 / 本地设置） */
  appStorageGet: <T = any>(key: string) => Promise<T | undefined>
  appStorageSet: (key: string, value: any) => Promise<void>
  appStorageDelete: (key: string) => Promise<void>
  locale: string
  theme: string
  platform?: string
}

/** 应用设置面板句柄 */
export interface MountSettingsHandle {
  unmount(): Promise<void>
  setTheme?(theme: string): void
  setLocale?(locale: string): void
}

/** 应用设置面板实现（应用包可选导出；未导出 = 声明了面板但实现缺失，装载显性失败） */
export type MountSettings = (
  root: HTMLElement,
  env: MountSettingsEnv,
) => Promise<MountSettingsHandle>

/** 全局悬浮球装载环境（与桌面 MountOverlayEnv 同构） */
export interface MountOverlayEnv {
  appId: string
  mountContract: string
  overlay: {
    /** 浮层契约版本（当前 '1'） */
    api: '1'
    /** 归一化位置（缺省 {1,1}） */
    position: { x: number; y: number }
    /** 浮球直径（px；宿主按 manifest 声明传入，缺省 52） */
    ballSize: number
    /** 位置回写（壳写壳偏好；拖拽抬手才调用） */
    onPositionChange: (position: { x: number; y: number }) => void
    /** 打开整页（壳执行 openApp；应用不直接改壳路由） */
    openFullView: () => void
  }
  appInvoke: <T = unknown>(command: string, ...args: unknown[]) => Promise<T>
  appStorageGet: <T = unknown>(key: string) => Promise<T | undefined>
  appStorageSet: (key: string, value: unknown) => Promise<void>
  appStorageDelete: (key: string) => Promise<void>
  locale: string
  theme: string
  platform?: string
}

/** 全局悬浮球句柄（壳随开关 / 应用运行态 / 主题变化调用） */
export interface MountOverlayHandle {
  unmount(): Promise<void>
  setTheme?(theme: string): void
  setLocale?(locale: string): void
  /** 前台态：false = 应用运行面接管，浮球暂停显示 */
  setActive?(active: boolean): void
  /** 壳设置里重置位置 / 外部更新偏好时同步浮球落点 */
  setPosition?(position: { x: number; y: number }): void
}

/** 全局悬浮球实现（应用包可选导出；声明了浮层但实现缺失时装载显性失败） */
export type MountOverlay = (
  root: HTMLElement,
  env: MountOverlayEnv,
) => Promise<MountOverlayHandle>

/**
 * UI 注册表
 *
 * 票 2026-10-10 批次 C2 整面退役：`registerToolboxPage` / `registerNavTab` /
 * `registerTerminalToolbarItem` / `registerTerminalView` 及其描述符类型已删除。
 * 应用在宿主壳内**只有一种运行面形态**——`registerSurface`；应用内页签与子页走本表
 * 保留的 `registerRoute` + `openPage`，不占宿主导航形态。旧插件若仍调用已退役方法，
 * 宿主在调用点显式抛错（fail-visible），不做「查不到就静默忽略」。
 */
export interface UIRegistry {
  /**
   * 装载其他应用注册的自定义监控面板（monitor 统一壳用；宿主中介）。
   * 只 import 提供方前端模块并调用其 `mountMonitorPanel`，不激活其后端。
   */
  mountMonitorPanel(
    container: HTMLElement,
    appId: string,
    panelId: string,
  ): Promise<MonitorPanelHandle>
  /** 宿主壳运行面（/mobile/shell 的应用运行屏；appId = 插件 id 由宿主代填）。
   *  应用自持整个运行面——含底部导航与页签，壳不向其内加壳 chrome。 */
  registerSurface(surface: ShellSurfaceContribution): Disposable
  /** 宿主壳首页快捷卡片（应用自持内容；壳 Home 屏渲染，appId 由宿主代填） */
  registerSlot(slot: ShellSlotContribution): Disposable
  /**
   * 订阅宿主投递的应用内入口意图（快捷卡片点击等；载荷由应用自持）。
   *
   * 订阅**之前**到达的意图由宿主按 appId 排队，订阅时按序补投（运行面晚于
   * 点击创建时不会丢）；应用停用 / 卸载 / 运行面销毁时队列清空，旧意图不会在
   * 下一次打开时突然生效。Disposable.dispose = 取消订阅。
   */
  onSurfaceIntent(handler: (intent: ShellSurfaceIntent) => void): Disposable
  /** 宿主壳胶囊菜单附加项（appId 由宿主代填） */
  registerCapsuleItem(item: ShellCapsuleItem): Disposable
  /** 动态注册插件路由（宿主 addRoute 至 /mobile/plugins/{pluginId}/{id}；Disposable.dispose = removeRoute 撤销） */
  registerRoute(route: PluginRouteDescriptor): Disposable
  /** 整体跳转到本插件已注册路由；返回入口页用 goBack 或宿主页头返回按钮 */
  openPage(routeId: string): void
  /** 返回上一页（router.back） */
  goBack(): void
  /** 监听 Android 系统返回键（仅 Android 真机触发；有订阅者时系统返回不再执行默认的
   *  webview 后退/退出，改由回调接管）。
   *  回调自行决定行为：应用自持的二级页 / 浮层在这里逐级收掉（回到应用主页面后不再
   *  消费，交平台兜底）；**返回 true 表示本次已消费**——不消费
   *  （返回 undefined / false）时返回会交给平台兜底（宿主壳回退到上一屏，主屏无兜底
   *  则退出应用），因此应用在「自己已到头」的分支上不要返回 true，否则用户按返回无反应。
   *  载荷 canGoBack = webview 自身是否有历史（需要时可用它恢复默认后退）。
   *  非 Android（dev-shell / iOS）静默降级为永不触发；Disposable.dispose = 取消监听，
   *  最后一个订阅者取消后恢复系统默认返回行为。 */
  onBackPressed(handler: (payload: { canGoBack: boolean }) => boolean | void): Disposable
  /** 全局弹窗（宿主统一渲染遮罩/卡片/倒计时/按钮/路由跳转；见 PluginDialogOptions） */
  showDialog(options: PluginDialogOptions): PluginDialogHandle
}

/** 事件 API */
export interface EventAPI {
  on(event: string, handler: (...args: any[]) => void): Disposable
  emit(event: string, ...args: any[]): void
}

/** 存储 API */
export interface StorageAPI {
  get<T = any>(key: string): Promise<T | undefined>
  set(key: string, value: any): Promise<void>
  delete(key: string): Promise<void>
}

// ==================== System API ====================

/** 系统 API — 宿主 OS 级文件操作（需 system:open 权限） */
export interface SystemAPI {
  /** 用系统查看器打开本地文件（传输完成「打开本地文件」；Android ACTION_VIEW） */
  openFile(path: string, displayName?: string): Promise<void>
  /** 用系统文件管理器打开文件所在目录（历史记录「打开所在文件夹」；
   * Android FileProvider 暴露父目录 + ACTION_VIEW，需 system:open 权限） */
  revealInDir(path: string): Promise<void>
  /** 按文件名打开接收文件的所在目录（历史「打开所在文件夹」真机路径；
   * 接收落点不在 wire 上，宿主 MediaStore 公共下载按 displayName 命中 →
   * primary:Download 目录，未命中回退 app 私有下载目录；需 system:open 权限） */
  revealReceivedFileLocation(fileName: string): Promise<void>
  /** 引导开启「所有文件访问」权限（打开系统公共 Download 目录需要
   * MANAGE_EXTERNAL_STORAGE，无运行时弹窗只能跳系统设置页手动开启；
   * 未授权时跳转系统授权页并在无该页面的 ROM 兑底应用详情页），返回
   * 跳转前的授权状态；授权后用户重试 revealReceivedFileLocation 即达；
   * 需 system:open 权限） */
  requestAllFilesAccess(): Promise<boolean>
  /** 打开系统公共下载目录（设置页下载目录区「打开」，核对文件是否落盘；
   * 目标为系统 Download 目录（ExternalStorageProvider 树 URI），未授予
   * 「所有文件访问」时报 needs_all_files_access，前端据此引导授权；
   * 需 system:open 权限） */
  openDownloadDir(): Promise<void>
}

// ==================== 插件开发期领域数据（dev-shell mock 协议） ====================

/**
 * 插件开发期领域数据（dev-shell mock 协议，仅浏览器 dev 环境消费）。
 *
 * 与"宿主能力 mock"（会话/对话框/事件/HTTP 接口等，固定在 dev-shell 内实现）区分：
 * 本协议只承载各插件自己的业务演示数据，由插件入口导出 devMock，dev-shell
 * 加载插件时按 pluginId 注册、按需取用。
 *
 * SDK 只约定「入口导出 devMock」的通用容器协议，不感知任何插件领域细节：
 * 各插件自有类型（任务队列种子 / 文件传输对等与传输域种子等）
 * 由插件工程自行定义；dev-shell 消费时 cast 到插件自有形状。
 * 真实宿主忽略该字段（多余导出对 activate 无影响），插件无需条件编译。
 */
export type PluginDevMock = Record<string, unknown>

/** 国际化 API */
export interface I18nAPI {
  registerMessages(locale: string, messages: Record<string, unknown>): void
  t(key: string, params?: Record<string, unknown>): string
}

/** 生命周期 API（onTerminalInput/onTerminalOutput 已随票 15 阶段 B 退役） */
export interface LifecycleAPI {
  onAppStartup(handler: () => void): Disposable
  onAppShutdown(handler: () => void): Disposable
  onAuthSuccess(handler: () => void): Disposable
  onDisconnect(handler: (reason: string) => void): Disposable
  onSessionCreated(handler: (sessionId: string) => void): Disposable
  onSessionStopped(handler: (sessionId: string) => void): Disposable
}

/** 应用更新检查的拒绝 / 失败原因（展示层按 key 翻译；params 只承载版本号等非技术值） */
export interface AppUpdateReason {
  key: string
  params?: Record<string, string>
}

/**
 * 应用更新检查结果（宿主默认实现返回；SDK 默认设置卡直接展示）
 *
 * 宿主侧已经完成「取 Release → 校验身份/完整性 → 兼容性判定」，插件只消费状态。
 * `available` 表示有新版本且兼容；`incompatible` 只给原因，绝不提供更新动作。
 */
export interface AppUpdateCheckResult {
  status: 'idle' | 'checking' | 'up-to-date' | 'available' | 'incompatible' | 'error'
  latestVersion?: string
  currentVersion?: string
  reason?: AppUpdateReason
}

/** 应用更新能力（宿主默认实现；appId 与凭据已由宿主绑定） */
export interface AppUpdateAPI {
  /** 检查本应用更新；失败已由宿主归一化为 `status: 'error'`，不抛技术错误 */
  check(): Promise<AppUpdateCheckResult>
}

/** 插件上下文 */
export interface PluginContext {
  readonly id: string
  readonly commands: CommandRegistry
  readonly session: SessionAPI
  readonly ui: UIRegistry
  readonly events: EventAPI
  readonly storage: StorageAPI
  readonly i18n: I18nAPI
  readonly lifecycle: LifecycleAPI
  readonly logger: LoggerAPI
  /** 对话框（弹窗扩展性） */
  readonly dialogs: DialogAPI
  /** 系统通知 */
  readonly notifications: NotificationAPI
  /** 系统 API（需 system:open 权限） */
  readonly system: SystemAPI
  /** 生命周期状态上报（启用成功/失败） */
  readonly status: StatusAPI
  /** 应用更新检查（宿主统一默认实现；可选——旧宿主 / dev-shell 可不提供） */
  readonly appUpdate?: AppUpdateAPI
  /**
   * 通用应用调用桥（可选：仅 manifest 声明 `apps:control` 时注入，票 03 / spec §4.2）。
   *
   * **新增可选字段属兼容变更**：旧宿主不注入 = 无此能力，应用必须显性提示「未授权」
   * 并给出去哪里开启。宿主只做白名单与审计，不解释工具结果、不持有 AI 状态。
   *
   * 字段可变（非 `readonly`）：宿主在 `createPluginContext` 装配阶段按权限
   * 注入（同一对象后续不再改动），标 `readonly` 会让注入点无法赋值。
   */
  apps?: AppControlAPI
  readonly _disposables: Disposable[]
}

/** 插件入口模块约定 */
export interface PluginModule {
  activate(context: PluginContext): Promise<void>
  deactivate?: () => Promise<void>
  /**
   * 可选：自定义监控面板实现（由 monitor 统一壳经宿主中介装载）。
   * 只在面板装载时调用，不要求 activate 先执行；面板自行处理后端未运行的情况。
   */
  mountMonitorPanel?: MountMonitorPanel
  /**
   * 可选：应用设置面板实现（由宿主设置页经 loader 装载）。
   * 只在设置面板打开时调用，要求应用已激活（面板命令与主界面同一权限）。
   */
  mountSettings?: MountSettings
  /**
   * 可选：全局悬浮球实现（由壳级浮层宿主装载）。
   * 只在浮球开启时调用，要求应用已激活（浮球与主界面同一权限）。
   */
  mountOverlay?: MountOverlay
  /** dev-shell 领域数据（见 PluginDevMock）；真实宿主忽略 */
  devMock?: PluginDevMock
}
