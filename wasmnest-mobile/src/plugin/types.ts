/**
 * Mobile Plugin Types (Host)
 *
 * 基础类型从 @binblink/wasmnest-plugin-sdk-mobile 导入
 * 仅保留宿主运行时特有类型
 */

export type {
  Disposable,
  PluginType,
  PluginState,
  PluginManifest,
  MobilePluginContributes,
  LifecycleContribution,
  CommandContribution,
  ViewContribution,
  NavTabContribution,
  SettingsContribution,
  TerminalContribution,
  TerminalToolbarItemContribution,
  TerminalStreamHandle,
  MobileHostSessionEvent,
  PluginConfiguration,
  ConfigProperty,
  PluginRouteDescriptor,
  ShellSurfaceContribution,
  ShellSlotContribution,
  ShellSurfaceIntent,
  ShellCapsuleItem,
  RouteContribution,
  PluginDialogAction,
  PluginDialogOptions,
  PluginDialogHandle,
  CommandRegistry,
  SessionAPI,
  UIRegistry,
  EventAPI,
  StorageAPI,
  I18nAPI,
  LifecycleAPI,
  LoggerAPI,
  DialogAPI,
  DialogOptions,
  DialogResult,
  NotificationAPI,
  StatusAPI,
  PluginContext,
  PluginModule,
  MonitorPanelEnv,
  MonitorPanelHandle,
  MountMonitorPanel,
  SettingsPanelContribution,
  GlobalOverlayContribution,
  MountSettingsEnv,
  MountSettingsHandle,
  MountSettings,
  MountOverlayEnv,
  MountOverlayHandle,
  MountOverlay,
  SystemAPI,
  AppUpdateAPI,
  AppUpdateCheckResult,
  AppUpdateReason,
  AppControlAPI,
} from '@binblink/wasmnest-plugin-sdk-mobile'

/** 插件信息（从后端获取，含 source 字段） */
export interface PluginInfo {
  id: string
  name: string
  /** 本地化展示名（manifest `nameI18n`；缺省 = 未声明） */
  nameI18n?: Record<string, string>
  version: string
  description: string
  author: string
  main: string
  pluginType: import('@binblink/wasmnest-plugin-sdk-mobile').PluginType
  /** 装配角色（manifest `type`；basic-service / internal-business / business-app） */
  kind?: string
  permissions: string[]
  state: import('@binblink/wasmnest-plugin-sdk-mobile').PluginState
  contributes: import('@binblink/wasmnest-plugin-sdk-mobile').MobilePluginContributes
  source: string
  /** 插件目录路径（含 plugin.json），前端经 asset protocol 加载前端模块 */
  extensionPath: string
  /** 插件图标：emoji 或相对插件目录的图片路径，缺省时前端生成字母头像回退 */
  icon?: string
  /** 插件目录总大小（字节） */
  sizeBytes: number
  /** 安装时间（unix 毫秒），内置插件可能为 null */
  installedAt?: number
  /** manifest `update` 段（缺省 = 不参与更新检查） */
  update?: import('@binblink/wasmnest-plugin-sdk-mobile').PluginUpdateDecl
}
