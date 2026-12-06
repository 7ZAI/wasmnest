/**
 * 宿主壳（Host Shell）文案 — 简体中文
 *
 * 与 en/shell.ts 一一对应（i18n 双语纪律：新增/修改 key 必须两侧同步）。
 * 分组口径：home=主屏、switcher=多任务、notify=通知栏、run=应用运行页、
 * floatingNav=悬浮导航、settings=设置、permissions=权限管理。
 *
 * 文案纪律（2026-10-14 修订）：只写用户能感知的事实与后果，不写平台实现说明
 * 或原型/方案期解释（如「平台叠加的控制项」「运行面预留位」）。
 */
export default {
  shell: {
    common: {
      loading: '加载中…',
      retry: '重试',
      na: '—',
      running: '运行中',
      stopped: '未启动',
      disabled: '已停用',
      /** 待审批：整单权限批准 + 内容哈希钉扎，批准前不可启动 */
      approval: '待审批',
      error: '启动失败',
      cancel: '取消',
    },
    home: {
      slotsTitle: '快捷卡片',
      slotOpen: '打开 {name}',
      slotPause: '暂停轮播',
      slotPlay: '开始轮播',
      appsTitle: '应用',
      appAria: '{name}，{state}',
      emptyApps: '尚未安装 WASM 应用',
      loadingApps: '正在加载应用…',
      emptyAppsHint: '在「应用管理」里安装或启用后，入口会出现在这里',
      sysTitle: '系统',
      sysApps: '应用管理',
      sysServices: '服务管理',
      sysPermissions: '权限管理',
      sysSettings: '设置',
    },
    services: {
      title: '服务管理',
      subtitle: '系统服务 · 点卡片进入运行入口',
      statTotal: '个服务',
      open: '打开 {name}',
      openHint: '点击进入服务',
      detail: '管理 {name}',
      empty: '暂无系统服务',
    },
    apps: {
      title: 'WASM 应用',
      subtitle: '本机已装',
      statInstalled: '已安装',
      statRunning: '运行中',
      statSize: '总占用',
      installedTitle: '已安装应用',
      systemServices: '系统服务',
      businessApps: '应用',
      autostart: '自启',
      addTitle: '添加应用',
      installLocal: '安装本地包',
      installing: '正在安装应用…',
      empty: '暂无应用',
      permissionCount: '{count} 项权限',
      installSuccess: '安装完成，可在列表中批准并启动',
      installFailed: '安装失败：{error}',
      installRestoreTitle: '恢复旧应用数据？',
      installRestoreBody: '该应用上次卸载时保留了数据（私有库与存储）。勾选可恢复；不恢复（默认）会删除旧数据，且不可撤销。',
      installRestoreKeep: '恢复旧应用数据（重装后继续使用）',
      installRestoreDiscardHint: '未勾选恢复：旧应用数据将被删除，不可恢复。',
      installRestoreConfirm: '安装',
      uninstallConfirm: '确定卸载「{name}」吗？默认删除应用数据，可勾选保留。审批与授权记录将撤销，重装后需重新批准。',
      uninstallSuccess: '已卸载 {name}',
      uninstallFailed: '卸载失败：{error}',
      update: {
        title: '版本更新',
        check: '检查更新',
        checking: '正在检查…',
        upToDate: '已是最新（v{version}）',
        available: '可更新到 v{version}',
        incompatible: '发现新版本 v{version}，但与当前平台不兼容',
        updating: '正在下载并更新…',
        failed: '更新失败，请稍后重试',
        installed: '更新完成，需重新审批后启动',
        apply: '更新到 v{version}',
        stopFirst: '请先停用应用后再更新',
        reason: {
          noCompat: '该发布物缺少兼容声明（旧版发布格式），无法确认与当前平台兼容',
          hostRuntime: '要求宿主运行时 {required}，当前为 {current}；请先升级平台',
          hostRuntimeInvalid: '兼容声明版本形态异常（{required}），已拒绝',
        },
      },
    },
    detail: {
      title: '应用详情',
      back: '返回',
      official: '官方',
      /** 待审批说明：批准是整单的（全部声明权限 + 内容哈希钉扎），不做逐项勾选 */
      approvalDesc: '该应用申请 {count} 项权限，批准后才能启动；批准会同时钉扎当前文件哈希。',
      approveStart: '批准并启动',
      /** 运行态（应用自持连接，平台只投影运行态） */
      state: '运行状态',
      permissions: '权限',
      permissionLocked: '默认授予 · 不可变更',
      permissionUnsupported: '当前后端不支持逐项开关权限',
      storage: '存储',
      appData: '应用数据',
      disable: '停用应用',
      /** 停止动作按装配角色分词语：服务说「停止服务」（同一裁决） */
      stopService: '停止服务',
      /** 服务停止二次确认（服务是常驻能力，误停影响面广） */
      stopServiceConfirm: '确定停止服务「{name}」吗？服务将停止对外提供能力，可在应用管理中重新启动。',
      uninstall: '卸载应用',
      keepData: '保留应用数据（重装后继续使用）',
      deleteDataHint: '未勾选「保留应用数据」：将同时删除应用私有数据库与存储，不可恢复。',
      version: 'v{version}',
    },
    run: {
      menu: '应用菜单',
      recents: '切换应用',
      home: '回主屏',
      mountFailed: '「{name}」界面启动失败',
      noSurface: '应用暂无可用界面',
      noSurfaceHint: '该应用尚未提供运行界面',
      notFound: '应用不存在或已卸载',
    },
    /** 悬浮导航（开关开启后常驻在任意页面之上） */
    floatingNav: {
      back: '返回',
      home: '回主屏',
      recents: '切换应用',
      move: '悬浮导航，可拖动；聚焦后可用方向键移动',
    },
    switcher: {
      title: '切换应用',
      back: '返回',
      /** 页头计数单位（与桌面多任务同一口径：标题后跟「N 个」） */
      countUnit: '个',
      closeAll: '全部关闭',
      closeCard: '关闭 {name} 的卡片',
      dormant: '未运行',
      /** 整卡可点的可访问名（点卡片 = 进入 / 启动，Android recents 同一交互） */
      enterApp: '进入 {name}',
      launchApp: '启动 {name}',
      empty: '没有可切换的应用',
    },
    notify: {
      title: '通知栏',
      count: '{count} 条',
      open: '打开通知栏（{count} 条）',
      close: '收起通知栏',
      pending: '待处理',
      pendingNote: '需要你决定',
      pendingBody: '{count} 项权限待批准',
      pendingAction: '去审批',
      list: '通知',
      listNote: '{count} 条',
      empty: '暂无通知',
      emptyHint: '应用启动、连接状态与待审批事项会出现在这里',
      clearAll: '清除全部',
      dismissOne: '关闭通知：{title}',
      openByTap: '点击打开 {title}',
      justNow: '刚刚',
      minutesAgo: '{count} 分钟前',
      hoursAgo: '{count} 小时前',
      daysAgo: '{count} 天前',
      source: {
        shell: '平台',
        host: '连接',
      },
      connected: {
        title: '已连接到桌面端',
        body: '连接已建立并通过认证',
      },
      reconnected: {
        title: '连接已恢复',
        body: '断线后自动重连成功',
      },
      disconnected: {
        title: '连接已断开',
        body: '与桌面端的连接中断',
      },
      reauthRejected: {
        title: '需要重新配对',
        body: '凭据被拒绝，重新配对后才能连接',
      },
      /** 应用生命周期通知（壳自身动作的结果，文案由平台给出） */
      app: {
        started: {
          title: '{name} 已启动',
          body: '应用正在后台运行',
        },
        stopped: {
          title: '{name} 已停止',
          body: '应用已停止，数据保留',
        },
        approved: {
          title: '{name} 已批准',
          body: '权限申请已批准并完成内容钉扎',
        },
        installed: {
          title: '{name} 已安装',
          body: '批准后即可启动',
        },
        uninstalled: {
          title: '{name} 已卸载',
          body: '已从本机移除',
        },
        failed: {
          title: '{name} 启动失败',
          body: '请查看应用详情后重试',
        },
      },
    },
    settings: {
      title: '设置',
      floatingNavLabel: '悬浮导航',
      floatingNavHint: '返回、回主屏与切换应用，可拖动',
      appearance: '外观',
      appearanceHint: '主题与色板',
      permissions: '权限总览',
      permissionsHint: '按应用查看权限',
      // 2026-10-14：连接 / 认证两项从平台设置删除——它们不是宿主面（连接与凭据归
      // 各应用自持）；2026-10-15：出站策略入口一并移除（用户指令，旧实现页与路由暂留，
      // 见 revision-2.md R11）。
      about: '关于 WasmNest',
      appPanels: {
        title: '应用设置',
        loading: '正在准备应用设置…',
        blocked: '应用当前不可用，无法打开设置',
        blockedApproval: '应用待审批，批准后才能打开设置',
        blockedError: '应用启动失败，请先在应用详情中处理',
        failed: '设置面板装载失败',
        overlay: {
          label: '全局悬浮球',
          hint: '开启后在任意页面显示应用快捷入口，可拖动调整位置。',
          ready: '悬浮球已显示',
          loading: '正在装载悬浮球…',
          blocked: '应用当前不可用，悬浮球暂不显示',
          blockedApproval: '应用待审批，批准后显示悬浮球',
          blockedError: '应用启动失败，悬浮球暂不显示',
          failed: '悬浮球装载失败',
          disabled: '悬浮球已关闭',
          idle: '正在准备悬浮球…',
          reset: '重置位置',
        },
      },
    },
    permissions: {
      pending: '待审批',
      pendingNote: '需要你决定',
      pendingBody: '{count} 项权限待批准',
      approveStart: '批准并启动',
      approveFailed: '批准失败，请查看应用详情',
      appSection: '应用权限',
      appSummary: '{granted} 项已授予',
      appSummaryLocked: '{granted} 项已授予 · {locked} 项默认',
      appNone: '未申请权限',
    },
    capsule: {
      title: '应用',
      permissions: '权限设置',
      about: '关于此应用',
      disable: '停用此应用',
      /** 服务运行面的胶囊：停止动作按 kind 说「停止服务」 */
      disableService: '停止服务',
    },
    permissionPrompt: {
      title: '{name} 申请权限',
      purpose: '用途：{reason}',
      purposeUnknown: '用途：应用未说明',
      deny: '拒绝',
      allow: '允许',
      fineprint: '拒绝后应用的相关功能将不可用；可随时在「应用 → {name} → 权限」中变更。',
    },
    permission: {
      group: {
        terminal: '终端与会话',
        data: '文件与网络',
        device: '设备与链路',
        system: '系统与监控',
        interface: '界面与消息',
        other: '其他',
      },
    },
  },
}
