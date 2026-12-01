/**
 * 设备壳纯逻辑助手（无 Vue 依赖，可直接单元测试）
 *
 * 全部为确定性纯函数：卡片 MRU 重排 / 关闭、展示态归并、待审批派生、
 * 通知计数、图标色调哈希。业务事实不落这里——应用数据在 useShellApps。
 */
import type { AppDisplayState, CardKey, HostNotif, SysPageId } from '../types'

/** 系统页清单（宿主自有面；nameKey/descKey 为 i18n key，非直接文案） */
export const SYS_PAGES: ReadonlyArray<{
  id: SysPageId
  nameKey: string
  descKey: string
  icon: string
}> = [
  { id: 'apps', nameKey: 'shell.sys.apps.name', descKey: 'shell.sys.apps.desc', icon: 'grid' },
  {
    id: 'services',
    nameKey: 'shell.sys.services.name',
    descKey: 'shell.sys.services.desc',
    icon: 'server',
  },
  { id: 'perms', nameKey: 'shell.sys.perms.name', descKey: 'shell.sys.perms.desc', icon: 'shield' },
  {
    id: 'settings',
    nameKey: 'shell.sys.settings.name',
    descKey: 'shell.sys.settings.desc',
    icon: 'gear',
  },
]

/** 系统页元数据（id → 条目）；未知 id 返回 undefined */
export function sysPageOf(id: string): (typeof SYS_PAGES)[number] | undefined {
  return SYS_PAGES.find((s) => s.id === id)
}

/**
 * 系统页二级页（父页卡内的子路由面，键 = `${pageId}/${sub}`）。
 *
 * 二级页**不进** SYS_PAGES：SYS_PAGES 是主屏系统网格与多任务的一级面清单，
 * 二级页只经父页入口卡跳转（如设置页「外观」入口），同一张系统页卡内切子路由，
 * 不另产卡。
 */
export const SYS_SUB_PAGES: Readonly<
  Record<string, { nameKey: string; descKey: string; icon: string }>
> = {
  'settings/appearance': {
    nameKey: 'shell.sys.appearance.name',
    descKey: 'shell.sys.appearance.desc',
    icon: 'theme',
  },
  'settings/shortcuts': {
    nameKey: 'shell.sys.shortcuts.name',
    descKey: 'shell.sys.shortcuts.desc',
    icon: 'bolt',
  },
}

/**
 * 应用设置二级页的子段前缀：`settings/app-<appId>`。
 *
 * 应用设置面板不进首设置页正文，与「外观」「快捷键」同构：首设置页只留入口卡，
 * 面板内容在二级页渲染。子段带 appId 保证多个应用的面板路由互不冲突。
 */
const APP_SETTINGS_SUB_PREFIX = 'app-'

/** 应用设置面板二级页的子段（如 `app-com.wasmnest.assistant`） */
export function appSettingsSub(appId: string): string {
  return `${APP_SETTINGS_SUB_PREFIX}${appId}`
}

/** 二级页子段 → 应用 id；不是应用设置子段或应用 id 为空时返回 null */
export function appIdOfAppSettingsSub(sub: string | undefined): string | null {
  if (!sub || !sub.startsWith(APP_SETTINGS_SUB_PREFIX)) return null
  const appId = sub.slice(APP_SETTINGS_SUB_PREFIX.length)
  return appId === '' ? null : appId
}

/**
 * 系统页二级页 → 父页路由（平台返回键与页头返回按钮共用同一判据）。
 *
 * 认两类二级页：{@link SYS_SUB_PAGES} 里登记的系统页，以及设置页下的应用设置
 * 面板页（`settings/app-<appId>`）。未登记的子段视为不可回父页，页头不显示返回、
 * 平台返回键也不进入二级页分支——两处入口对「能不能退」的判断必须同源。
 *
 * @returns 父页路由（如 `/sys/settings`）；不是二级页时返回 null
 */
export function sysParentRouteOf(path: string): string | null {
  const match = /^\/sys\/([^/]+)\/([^/?#]+)\/?$/.exec(path)
  if (!match) return null
  const pageId = match[1]
  const sub = match[2]
  if (SYS_SUB_PAGES[`${pageId}/${sub}`]) return `/sys/${pageId}`
  if (pageId === 'settings' && appIdOfAppSettingsSub(sub)) return `/sys/${pageId}`
  return null
}

// ==================== 卡片键 ====================

export function appCardKey(pluginId: string): CardKey {
  return `app:${pluginId}`
}

export function sysCardKey(pageId: string): CardKey {
  return `sys:${pageId}`
}

export function cardKind(key: CardKey): 'app' | 'sys' {
  return key.startsWith('app:') ? 'app' : 'sys'
}

export function cardId(key: CardKey): string {
  return key.slice(key.indexOf(':') + 1)
}

/** MRU 激活：最新在前，重复激活只重排不重复产卡（spec-c §1） */
export function mruActivate(cards: readonly CardKey[], key: CardKey): CardKey[] {
  return [key, ...cards.filter((k) => k !== key)]
}

/** MRU 移除 */
export function mruRemove(cards: readonly CardKey[], key: CardKey): CardKey[] {
  return cards.filter((k) => k !== key)
}

// ==================== 展示态（真实 PluginState 归并；主屏 chip 消费） ====================

// 应用运行态 → 壳展示态（AppDisplayState 五档）的归并逻辑在 useShellApps.ts
// （`mapDisplayState`，依赖 PluginState 词汇）；本文件只保留类型，不重复归并。

/** 展示态 → chip 文案 i18n key + 样式类（单表查：text/cls 同源永不漂移；
 *  未知态由使用方回退为「显示原值、无样式类」）。壳各组件（主屏卡片 / 应用管理页）
 *  共用本表，不再各自维护一份 text/cls 映射。 */
export const CHIP_META: Readonly<Record<string, { textKey: string; cls: string }>> = {
  running: { textKey: 'shell.state.running', cls: 'ok' },
  degraded: { textKey: 'shell.state.degraded', cls: 'warn' },
  dormant: { textKey: 'shell.state.dormant', cls: '' },
  approval: { textKey: 'shell.state.approval', cls: 'danger' },
  error: { textKey: 'shell.state.error', cls: 'danger' },
}

/** 展示态 chip 元数据查询（未知态返回 null，使用方按「原值 + 无样式类」回退） */
export function chipMetaOf(st: string): { textKey: string; cls: string } | null {
  return CHIP_META[st] ?? null
}

/**
 * 主屏应用图标状态点（用户 2026-10-20 裁决：绿点只能表示「这里有正在运行的应用会话」）。
 *
 * 判据 = 真实运行态（running / degraded）**且**有当前会话（打开过、卡片未摘）或
 * 显式自启。两条来源缺一不可：
 * - 没有运行态 → 不显示（dormant / approval / error 都不画点；审批用 `!` 徽标）；
 * - 有运行态但无会话、也未自启 → 不显示（角色驱动的后台实例不算「用户打开了应用」，
 *   否则 boot 后没点过的应用仍带绿点——这正是本次修复的假象）。
 *
 * 纯函数，直接单测；`hasSession` 由 useShellState 的卡片清单提供。
 */
export function appDotState(
  displayState: AppDisplayState,
  opts: { hasSession: boolean; autostart: boolean },
): 'running' | 'degraded' | null {
  if (displayState !== 'running' && displayState !== 'degraded') return null
  return opts.hasSession || opts.autostart ? displayState : null
}

// ==================== 待审批派生（2026-10-17 复活：真实 NeedsApproval 态） ====================

// 待审批过滤的**单一实现**在 useShellApps.ts 的 `approvalApps` computed（消费方需要
// 完整条目含 permissions 做审批通知文案）；本文件不再留一份只返回 `{id}` 的重复
// 纯函数（曾是死代码，仅测试引用——过滤行为由 useShellApps.test.ts「approvalApps 派生」覆盖）。

/** 通知计数 = 通知列表（审批派生恒 0，角标只计普通通知） */
export function notifCount(notifs: readonly HostNotif[]): number {
  return notifs.length
}

/** 高危权限位（manifest 声明里真正危险的位；进程/终端/输入/主库） */
export const HIGH_RISK_PERMISSIONS: ReadonlySet<string> = new Set([
  'process:run',
  'pty:spawn',
  'terminal:input',
  'database:main',
])

export function isHighRisk(perm: string): boolean {
  return HIGH_RISK_PERMISSIONS.has(perm)
}

// ==================== 应用图标色调（机制级，零产品映射） ====================

/** 壳内可用的图标底色档（tone-* 类，全部 color-mix 自既有语义 token） */
export const APP_TONES = ['primary', 'info', 'success', 'warning', 'mix'] as const
export type AppTone = (typeof APP_TONES)[number]

/**
 * 插件 id → 色调档（确定性哈希，双端一致）。
 *
 * 显式理由：原型按产品 id 硬编码色调映射（bedcode=primary 等）是
 * B5 业务默认值，宿主红线禁止——改为纯机制哈希，新增插件自动获得稳定配色，
 * 不因产品命名而特殊。
 */
export function toneOf(pluginId: string): AppTone {
  let h = 0
  for (let i = 0; i < pluginId.length; i++) {
    h = (h * 31 + pluginId.charCodeAt(i)) >>> 0
  }
  return APP_TONES[h % APP_TONES.length]
}

// ==================== 壁纸 ====================

/** 壁纸清单（宿主所有面共用；渐变真源是 style.css :root 的 --wall-*，这里只列 id 与 i18n key） */
export const WALLPAPERS: ReadonlyArray<{ id: string; nameKey: string }> = [
  { id: 'none', nameKey: 'shell.settings.background.wall.none' },
  { id: 'aurora', nameKey: 'shell.settings.background.wall.aurora' },
  { id: 'dune', nameKey: 'shell.settings.background.wall.dune' },
  { id: 'reef', nameKey: 'shell.settings.background.wall.reef' },
]

export const WALLPAPER_DEFAULT = 'aurora'
export const WALL_DIM_DEFAULT = 30
export const WALL_DIM_MAX = 70

/**
 * 主题缺省 id（内置默认主题）。
 *
 * 只放这一条常量、不放主题目录：`themePresets.ts` 依赖 `useShellSettings`（读偏好），
 * 而 `useShellSettings` 需要默认 id——常量留在本文件（零依赖）才能断开这个环，
 * 否则模块初始化期就会踩 TDZ（`load()` 在模块顶层执行）。
 */
export const SHELL_THEME_DEFAULT = 'default'

/**
 * 退役主题 id 的读档别名表。
 *
 * `diffuse`（弥散玻璃）与 `liquid`（液态玻璃）在 2026-11-01 合并为 `glass`
 * （玻璃拟态 · 液态玻璃）。旧 localStorage 里仍可能存着这两个 id；读档时折算，
 * 避免用户升级后主题静默回落到默认。未知 id 不在此表里，仍原样保留给扩展主题。
 */
export const RETIRED_THEME_ALIASES: Readonly<Record<string, string>> = {
  diffuse: 'glass',
  liquid: 'glass',
}

/** 主题 id 读档归一：空值返回 null，退役 id 折算到新 id，其余原样 */
export function normalizeStoredThemeId(value: unknown): string | null {
  if (typeof value !== 'string' || value.trim() === '') return null
  const id = value.trim()
  return RETIRED_THEME_ALIASES[id] ?? id
}
