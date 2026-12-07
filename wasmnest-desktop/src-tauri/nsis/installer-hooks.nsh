; ============================================================================
; NSIS 安装 / 卸载钩子（Tauri `bundle.windows.nsis.installerHooks` 指向本文件）
;
; 本文件承载两件事，按「先保命、后美观」排序：
;   ① NSIS_HOOK_POSTINSTALL —— 安装 VC++ 运行库（缺它首启直接起不来，见 §1）
;   ② NSIS_HOOK_POSTINSTALL / NSIS_HOOK_POSTUNINSTALL —— 刷新 Windows 图标缓存（§2）
;
; 单个 hooks 文件里放两个宏是刻意的：Tauri 只接收**一个** installerHooks 文件，
; 且 `!include` 相对路径在打包临时目录里不可靠（打包器只复制被点名的那一个文件），
; 拆成两个文件会在 CI 上静默丢一段逻辑。
; ============================================================================


; ============================================================================
; §1 VC++ 运行库（MSVCP140.dll / VCRUNTIME140.dll / VCRUNTIME140_1.dll）
;
; 背景（2026-12-07 Windows 实机测试）：
;   干净机器装完安装包、双击启动 → 弹「无法启动此程序，因为计算机中丢失
;   MSVCP140.dll」，应用根本到不了主屏。
;
; 原因（两条依赖叠加，缺一不可）：
;   1. 宿主 release 构建走 `x86_64-pc-windows-msvc`，Rust 对 MSVC target **默认动态
;      链接** CRT（vcruntime140*.dll）；
;   2. stt 能力域的 whisper.cpp 是 C++（cmake 构建，MSVC 默认 /MD），再叠一层
;      C++ 标准库依赖（msvcp140.dll）。
;   Windows 10/11 只自带 ucrtbase.dll，**不带** vcruntime140 / msvcp140——它们属于
;   「Microsoft Visual C++ 2015-2022 Redistributable (x64)」，需要单独安装。
;
; 修复：安装包随带 `vc_redist.x64.exe`（CI 预置到
;   `src-tauri/resources/vcredist/`，见 .github/workflows/product-release.yml），
;   装完主程序后检测一次，未装则静默安装。用 nsExec::ExecToLog **阻塞**执行：
;   必须等它在「完成」页之前装好，否则用户点「运行 WasmNest」仍会撞上同一个错误。
;
; 判据用注册表而非文件：`HKLM\SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\X64`
; 的 `Installed=1` 即「14.x 运行库已就位」（2015 / 2017 / 2019 / 2022 共用同一批
; DLL 文件名）。读取前 `SetRegView 64`：NSIS 安装器是 32 位进程，默认会被 WOW64
; 重定向到 WOW6432Node，那里只有 x86 运行库的记录（x64 运行库不会写进去）。
;
; 失败口径（fail-visible，不静默）：返回码非 0 / 1638 / 3010 时写详情日志；非静默
; 安装再弹一条说明（点名手动安装地址），而不是让用户下次启动只看到 DLL 缺失弹窗。
; ============================================================================

!macro NSIS_HOOK_POSTINSTALL
  ; ---- §1 VC++ 运行库 ----
  ; 寄存器压栈/出栈必须配平（NSIS 栈下溢是运行期硬错误）：先压 $0/$1，
  ; nsExec 另外压一个退出码由 `Pop $0` 取走，尾部再把 $0/$1 还回去。
  Push $0
  Push $1
  SetRegView 64
  ReadRegDWORD $0 HKLM "SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\X64" "Installed"
  ReadRegStr $1 HKLM "SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\X64" "Version"
  SetRegView lastused

  StrCmp $0 "1" vcrt_present

  IfFileExists "$INSTDIR\resources\vcredist\vc_redist.x64.exe" 0 vcrt_missing

  DetailPrint "安装 VC++ 运行库（WasmNest 首次启动必需）..."
  nsExec::ExecToLog '"$INSTDIR\resources\vcredist\vc_redist.x64.exe" /install /quiet /norestart'
  Pop $0
  ; 0 = 成功；1638 = 已装更高版本；3010 = 成功但需重启（文件已就位，可正常启动）
  StrCmp $0 "0" vcrt_done
  StrCmp $0 "1638" vcrt_done
  StrCmp $0 "3010" vcrt_done

  DetailPrint "VC++ 运行库安装返回码 $0（非 0 / 1638 / 3010）"
  ; 显式标签而非相对跳转：静默安装不弹窗（无人值守场景），非静默才提示手动补救
  IfSilent vcrt_fail_silent
  MessageBox MB_ICONEXCLAMATION|MB_OK "VC++ 运行库安装未成功（返回码 $0）。$\r$\n$\r$\n若启动 WasmNest 时提示缺少 MSVCP140.dll，请手动安装后重启：$\r$\nhttps://aka.ms/vs/17/release/vc_redist.x64.exe"
  vcrt_fail_silent:
  Goto vcrt_done

  vcrt_missing:
    DetailPrint "安装包内未随带 vc_redist.x64.exe（本地构建未预置）——跳过运行库安装"
    IfSilent vcrt_missing_silent
    MessageBox MB_ICONEXCLAMATION|MB_OK "本安装包未随带 VC++ 运行库。$\r$\n$\r$\n若启动 WasmNest 时提示缺少 MSVCP140.dll，请安装后重启：$\r$\nhttps://aka.ms/vs/17/release/vc_redist.x64.exe"
    vcrt_missing_silent:
    Goto vcrt_done

  vcrt_present:
    DetailPrint "VC++ 运行库已安装（版本 $1），跳过"

  vcrt_done:
  Pop $1
  Pop $0

  ; ---- §2 图标缓存刷新 ----
  ; 背景：
  ;   桌面快捷方式(.lnk)的图标由 Explorer 的图标缓存(IconCache.db / thumbcache)渲染，
  ;   重新安装 / 卸载后 NSIS 会重建 / 删除 .lnk，但 Explorer 仍从缓存显示旧的渲染
  ;   结果，造成「任务栏新图标、桌面旧图标」或卸载后开始菜单图标残留的不一致。
  ;   任务栏图标来自运行中 exe 的窗口图标（每次启动实时读取嵌入资源），因此总是最新的。
  ;
  ; 修复（安装 / 升级在桌面快捷方式创建之后；卸载在快捷方式删除之后）：
  ;   1. ie4uinit.exe -show —— Windows 官方图标缓存刷新命令（Win8/10/11）
  ;   2. SHChangeNotify(SHCNE_ASSOCCHANGED) —— 通知 Explorer 关联/图标已变化，强制重绘
  ; 用显式标签而非 `+3` 相对跳转：相对偏移一旦与后续指令数对不上就会跳进别的段
  IfFileExists "$WINDIR\System32\ie4uinit.exe" 0 icon_cache_skip_install
    nsExec::Exec '"$WINDIR\System32\ie4uinit.exe" -show'
    ; SHCNE_ASSOCCHANGED = 0x08000000，强制 Explorer 立即刷新快捷方式图标
    System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, i 0, i 0)'
  icon_cache_skip_install:
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; 卸载后同样刷新：删掉快捷方式后 Explorer 可能残留旧图标（VC++ 运行库**不卸载**：
  ; 系统级共享组件，其他应用可能也在用）
  IfFileExists "$WINDIR\System32\ie4uinit.exe" 0 icon_cache_skip_uninstall
    nsExec::Exec '"$WINDIR\System32\ie4uinit.exe" -show'
    System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, i 0, i 0)'
  icon_cache_skip_uninstall:
!macroend
