/**
 * Host Shell copy — English
 *
 * Keys mirror zh-CN/shell.ts one-to-one (i18n bilingual discipline).
 * Grouping: home=home screen, switcher=recents, notify=notification shade,
 * run=app run screen, floatingNav=floating navigation, settings=platform settings,
 * permissions=permission manager.
 *
 * Copy discipline (2026-10-14 revision): state only facts and consequences a user can
 * perceive — no platform implementation notes or prototype-stage explanations.
 */
export default {
  shell: {
    common: {
      loading: 'Loading…',
      retry: 'Retry',
      na: '—',
      running: 'Running',
      stopped: 'Stopped',
      disabled: 'Disabled',
      /** Pending approval: whole-manifest permission grant + content hash pinning */
      approval: 'Pending approval',
      error: 'Failed to start',
      cancel: 'Cancel',
    },
    home: {
      slotsTitle: 'Quick cards',
      slotOpen: 'Open {name}',
      slotPause: 'Pause carousel',
      slotPlay: 'Play carousel',
      appsTitle: 'Apps',
      appAria: '{name}, {state}',
      emptyApps: 'No WASM app installed',
      loadingApps: 'Loading apps…',
      emptyAppsHint: 'Install or enable an app in "App manager" and its entry shows up here',
      sysTitle: 'System',
      sysApps: 'App manager',
      sysServices: 'Service manager',
      sysPermissions: 'Permissions',
      sysSettings: 'Settings',
    },
    services: {
      title: 'Service manager',
      subtitle: 'System services · tap a card to open its run face',
      statTotal: 'services',
      open: 'Open {name}',
      openHint: 'Tap to open the service',
      detail: 'Manage {name}',
      empty: 'No system services',
    },
    apps: {
      title: 'WASM apps',
      subtitle: 'Installed on this device',
      statInstalled: 'Installed',
      statRunning: 'Running',
      statSize: 'Total size',
      installedTitle: 'Installed apps',
      systemServices: 'System services',
      businessApps: 'Apps',
      autostart: 'Autostart',
      addTitle: 'Add app',
      installLocal: 'Install local package',
      installing: 'Installing app…',
      empty: 'No apps',
      permissionCount: '{count} permissions',
      installSuccess: 'Installed — approve and start it from the list',
      installFailed: 'Install failed: {error}',
      installRestoreTitle: 'Restore old app data?',
      installRestoreBody: 'Data from the previous install was kept (private database and storage). Check to restore it; installing without data (the default) permanently deletes the old data.',
      installRestoreKeep: 'Restore old app data (reused after reinstall)',
      installRestoreDiscardHint: 'Restore is unchecked: the old app data will be deleted. This cannot be undone.',
      installRestoreConfirm: 'Install',
      uninstallConfirm: 'Uninstall "{name}"? App data is deleted by default; check the box to keep it. Approval and auth records will be revoked.',
      uninstallSuccess: 'Uninstalled {name}',
      uninstallFailed: 'Uninstall failed: {error}',
      update: {
        title: 'Version update',
        check: 'Check for updates',
        checking: 'Checking…',
        upToDate: 'Up to date (v{version})',
        available: 'v{version} available',
        incompatible: 'v{version} found, but it is incompatible with this platform',
        updating: 'Downloading and updating…',
        failed: 'Update failed, try again later',
        installed: 'Updated — approve it again before starting',
        apply: 'Update to v{version}',
        stopFirst: 'Stop the app before updating',
        reason: {
          noCompat: 'The release lacks a compatibility declaration (legacy format); compatibility cannot be confirmed',
          hostRuntime: 'Requires host runtime {required}; this platform is {current}. Upgrade the platform first',
          hostRuntimeInvalid: 'Malformed compatibility version ({required}); refused',
        },
      },
    },
    detail: {
      title: 'App details',
      back: 'Back',
      official: 'Official',
      /** Approval is whole-manifest (all declared permissions + content hash pinning) */
      approvalDesc:
        'This app requests {count} permissions. Approve it before it can start — approving also pins the current file hashes.',
      approveStart: 'Approve and start',
      /** Runtime state (each app owns its connection; the platform projects state only) */
      state: 'Runtime state',
      permissions: 'Permissions',
      permissionLocked: 'Granted by default · cannot be changed',
      permissionUnsupported: 'Per-permission toggles are not supported by the current backend',
      storage: 'Storage',
      appData: 'App data',
      disable: 'Disable app',
      stopService: 'Stop service',
      /** Stop-service confirmation (services are resident capabilities; a mistaken stop has wide impact) */
      stopServiceConfirm: 'Stop service "{name}"? It will stop providing its capability; restart it from App manager.',
      uninstall: 'Uninstall app',
      keepData: 'Keep app data (reused after reinstall)',
      deleteDataHint: 'Keep app data is unchecked (default): the private database and storage will be deleted. This cannot be undone.',
      version: 'v{version}',
    },
    run: {
      menu: 'App menu',
      recents: 'Switch apps',
      home: 'Back home',
      mountFailed: 'Failed to start the surface of "{name}"',
      noSurface: 'No interface available',
      noSurfaceHint: 'This app does not provide a run surface yet',
      notFound: 'App not found or uninstalled',
    },
    /** Floating navigation (stays above any page once enabled) */
    floatingNav: {
      back: 'Back',
      home: 'Back home',
      recents: 'Switch apps',
      move: 'Floating navigation, draggable; use arrow keys to move',
    },
    switcher: {
      title: 'Switch apps',
      back: 'Back',
      /** Header count unit (same wording as desktop recents: "N apps") */
      countUnit: 'apps',
      closeAll: 'Close all',
      closeCard: 'Close the card for {name}',
      dormant: 'Not running',
      /** Accessible name of the whole-card tap target (tap card = open/start) */
      enterApp: 'Open {name}',
      launchApp: 'Start {name}',
      empty: 'Nothing to switch to',
    },
    notify: {
      title: 'Notifications',
      count: '{count} items',
      open: 'Open notifications ({count} items)',
      close: 'Collapse notifications',
      pending: 'Pending',
      pendingNote: 'Waiting for your decision',
      pendingBody: '{count} permissions awaiting approval',
      pendingAction: 'Review',
      list: 'Notifications',
      listNote: '{count} items',
      empty: 'No notifications',
      emptyHint: 'App launches, connection state and pending approvals show up here',
      clearAll: 'Clear all',
      dismissOne: 'Dismiss notification: {title}',
      openByTap: 'Tap to open {title}',
      justNow: 'Just now',
      minutesAgo: '{count} min ago',
      hoursAgo: '{count} h ago',
      daysAgo: '{count} d ago',
      source: {
        shell: 'Platform',
        host: 'Connection',
      },
      connected: {
        title: 'Connected to desktop',
        body: 'Connection established and authenticated',
      },
      reconnected: {
        title: 'Connection restored',
        body: 'Automatic reconnect succeeded',
      },
      disconnected: {
        title: 'Connection lost',
        body: 'The link to the desktop was interrupted',
      },
      reauthRejected: {
        title: 'Re-pairing required',
        body: 'Credentials were rejected; pair again to reconnect',
      },
      /** App lifecycle notifications (results of the shell's own actions) */
      app: {
        started: {
          title: '{name} started',
          body: 'The app is running in the background',
        },
        stopped: {
          title: '{name} stopped',
          body: 'The app stopped; its data is kept',
        },
        approved: {
          title: '{name} approved',
          body: 'Permissions approved and content hash pinned',
        },
        installed: {
          title: '{name} installed',
          body: 'Approve it to start',
        },
        uninstalled: {
          title: '{name} uninstalled',
          body: 'Removed from this device',
        },
        failed: {
          title: '{name} failed to start',
          body: 'Check the app details and retry',
        },
      },
    },
    settings: {
      title: 'Settings',
      floatingNavLabel: 'Floating navigation',
      floatingNavHint: 'Back, Home and app switcher, draggable',
      appearance: 'Appearance',
      appearanceHint: 'Theme and palette',
      permissions: 'Permission overview',
      permissionsHint: 'View permissions by app',
      // 2026-10-14: Connection / authentication entries were removed from platform
      // settings — they are not host-owned (connections and credentials belong to each
      // app). 2026-10-15: the egress policy entry was removed too (user request; legacy
      // page and route stay until retired, see revision-2.md R11).
      about: 'About WasmNest',
      appPanels: {
        title: 'App settings',
        loading: 'Preparing app settings…',
        blocked: 'This app is unavailable; settings cannot open',
        blockedApproval: 'This app is awaiting approval; settings open after approval',
        blockedError: 'This app failed to start; resolve it in the app details first',
        failed: 'Failed to load the settings panel',
        overlay: {
          label: 'Global float ball',
          hint: 'Show the app shortcut on any page. Drag the ball to move it.',
          ready: 'Float ball is visible',
          loading: 'Loading float ball…',
          blocked: 'This app is unavailable; the float ball is hidden',
          blockedApproval: 'This app is awaiting approval; the float ball appears after approval',
          blockedError: 'This app failed to start; the float ball is hidden',
          failed: 'Failed to load the float ball',
          disabled: 'Float ball is off',
          idle: 'Preparing float ball…',
          reset: 'Reset position',
        },
      },
    },
    permissions: {
      pending: 'Pending approval',
      pendingNote: 'Waiting for your decision',
      pendingBody: '{count} permissions awaiting approval',
      approveStart: 'Approve and start',
      approveFailed: 'Approval failed; check the app details',
      appSection: 'App permissions',
      appSummary: '{granted} granted',
      appSummaryLocked: '{granted} granted · {locked} default',
      appNone: 'No permissions',
    },
    capsule: {
      title: 'App',
      permissions: 'Permission settings',
      about: 'About this app',
      disable: 'Disable this app',
      disableService: 'Stop service',
    },
    permissionPrompt: {
      title: '{name} requests permissions',
      purpose: 'Purpose: {reason}',
      purposeUnknown: 'Purpose: not declared by the app',
      deny: 'Deny',
      allow: 'Allow',
      fineprint:
        'Denying disables the related feature; you can change it anytime in "Apps → {name} → Permissions".',
    },
    permission: {
      group: {
        terminal: 'Terminal & sessions',
        data: 'Files & network',
        device: 'Device & link',
        system: 'System & monitoring',
        interface: 'Interface & messaging',
        other: 'Other',
      },
    },
  },
}
