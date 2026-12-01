/**
 * @binblink/wasmnest-plugin-sdk-desktop 类型定义
 *
 * 插件系统所有公开类型 — 插件通过此包引用，无需依赖宿主源码
 *
 * desktop-host-frontend-downsink（2026-10-17）：宿主前端整树退役，原双写副本
 * 宿主侧 `wasmnest-desktop/src/plugin/types.ts` 随之删除——本文件成为桌面端唯一真源。
 */

// ==================== 基础类型 ====================

/** Disposable 接口 — 用于资源清理 */
export interface Disposable {
  dispose(): void
}

/**
 * 插件产物形态（语言无关三形态，2026-10-26 语义重定义，wasmnest-apps#21）
 *
 * 词汇只表达形态（是否携带 wasm 后端 / 前端产物），不表达后端语言。
 * 旧值 rust / rust-ts / ts-only 已退役：manifest-validate 点名拒绝并给出迁移出路。
 */
export type PluginType = 'frontend' | 'backend' | 'full'

/**
 * 组件装配角色（manifest `type` 字段，core-plugin-manager · ADR 0032）
 *
 * 三层加载顺序固定 `L1 → L2 → L3`：
 * - `basic-service`（L1）：引擎域组件，提供 host-* 同形能力，最先激活；
 * - `internal-business`（L2）：宿主网关的裁决依赖方（宿主**主动调它**）；
 * - `business-app`（L3）：业务应用面，缺省。
 *
 * 历史拼写 `system` / `application` 仍被宿主按别名解析（只影响反序列化），
 * 新声明一律用上面的三个值。
 */
export type PluginKind = 'basic-service' | 'internal-business' | 'business-app'

/**
 * 实例生命周期策略（manifest `lifecycle` 字段，ADR 0032）
 *
 * 正交于装配角色：角色管「装配在哪一层」，本字段管「实例活多久」。
 * `ephemeral` = 业务 worker（无页面、即用即弃；存在理由是避开 wasm 线性内存
 * 单调增长撞单实例限额）。**本期只预留类型**，宿主加载期与构建链均显式拒绝声明。
 */
export type InstanceLifecycle = 'persistent' | 'ephemeral'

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

/** 插件描述文件 (plugin.json) 结构 */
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
  /** WASM 库文件名（携带 wasm 后端的形态使用：backend / full；键名暂保留历史拼写，见 wasmnest-apps#21 键位子决策） */
  rustLibrary?: string
  /** 插件图标：图片路径（相对插件目录）或内联 SVG 标记 */
  icon?: string
  permissions: string[]
  contributes: PluginContributes
  /**
   * 组件装配角色：`basic-service`（L1）/ `internal-business`（L2）/
   * `business-app`（L3，缺省）。缺省 L3，旧插件零迁移。
   */
  type?: PluginKind
  /**
   * 实例生命周期策略：`persistent`（缺省）/ `ephemeral`（即用即弃 worker）
   *
   * `ephemeral` 目前**只预留类型**（ADR 0032 §6）：宿主的一次性实例机制与
   * 调度框架未落地，声明即在加载期与构建链被显式拒绝（不静默当常驻处理）。
   */
  lifecycle?: InstanceLifecycle
  /**
   * 运行期传输租约声明（manifest `backgroundTransport`，服务端型应用）
   *
   * `true` = 应用**运行期间**（启动成功 → 停用 / Error）持有宿主传输面
   * （`net.transport`：WS + HTTP 同端口 + mDNS 广播）租约；**界面挂载 / 卸载
   * 不再是其生死开关**（服务端属性跟应用启动走，不跟界面槽走）。代价是整段
   * 运行期对外可达，故必须显式 opt-in，并在 `permissions` 声明 `ws:server` /
   * `network:http` 至少一个——构建期与宿主加载期双侧校验，缺权限即拒。
   *
   * 缺省 `false` = 既有行为：界面打开才 acquire，关闭最后一个界面即停播。
   */
  backgroundTransport?: boolean
  /**
   * 应用更新源声明（manifest `update`；缺省 = 不参与更新检查）
   *
   * 宿主按本段解析 GitHub 发布仓 / tag 前缀 / 资产 slug；缺省字段收敛到官方
   * 应用仓命名约定。第三方应用可声明自己的 repo / tagPrefix / slug。
   */
  update?: PluginUpdateDecl
  /**
   * 能力依赖声明（应用插件消费的能力名，WIT host-* 接口名）
   *
   * 宿主激活时校验：每个依赖必须已有提供者（宿主原语或已激活的 L1 基础服务），
   * 缺失即激活失败并指明能力名。缺省空数组 = 无依赖。
   */
  dependencies?: string[]
  /**
   * 单插件 Store 资源上限覆盖请求（core-config × core-security）
   *
   * 重型插件可请求更大的燃料预算/线性内存；未设置的字段继承内核配置。
   * 最终值由宿主安全模块仲裁：逐字段取 min（请求值、内核配置值、编译期
   * 硬上限）——插件只能自我收紧，放宽请求被钳回上限。缺省 = 全部继承。
   */
  resourceOverrides?: ResourceOverrides
  /**
   * 单插件在册 `host-pty` 句柄数上限声明（会话引擎下沉 P1 / H1）
   *
   * 缺省 = 内核默认档（8 条）。业务会话由插件经 `host-pty.spawn` 自持 PTY 后，
   * 「用户可开多少终端」是属主插件的产品档位，不再是单一内核常量。
   * 区间上限由宿主内核常量仲裁（越界在**加载期**拒绝、不夹取）；构建期只校形态。
   */
  ptyQuota?: number
  /**
   * WASI 预打开目录声明（manifest `wasiPreopenDirs`，**仅 worker 类别可用**，ADR 0034）
   *
   * 主 wasm-app 文件访问一律走宿主 `host-fs` 授权机制（manifest permissions 声明
   * `fs:read` / `fs:write`，目录经 `fs_request_auth` / preauth 授权并持久化），不再
   * 使用 WASI preopen。本字段为 worker 类别（`lifecycle: ephemeral`，ADR 0032 L3.b
   * 预留）保留：worker 未实现期间（ephemeral 本身被拒）它对一切 manifest 不可达——
   * 非 worker 声明在构建期与宿主加载期双侧显性拒绝。
   *
   * 条目两形态：裸路径字符串 = 可写挂载（既有形态，零迁移）；
   * `{ path, readonly: true }` = 只读挂载。宿主实例化时逐项过授权
   * （无弹窗的 is_granted）后才挂载，未授权目录无论哪一档都挂不上——
   * 只读档收紧的是 guest 的写能力，不是免授权通道。
   *
   * 缺省空 = 无预打开。支持 `${home}` 展开为主目录。
   */
  wasiPreopenDirs?: WasiPreopenDir[]
}

/**
 * 一条 WASI 预打开目录声明（manifest `wasiPreopenDirs` 的对象形态）
 *
 * `readonly` 缺省 = 可写，与改造前行为一致；只有显式 `true` 才挂只读档。
 * 未知字段会被宿主判为非法条目（整份 manifest 解析失败），不要往里加键。
 */
export interface WasiPreopenDirDecl {
  /** 主机路径，支持 `${home}` 前缀 */
  path: string
  /** `true` = 只读挂载；缺省 / `false` = 可写 */
  readonly?: boolean
}

/** WASI 预打开目录声明条目：裸路径（可写）或 `{ path, readonly }` 对象 */
export type WasiPreopenDir = string | WasiPreopenDirDecl

/**
 * 单插件 Store 资源上限覆盖请求（manifest `resourceOverrides`）
 *
 * 字段可选：未设置即继承内核配置；设置即请求值，宿主仲裁后生效
 * （见 `PluginManifest.resourceOverrides`）。
 */
export interface ResourceOverrides {
  /** 单次导出调用燃料预算（指令数） */
  fuelPerCall?: number
  /** 线性内存上限（字节） */
  maxMemoryBytes?: number
  /** 表元素上限 */
  maxTableEntries?: number
  /** 单 Store 核心实例数上限 */
  maxInstances?: number
  /** 单 Store 线性内存数量上限 */
  maxMemories?: number
  /** 单 Store 表数量上限 */
  maxTables?: number
}

/** 插件配置声明 */
export interface PluginConfiguration {
  title: string
  properties: Record<string, ConfigProperty>
}

/** 配置属性定义 */
export interface ConfigProperty {
  type: 'string' | 'number' | 'boolean'
  title: string
  description?: string
  default?: any
  enum?: string[]
}

/** 插件扩展点声明 */
export interface PluginContributes {
  commands: CommandContribution[]
  views: ViewContribution[]
  terminal?: TerminalContribution
  toolProviders: ToolProviderContribution[]
  fileHandlers: FileHandlerContribution[]
  /**
   * 插件 HTTP 端点清单（`_http_endpoint` 的路径白名单 + 认证档位，票 08）。
   * 条目为相对路径段（不含 `/api/plugin/<插件 id>/` 前缀）。宿主**只认声明**：未声明
   * 的路径 404，未声明清单等于没有 HTTP 面（票据 03 的「前缀内 ANY 放行」过渡策略已退役）。
   * 条目可写成对象以声明档位；缺 `auth` 即最严档 `jwt`，免凭证必须逐条显式写 `none`。
   */
  httpEndpoints?: HttpEndpointContribution[]
  wsEndpoints?: WsEndpointContribution[]
  configuration?: PluginConfiguration
  lifecycle?: LifecycleContribution
  /** 自定义监控面板声明（monitor 统一壳消费；实现住提供方应用工程） */
  monitorPanels?: MonitorPanelContribution[]
  /**
   * 助手能力描述符（通用应用调用桥，票 01 / spec §4.2）：本应用声明「可被系统助手
   * 调用」的命令。宿主据此在 `AppControlAPI.list()` 暴露给持有 `apps:control` 的应用，
   * 并在 `invoke()` 做白名单校验。描述符不含任何 AI / 人格 / 会话 / 模型字段——
   * 只是「这个命令可被助手以何种风险等级调用」的通用声明。
   */
  assistantTools?: AssistantToolDescriptor[]
  /**
   * 全局入口声明（`ui:globalEntry` 权限门控，票 01 / spec §4.3）：本应用在壳的
   * 全局入口区登记一个入口。入口只对「已安装、已启用、激活成功」的应用渲染；
   * 停用 / 卸载 / 未声明权限 / 用户关闭即消失。壳不解释入口语义（不产多任务卡，
   * 服务型应用现行口径）。
   */
  globalEntries?: GlobalEntryContribution[]
  /**
   * 全局浮层声明（`ui:globalEntry` 权限门控）：应用在壳级常驻容器中装载一个
   * 浮球 / 小窗入口。壳只做声明解析、门控、装载与层级仲裁，不解释浮层内容。
   * 实现由应用包可选导出 `mountOverlay` 提供。
   */
  globalOverlay?: GlobalOverlayContribution
  /**
   * 应用设置面板声明：应用在宿主「设置 → 应用设置」模块区域登记一块设置面板。
   * 壳只提供卡片容器与装载环境，面板内容由应用包可选导出 `mountSettings` 提供。
   */
  settingsPanel?: SettingsPanelContribution
}

/** 自定义监控面板声明（只登记元数据） */
export interface MonitorPanelContribution {
  id: string
  title: string
  /** 排序权重（小者靠前；缺省 100） */
  order?: number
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

/**
 * 应用描述符（`AppControlAPI.list()` 返回条目）
 *
 * 只含「应用身份 + 声明给助手的能力」；不含任何 AI / 会话 / 模型字段。
 */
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
  /**
   * 壳内置图标名（如 `ai`）：顶栏入口优先渲染该 glyph，避免依赖应用图片资源。
   * 未知名称在运行期回落到 `icon` / 壳通用图标。
   */
  glyph?: string
  /** 排序权重（缺省 100；小者靠前） */
  order?: number
}

/**
 * 全局浮层声明（`contributes.globalOverlay`）
 *
 * 一个应用至多声明一个浮层；多应用同时声明时壳按 `order` 最小者装载，其余抑制。
 */
export interface GlobalOverlayContribution {
  id: string
  title: string
  /** 壳内置图标名（设置卡 / 顶栏用） */
  glyph?: string
  /** 应用自带图标文件名（壳回退用） */
  icon?: string
  /** 排序权重（缺省 100；小者优先） */
  order?: number
  /** 浮球直径（px；缺省 52） */
  ballSize?: number
}

/**
 * 应用设置面板声明（`contributes.settingsPanel`）
 *
 * 壳在设置页「应用设置」模块区域渲染一张卡片，并动态装载应用导出的
 * `mountSettings(root, env)`。面板内容的业务语义完全归应用。
 */
export interface SettingsPanelContribution {
  id: string
  /** 卡片标题（缺省用应用显示名） */
  title?: string
  /** 排序权重（缺省 100；小者靠前） */
  order?: number
  /** 面板摘要（设置卡副标题） */
  description?: string
}

/** HTTP 端点认证档位（与 WS 端点注册面同一张词汇表，票 08） */
export type EndpointAuthTier = 'none' | 'jwt'

/**
 * 一条 HTTP 端点声明：纯路径段（档位取宿主最严缺省）或带 `auth` 的对象形态。
 * 与 Rust 侧 `HttpEndpointContribution`（serde untagged）逐形对应。
 */
export type HttpEndpointContribution = string | { path: string; auth?: EndpointAuthTier }
export type WsEndpointContribution = string | { path: string; auth?: EndpointAuthTier }

/** 生命周期扩展点声明 */
export interface LifecycleContribution {
  onStartup?: boolean
  onShutdown?: boolean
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
  type: 'sidebar' | 'toolbox' | 'statusbar'
  title: string
  component: string
  icon?: string
}

/** 终端扩展点 */
export interface TerminalContribution {
  inputHandlers: string[]
  outputParsers: string[]
}

/** 外部工具扩展点 */
export interface ToolProviderContribution {
  id: string
  name: string
  endpoint: string
}

/** 文件处理扩展点 */
export interface FileHandlerContribution {
  id: string
  extensions: string[]
  viewer: string
  icon?: string
}

// ==================== UI 描述符 ====================

/** 侧边栏面板描述符 */
export interface SidebarPanelDescriptor {
  id: string
  title: string
  /** SVG path d 属性字符串（Heroicons outline 风格，stroke-width=2，viewBox=0 0 24 24）
   * 与宿主内置菜单共用同一图标体系，可包含多个 M 子路径组合成完整图标 */
  icon?: string
  /** 菜单排序值，升序排列（越小越靠前），缺省 600。
   * 宿主内置菜单只剩恒最末的插件管理(9998) / 设置(9999)（业务槽位已随票 13/14
   * 下沉插件，宿主无内置业务入口）；插件目录按自身 order 排布，同域其余项取 +1/+10。
   * 同值按注册先后排列。 */
  order?: number
  component: any
}

/** 工具箱页面描述符 */
export interface ToolboxPageDescriptor {
  id: string
  title: string
  /** SVG path d 属性字符串（Heroicons outline 风格，stroke-width=2，viewBox=0 0 24 24） */
  icon?: string
  /** 菜单排序值，升序排列（越小越靠前），缺省 600。
   * 与宿主内置菜单共用同一排序空间，可插入任意内置项之间 */
  order?: number
  component: any
}

/** 设置分组描述符（插件往宿主设置页贡献一个分组，需 `ui:settings` 权限） */
export interface SettingsSectionDescriptor {
  id: string
  /** 分组标题的 i18n key，相对插件自身命名空间
   * （宿主按 `${pluginId}.${titleKey}` 解析，与 `context.i18n.t` 同一前缀规则；
   * 未注册该 key 时 vue-i18n 回退显示 key 本身） */
  titleKey: string
  /** SVG path d 属性字符串（Heroicons outline 风格，stroke-width=2，viewBox=0 0 24 24） */
  icon?: string
  /** 排序值，升序排列（越小越靠前），缺省与其余贡献面一致（600）。
   * 与宿主内置分组共用同一排序空间，可指定任意值插入内置分组之间；同值按注册先后排列 */
  order?: number
  /** 分组内容组件：只渲染卡片正文，外层 `<section>` 与标题由宿主统一渲染（保证与内置分组像素一致） */
  component: any
}

/** 状态栏项描述符 */
export interface StatusBarItemDescriptor {
  id: string
  label: string
  icon?: string
  onClick?: () => void
}

// ==================== 全局弹窗（桌面宿主通用能力） ====================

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

/** 输入扩展描述符 */
export interface InputExtensionDescriptor {
  id: string
  label: string
  icon?: string
  onActivate?: () => void
}

/** 终端工具栏项描述符 */
export interface TerminalToolbarItemDescriptor {
  id: string
  label: string
  icon?: string
  onClick?: () => void
}

/** 标题栏项描述符 */
export interface TitleBarItemDescriptor {
  id: string
  label: string
  icon?: string
  onClick?: () => void
}

/** 页面工具栏项描述符 — 注入到指定页面的工具栏页头右操作区 */
export interface PageToolbarItemDescriptor {
  /** 目标页面标识：sessions / devices / history / plugins / plugin-config / server / settings / terminal */
  target:
    | 'sessions'
    | 'devices'
    | 'history'
    | 'plugins'
    | 'plugin-config'
    | 'server'
    | 'settings'
    | 'terminal'
  id: string
  label: string
  icon?: string
  onClick?: () => void
}

/** 文件处理器描述符 */
export interface FileHandlerDescriptor {
  id: string
  extensions: string[]
  component: any
}

/** HTTP 请求处理器 */
export interface RequestHandler {
  (req: { method: string; path: string; body: any; headers: Record<string, string> }): Promise<{
    status: number
    body: any
  }>
}

// ==================== PluginContext API ====================

/** 命令注册表 */
export interface CommandRegistry {
  register(id: string, handler: (...args: any[]) => any): Disposable
  execute(id: string, ...args: any[]): Promise<any>
}

/** 终端 API（需 terminal:* 权限） */
export interface TerminalAPI {
  sendInput(sessionId: string, text: string): Promise<void>
  onOutput(handler: (sessionId: string, data: string) => void): Disposable
  onInput(handler: (sessionId: string, text: string) => string | null): Disposable
}

/** 会话 API（需 session:* 权限） */
export interface SessionAPI {
  list(): Promise<any[]>
  get(sessionId: string): Promise<any>
  onStatusChange(handler: (event: any) => void): Disposable
  /**
   * 预测宿主终端窗口的初始网格（宿主窗口几何 + 字体测量 + 整体缩放）。
   *
   * 供插件在启动会话前把 `cols` / `rows` 交给 `create-with-spec`——终端窗口本体、
   * 创建尺寸与渲染管线留宿主（spec D3），预测规则必须与窗口创建规则同源，故留在
   * 宿主一处实现而不在插件复刻。任一环节不可用（非 Tauri 环境 / 字体未就绪）返回
   * `null`，调用方不传尺寸、由宿主兜底默认网格。
   */
  predictTerminalSize(): Promise<{ cols: number; rows: number } | null>
  /**
   * 打开（或聚焦）宿主终端窗口——宿主既有路由深链 `/terminal-window/:sessionId`。
   *
   * 窗口几何、贴靠、就绪事件与关闭一律留宿主；插件只触发，不自建窗口、不自带渲染管线。
   *
   * @returns `true` = 新建窗口（尚在就绪中，调用方宜显示 loading）；`false` = 既有窗口已聚焦
   */
  openTerminal(session: { id: string; name: string }): Promise<boolean>
  /**
   * 关闭宿主终端窗口（幂等：窗口不存在时静默返回）。
   *
   * 会话停止 / 删除时由调用方触发——「何时该关窗」是插件侧的编排决策。
   */
  closeTerminal(sessionId: string): Promise<void>
  /**
   * 该会话是否已有打开的终端窗口（宿主窗口登记事实，同步）。
   *
   * 调用方据此决定「先聚焦（无需 loading）还是新建（显示就绪 loading）」——
   * 与宿主会话页原行为同口径。
   */
  isTerminalOpen(sessionId: string): boolean
}

/** UI 注册表（需 ui:* 权限） */
export interface UIRegistry {
  registerSidebarPanel(panel: SidebarPanelDescriptor): Disposable
  registerToolboxPage(page: ToolboxPageDescriptor): Disposable
  /**
   * 注册一个可由插件页路由直达、但**不进入侧边栏菜单**的页面
   * （viewType 'page'，宿主全量注册表可见、sidebar/toolbox 菜单投影不含）。
   * 仍经 `/plugin/sidebar/:pluginId/:viewId` 路由渲染——适合「从某页内进入的
   * 二级页面 / 深链直达」场景（票 14 收尾：连接历史不再占侧边栏，改经设备列表入口）。
   * order 字段在非菜单页面无排序意义，可省略。
   */
  registerPage(page: SidebarPanelDescriptor): Disposable
  registerStatusBarItem(item: StatusBarItemDescriptor): Disposable
  registerInputExtension(ext: InputExtensionDescriptor): Disposable
  registerTerminalToolbarItem(item: TerminalToolbarItemDescriptor): Disposable
  registerTitleBarItem(item: TitleBarItemDescriptor): Disposable
  registerPageToolbarItem(item: PageToolbarItemDescriptor): Disposable
  registerFileHandler(handler: FileHandlerDescriptor): Disposable
  /** 往宿主设置页贡献一个分组（见 SettingsSectionDescriptor；权限 ui:settings） */
  registerSettingsSection(section: SettingsSectionDescriptor): Disposable
  /** 全局弹窗（宿主统一渲染遮罩/卡片/倒计时/按钮/路由跳转；见 PluginDialogOptions） */
  showDialog(options: PluginDialogOptions): PluginDialogHandle
}

/** 事件 API */
export interface EventAPI {
  on(event: string, handler: (...args: any[]) => void): Disposable
  emit(event: string, ...args: any[]): void
}

/** 存储 API（默认授予） */
export interface StorageAPI {
  get<T = any>(key: string): Promise<T | undefined>
  set(key: string, value: any): Promise<void>
  delete(key: string): Promise<void>
  flush(): Promise<void>
}

/** HTTP API（需 network:http 权限） */
export interface HttpAPI {
  registerEndpoint(path: string, handler: RequestHandler): Disposable
}

/** 国际化 API — 插件访问宿主 i18n 能力 */
export interface I18nAPI {
  /** 获取宿主 i18n 实例（vue-i18n I18n 对象） */
  getI18n(): any
  /** 注册插件翻译到宿主 i18n（自动添加插件 ID 前缀隔离） */
  registerMessages(locale: string, messages: Record<string, unknown>): void
  /** 翻译快捷方法（自动添加插件 ID 前缀） */
  t(key: string, params?: Record<string, unknown>): string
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

/** 插件上下文 — 插件访问宿主能力的唯一通道 */
export interface PluginContext {
  readonly id: string
  readonly extensionPath: string
  readonly commands: CommandRegistry
  readonly terminal: TerminalAPI
  readonly session: SessionAPI
  readonly ui: UIRegistry
  readonly events: EventAPI
  readonly storage: StorageAPI
  readonly http: HttpAPI
  /** 国际化 API */
  readonly i18n: I18nAPI
  /** 应用更新检查（宿主统一默认实现；可选——旧宿主 / dev-shell 可不提供） */
  readonly appUpdate?: AppUpdateAPI
  /** 内部：所有 Disposable 收集器 */
  readonly _disposables: Disposable[]
}

/** 插件入口模块约定 */
export interface PluginModule {
  activate(context: PluginContext): Promise<void>
  deactivate?: () => Promise<void>
  /** dev-shell 领域种子数据（见 PluginDevMock）；真实宿主忽略，无需条件编译 */
  devMock?: PluginDevMock
}

// ==================== devMock 协议（dev-shell 领域种子数据） ====================
//
// 种子数据由插件工程持有（入口导出 devMock），dev-shell 只做通用接线：
// loader 按 pluginId 注册，mock 命令实现消费种子返回演示值。
// 真实宿主忽略多余导出，与移动端 SDK 同构。
//
// SDK 只约定「入口导出 devMock」的通用容器协议，不感知任何插件领域细节：
// 各插件自有类型（文件传输对等/传输域种子等）由插件工程自行定义，
// dev-shell 消费时 cast 到插件自有形状。

/** 插件 dev-shell 演示数据（通用容器；具体子域类型由各插件工程持有） */
export type PluginDevMock = Record<string, unknown>

/** 插件运行时状态
 *
 * 线协议真源 = 共享内核 crate `packages/wasmnest-wasm-core/src/manifest.rs` 的
 * `PluginState`（`#[serde(tag = "state", rename_all = "camelCase")]`）——宿主命令返回
 * 的 JSON 是 camelCase（`{state:'activated'}` / `{state:'needsApproval'}` …），
 * 插件前端消费状态时必须按线上值分支。
 */
export type PluginState =
  | { state: 'loaded' }
  | { state: 'activating' }
  | { state: 'activated' }
  | { state: 'degraded'; error: string }
  | { state: 'needsApproval' }
  | { state: 'error'; error: string }
  | { state: 'deactivated' }

/** 插件信息（从后端获取） */
export interface PluginInfo {
  id: string
  name: string
  /** 本地化展示名（manifest `nameI18n` 原样透传） */
  nameI18n?: Record<string, string>
  version: string
  description: string
  author: string
  main: string
  pluginType: PluginType
  /** WASM 库文件名（携带 wasm 后端的形态使用：backend / full；键名暂保留历史拼写，见 wasmnest-apps#21 键位子决策） */
  rustLibrary?: string
  permissions: string[]
  state: PluginState
  extensionPath: string
  contributes: PluginContributes
  /** 插件图标（manifest.icon 透传，可为空） */
  icon?: string
  /** 插件来源：builtin / scanned / wasm */
  source: string
  /** 插件目录总大小（字节） */
  sizeBytes: number
  /** 安装时间（unix 毫秒，plugin.json mtime） */
  installedAt?: number
}
