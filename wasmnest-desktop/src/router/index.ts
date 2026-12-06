/**
 * 宿主路由表（新 UI 宿主 = 方案 C 壳；桌面 UI 宿主修正 2026-10-17）
 *
 * 路由归属（§5.1.1 工程设计）：**宿主持有 history 路由表**，应用界面由挂载槽
 * （AppMountSlot）装载各 wasm app 独立构建的前端整包：
 * - 壳路由：'/' 主屏、'/sys/:pageId' 系统页全屏；
 * - 应用路由：按「应用路由目录」（useShellApps SURFACE_ROUTES 前缀集）逐条声明，
 *   指向 AppMountSlot（props: appId + route），路由变化 → handle.setRoute 通知应用
 *   内存路由消化；应用包不存在/装载失败 → 挂载槽显性报错（fail-visible）；
 * - 未匹配路由 → 显性 not-found（退役面 /plugins 等直达时兜底，不白屏）。
 *
 * 应用路由前缀（bedcode 保持既有路径，深链 /terminal-window/:id 语义不变）：
 * - com.wasmnest.bedcode：/pairing /sessions /projects(.*)? /tasks
 *   /settings(.*)? /server /history /terminal-window/:id
 * - com.wasmnest.bedcode 增：/agents（Agent 管理域，并入自 agent-hub）
 *   /orchestrations（Agent 编排，列表 + /:id 详情）
 *   /projects（项目容器，issue #23 M2）
 * - com.wasmnest.ai-chatbox：/chat（不随宿主安装包分发，保留为 apps 开发范例；
 *   路由保留给已安装 / 手动构建的包）
 * - com.wasmnest.latency-bench：/bench（前端全环时延测量仪，不随包；路由保留给
 *   已安装 / 手动构建的包）
 * - com.wasmnest.file-transfer：/transfer
 * - com.wasmnest.monitor：/monitor
 * - com.wasmnest.auth-center：/auth（服务型 wasm，应用仓 servers/auth-center）
 * - com.wasmnest.net-config：/network（服务型 wasm，应用仓 servers/net-config；T18）
 * - com.wasmnest.lanbitou：/notes（应用仓 apps/lanbitou）
 * - com.wasmnest.speech：/speech（服务型 wasm，应用仓 servers/speech）
 * - com.wasmnest.vision：/vision（服务型 wasm，应用仓 servers/vision）
 * - com.wasmnest.assistant：/nest（服务型 wasm，应用仓 servers/assistant）
 */
import { createRouter, createWebHistory } from 'vue-router'
import { setRouter } from './instance'

import AppMountSlot from '@/shell/mount/AppMountSlot.vue'
import {
  TERMINAL_PLUGIN_ID,
  AI_CHATBOX_PLUGIN_ID,
  LATENCY_BENCH_PLUGIN_ID,
  FILE_TRANSFER_PLUGIN_ID,
  MONITOR_PLUGIN_ID,
  AUTH_CENTER_PLUGIN_ID,
  NET_CONFIG_PLUGIN_ID,
  LANBITOU_PLUGIN_ID,
  NEWS_PLUGIN_ID,
  SPEECH_PLUGIN_ID,
  VISION_PLUGIN_ID,
  ASSISTANT_PLUGIN_ID,
} from '@/shell/composables/useShellApps'

const router = createRouter({
  history: createWebHistory(),
  routes: [
    // ==================== 壳路由 ====================
    {
      path: '/',
      name: 'shell-home',
      component: () => import('@/shell/views/ShellView.vue'),
    },
    {
      // 系统页（宿主自有管理面）：设置 / 应用管理 / 权限与授权，与业务应用同构产卡；
      // :sub = 系统页二级页（如 /sys/settings/appearance 外观）——同一张系统页卡内
      // 切子路由（faceOfRoute 仍按 [2] 段归到父页卡），不另产卡
      path: '/sys/:pageId/:sub',
      name: 'shell-sys-sub',
      component: () => import('@/shell/components/ShellCardScreen.vue'),
    },
    {
      path: '/sys/:pageId',
      name: 'shell-sys',
      component: () => import('@/shell/components/ShellCardScreen.vue'),
    },

    // ==================== bedcode 应用面（保持既有路径与深链语义） ====================
    {
      path: '/pairing',
      name: 'pairing',
      component: AppMountSlot,
      props: { appId: TERMINAL_PLUGIN_ID, route: '/pairing' },
    },
    {
      path: '/sessions',
      name: 'sessions',
      component: AppMountSlot,
      props: { appId: TERMINAL_PLUGIN_ID, route: '/sessions' },
    },
    {
      // 项目容器（issue #23 M2，应用仓 bedcode 新增内部路由的宿主镜像）：
      // 项目列表 + 工作台（:id 深链恢复语义，子段经 fullPath 原样透传）
      path: '/projects/:sub(.*)?',
      name: 'app-projects',
      component: AppMountSlot,
      props: (route) => ({ appId: TERMINAL_PLUGIN_ID, route: route.fullPath }),
    },
    {
      path: '/tasks',
      name: 'tasks',
      component: AppMountSlot,
      props: { appId: TERMINAL_PLUGIN_ID, route: '/tasks' },
    },
    {
      // Agent 管理域（原 agent-hub 并入 bedcode）
      path: '/agents',
      name: 'app-agents',
      component: AppMountSlot,
      props: { appId: TERMINAL_PLUGIN_ID, route: '/agents' },
    },
    {
      // Agent 编排（bedcode 新增内部路由的宿主镜像）：列表 + /:id 详情
      path: '/orchestrations/:sub(.*)?',
      name: 'app-orchestrations',
      component: AppMountSlot,
      props: (route) => ({ appId: TERMINAL_PLUGIN_ID, route: route.fullPath }),
    },
    {
      // 连接历史：设备列表「历史」按钮 query 深链直达
      path: '/history',
      name: 'history',
      component: AppMountSlot,
      props: { appId: TERMINAL_PLUGIN_ID, route: '/history' },
    },
    {
      // 设置（业务分组：配对 / 会话；平台分组在系统页 /sys/settings）
      path: '/settings',
      name: 'settings',
      component: AppMountSlot,
      props: { appId: TERMINAL_PLUGIN_ID, route: '/settings' },
    },
    {
      path: '/settings/:sub(.*)?',
      name: 'settings-sub',
      component: AppMountSlot,
      props: (route) => ({ appId: TERMINAL_PLUGIN_ID, route: route.fullPath }),
    },
    {
      // 服务器诊断页：URL 直达、不进导航（产品决策不变）
      path: '/server',
      name: 'server',
      component: AppMountSlot,
      props: { appId: TERMINAL_PLUGIN_ID, route: '/server' },
    },
    {
      // 独立终端窗口：bareWindow（不套侧边栏外壳），深链开窗语义不变
      path: '/terminal-window/:id',
      name: 'terminal-window',
      component: AppMountSlot,
      props: (route) => ({
        appId: TERMINAL_PLUGIN_ID,
        route: route.fullPath,
      }),
      meta: { bareWindow: true },
    },

    // ==================== 其余 wasm app 应用面（独立界面，挂载整包） ====================
    {
      path: '/chat',
      name: 'app-ai-chatbox',
      component: AppMountSlot,
      props: { appId: AI_CHATBOX_PLUGIN_ID, route: '/chat' },
    },
    {
      // 延迟基准测量仪（应用仓 `apps/latency-bench`）：不随包，路由保留给已安装 /
      // 手动构建的包；打开后由 AppMountSlot 装载整包
      path: '/bench',
      name: 'app-latency-bench',
      component: AppMountSlot,
      props: { appId: LATENCY_BENCH_PLUGIN_ID, route: '/bench' },
    },
    {
      path: '/transfer',
      name: 'app-file-transfer',
      component: AppMountSlot,
      props: { appId: FILE_TRANSFER_PLUGIN_ID, route: '/transfer' },
    },
    {
      path: '/monitor',
      name: 'app-monitor',
      component: AppMountSlot,
      props: { appId: MONITOR_PLUGIN_ID, route: '/monitor' },
    },
    {
      // 认证中心（服务型 wasm，应用仓 `servers/auth-center`）：系统服务面
      path: '/auth',
      name: 'app-auth-center',
      component: AppMountSlot,
      props: { appId: AUTH_CENTER_PLUGIN_ID, route: '/auth' },
    },
    {
      // 网络配置中心（服务型 wasm，应用仓 `servers/net-config`）：T18 跨应用共享网络配置
      path: '/network',
      name: 'app-net-config',
      component: AppMountSlot,
      props: { appId: NET_CONFIG_PLUGIN_ID, route: '/network' },
    },
    {
      // 烂笔头（Markdown 记事本，应用仓 `apps/lanbitou`）：单面应用
      path: '/notes',
      name: 'app-lanbitou',
      component: AppMountSlot,
      props: { appId: LANBITOU_PLUGIN_ID, route: '/notes' },
    },
    {
      // 新闻聚合（今日 / 圈子 / 实时，应用仓 `apps/news`）：单面应用
      path: '/news',
      name: 'app-news',
      component: AppMountSlot,
      props: { appId: NEWS_PLUGIN_ID, route: '/news' },
    },
    {
      // 语音识别服务（服务型 wasm，应用仓 `servers/speech`）：设置 / 记录 / 诊断面
      path: '/speech',
      name: 'app-speech',
      component: AppMountSlot,
      props: { appId: SPEECH_PLUGIN_ID, route: '/speech' },
    },
    {
      // 图像识别服务（服务型 wasm，应用仓 `servers/vision`）：设置 / 记录 / 诊断面
      path: '/vision',
      name: 'app-vision',
      component: AppMountSlot,
      props: { appId: VISION_PLUGIN_ID, route: '/vision' },
    },
    {
      // Nest 助手（服务型 wasm，应用仓 `servers/assistant`）：对话 / 记忆 / 应用调度面
      path: '/nest',
      name: 'app-assistant',
      component: AppMountSlot,
      props: { appId: ASSISTANT_PLUGIN_ID, route: '/nest' },
    },

    // ==================== 兜底 ====================
    {
      // 未匹配路由兜底（fail-visible）：退役面（/plugins /plugin/*）与拼错路径
      // 统一落显性 not-found 页，不白屏
      path: '/:pathMatch(.*)*',
      name: 'not-found',
      component: () => import('@/shell/views/NotFoundView.vue'),
    },
  ],
})

// 注册到零依赖持有者：useShellState 等模块经 getRouter() 延迟取，避免顶层
// `import router from '@/router'` 与 AppMountSlot 构成 ESM 环（TDZ 崩溃）。
setRouter(router)

export default router
