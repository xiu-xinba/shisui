; 拾穗 NSIS 安装脚本（版本由 Cargo.toml 与构建脚本传入）
Unicode true
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"
!include "TextFunc.nsh"

!define PRODUCT_NAME "拾穗"
!ifndef PRODUCT_VERSION
  !define PRODUCT_VERSION "1.5.7"
!endif
!ifndef PRODUCT_VERSION4
  !define PRODUCT_VERSION4 "1.5.7.20"
!endif
!ifndef PRODUCT_VERSION_FULL
  !define PRODUCT_VERSION_FULL "1.5.7.20"
!endif
!define PRODUCT_PUBLISHER "拾穗"
!define PRODUCT_EXE "Shisui.exe"
!define CLI_EXE "shisui-cli.exe"
!define PRODUCT_DIR "Shisui"
!define LEGACY_NAME "持仓参谋"
!define LEGACY_DIR "CangMou"
!define LEGACY_EXE "CangMou.exe"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_DIR}"
; 微软官方 WebView2 Runtime 检测键（EdgeUpdate Clients）
!define WEBVIEW2_CLIENT_GUID "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
!define WEBVIEW2_DOWNLOAD_URL "https://developer.microsoft.com/microsoft-edge/webview2/"

; 安装状态变量。用自定义变量而不是 $R8/$R9，避免与 FileFunc 等宏的寄存器用法混淆
Var UpgradeInstall
Var TaskExists
Var TaskMigrateFailed
Var LegacyDir
Var PreviousShisuiDir
Var OwnedInstall
Var CheckName
; 1.3.9：/UPDATEVIEW 更新可视模式——跳过向导页，直接显示安装进度与文件展开日志
Var UpdateView

; 发布脚本可传入临时输出名，先写 .building.exe，成功后再改名为正式包
!ifndef PRODUCT_OUTFILE
  !define PRODUCT_OUTFILE "..\dist\Shisui-Setup-${PRODUCT_VERSION_FULL}.exe"
!endif
; 发布脚本可传入 payload 目录（支持 -DistDir 隔离构建）；默认与历史行为一致
!ifndef PRODUCT_PAYLOAD_DIR
  !define PRODUCT_PAYLOAD_DIR "..\dist\Shisui"
!endif

Name "${PRODUCT_NAME}"
Caption "${PRODUCT_NAME} 安装"
BrandingText "${PRODUCT_NAME} v${PRODUCT_VERSION_FULL}"
OutFile "${PRODUCT_OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\${PRODUCT_DIR}"
RequestExecutionLevel user
SetCompressor /SOLID lzma
ShowInstDetails show
ShowUninstDetails show

VIProductVersion "${PRODUCT_VERSION4}"
VIAddVersionKey "ProductName" "${PRODUCT_NAME}"
VIAddVersionKey "FileDescription" "${PRODUCT_NAME} 安装程序"
VIAddVersionKey "CompanyName" "${PRODUCT_PUBLISHER}"
VIAddVersionKey "LegalCopyright" "© 2026 ${PRODUCT_PUBLISHER}"
VIAddVersionKey "FileVersion" "${PRODUCT_VERSION4}"
VIAddVersionKey "ProductVersion" "${PRODUCT_VERSION4}"

!define MUI_ICON "..\src-tauri\icons\icon.ico"
!define MUI_UNICON "..\src-tauri\icons\icon.ico"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "欢迎安装 ${PRODUCT_NAME}"
!define MUI_WELCOMEPAGE_TEXT "将安装 ${PRODUCT_NAME} v${PRODUCT_VERSION_FULL} —— 面向 A 股 ETF 的本地量化研判工具。$\r$\n$\r$\n· 持仓、AI Key、研判报告与界面偏好都只保存在本机$\r$\n· 只有你主动点击「AI 解读」等操作时，才会把对应内容发送到你配置的接口$\r$\n· 支持原位升级，自动读取旧版安装位置，并保留计划任务的启用/禁用与时间设置$\r$\n· 按《李大霄投资战略（第三版）》框架推演，不构成投资建议"
!define MUI_DIRECTORYPAGE_TEXT_TOP "若检测到旧版，安装程序会沿用原安装位置；也可在此修改。持仓、设置与研判报告不会被删除。"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${PRODUCT_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "立即启动 ${PRODUCT_NAME}"
!define MUI_FINISHPAGE_NOREBOOTSUPPORT

; 1.3.9：更新可视模式（/UPDATEVIEW，由更新助手传入）——不做向导、不要求点击：
; 预回调里 Abort 跳过欢迎/组件/目录/完成页，直接进入 InstFiles 显示绿色进度条
; 与文件展开日志（DetailPrint + NSIS 内置抽取输出）；安装完成且无后续页时自动退出，
; 由更新助手接管版本校验与重启。/S 静默路径保持不变。
!define MUI_PAGE_CUSTOMFUNCTION_PRE ui.maybe_skip_welcome
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_CUSTOMFUNCTION_PRE ui.maybe_skip_components
!insertmacro MUI_PAGE_COMPONENTS
!define MUI_PAGE_CUSTOMFUNCTION_PRE ui.maybe_skip_directory
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE CheckInstallDirConflict
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_PRE ui.maybe_skip_finish
!insertmacro MUI_PAGE_FINISH

Function ui.maybe_skip_welcome
  ${If} $UpdateView == 1
    Abort
  ${EndIf}
FunctionEnd
Function ui.maybe_skip_components
  ${If} $UpdateView == 1
    Abort
  ${EndIf}
FunctionEnd
Function ui.maybe_skip_directory
  ${If} $UpdateView == 1
    Abort
  ${EndIf}
FunctionEnd
; InstFiles 不跳过；完成页跳过 → InstFiles 为最后一页，完成后自动退出。
Function ui.maybe_skip_finish
  ${If} $UpdateView == 1
    Abort
  ${EndIf}
FunctionEnd
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

; 剥离目录路径末尾多余的 "\"（保留盘符根目录如 "C:\" 不被削成 "C:"），防止传递给安装/更新助手时触发引号转义。
!macro _STRIP_TRAILING_SLASH_BODY LABEL_PREFIX
  Exch $R0
  Push $R1
  Push $R2
  ${LABEL_PREFIX}_loop:
    StrLen $R1 $R0
    ${If} $R1 == 0
      Goto ${LABEL_PREFIX}_done
    ${EndIf}
    ${If} $R1 == 3
      StrCpy $R2 $R0 1 1
      ${If} $R2 == ":"
        StrCpy $R2 $R0 1 2
        ${If} $R2 == "\"
          Goto ${LABEL_PREFIX}_done
        ${EndIf}
      ${EndIf}
    ${EndIf}
    StrCpy $R2 $R0 1 -1
    ${If} $R2 == "\"
      StrCpy $R0 $R0 -1
      Goto ${LABEL_PREFIX}_loop
    ${EndIf}
  ${LABEL_PREFIX}_done:
  Pop $R2
  Pop $R1
  Exch $R0
!macroend

Function StripTrailingSlash
  !insertmacro _STRIP_TRAILING_SLASH_BODY strip
FunctionEnd

Function un.StripTrailingSlash
  !insertmacro _STRIP_TRAILING_SLASH_BODY un_strip
FunctionEnd

!macro STRIP_TRAILING_SLASH VAR
  Push ${VAR}
  Call StripTrailingSlash
  Pop ${VAR}
!macroend

!macro UN_STRIP_TRAILING_SLASH VAR
  Push ${VAR}
  Call un.StripTrailingSlash
  Pop ${VAR}
!macroend

Function .onInit
  ; $UpgradeInstall=1 表示检测到旧安装（升级）；$TaskExists=1 表示当前已存在拾穗计划任务
  StrCpy $UpgradeInstall 0
  StrCpy $TaskExists 0
  StrCpy $TaskMigrateFailed 0
  StrCpy $LegacyDir ""
  StrCpy $PreviousShisuiDir ""
  StrCpy $UpdateView 0
  !insertmacro STRIP_TRAILING_SLASH $INSTDIR

  ; 1.3.9：/UPDATEVIEW（更新助手传入）→ 可视安装模式：跳过向导页，
  ; 直接显示 InstFiles 进度条与文件展开日志；仍可取消，取消按失败处理。
  ${GetOptions} "$CMDLINE" "/UPDATEVIEW" $R0
  ${IfNot} ${Errors}
    StrCpy $UpdateView 1
  ${EndIf}

  ; 自动读取旧版安装位置：拾穗 → 持仓参谋 → 旧默认目录（跳过已删除的失效注册表路径）
  StrCpy $0 ""
  ReadRegStr $1 HKCU "Software\${PRODUCT_DIR}" "InstallDir"
  ${If} $1 != ""
  ${AndIf} ${FileExists} "$1\*.*"
    StrCpy $0 $1
  ${Else}
    ReadRegStr $1 HKCU "${UNINST_KEY}" "InstallLocation"
    ${If} $1 != ""
    ${AndIf} ${FileExists} "$1\*.*"
      StrCpy $0 $1
    ${Else}
      ReadRegStr $1 HKCU "Software\${LEGACY_DIR}" "InstallDir"
      ${If} $1 != ""
      ${AndIf} ${FileExists} "$1\*.*"
        StrCpy $0 $1
      ${Else}
        ReadRegStr $1 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${LEGACY_DIR}" "InstallLocation"
        ${If} $1 != ""
        ${AndIf} ${FileExists} "$1\*.*"
          StrCpy $0 $1
        ${EndIf}
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ${If} $0 == ""
    IfFileExists "$LOCALAPPDATA\Programs\${LEGACY_DIR}\*.*" 0 +2
      StrCpy $0 "$LOCALAPPDATA\Programs\${LEGACY_DIR}"
  ${EndIf}
  ; 规范化旧安装目录的末尾分隔符，供跨目录判断与退役使用。
  ${If} $0 != ""
    !insertmacro STRIP_TRAILING_SLASH $0
  ${EndIf}
  ${If} $0 != ""
  ${AndIf} ${FileExists} "$0\*.*"
    ; 仅在用户没有通过 /D 指定自定义目录时沿用旧路径
    ${If} $INSTDIR == "$LOCALAPPDATA\Programs\${PRODUCT_DIR}"
      StrCpy $INSTDIR $0
    ${EndIf}
  ${EndIf}

  ; C2.2：经归属验证的前代 Shisui 目录（必须在本轮实际赋值，退役分支才可达）。
  ${If} $0 != ""
  ${AndIf} ${FileExists} "$0\${PRODUCT_EXE}"
    StrCpy $PreviousShisuiDir $0
    !insertmacro STRIP_TRAILING_SLASH $PreviousShisuiDir
  ${EndIf}

  ; 记录旧品牌遗留目录：必须有旧品牌注册路径，不能仅凭同名 CangMou.exe 认定。
  ReadRegStr $2 HKCU "Software\${LEGACY_DIR}" "InstallDir"
  ReadRegStr $3 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${LEGACY_DIR}" "InstallLocation"
  !insertmacro STRIP_TRAILING_SLASH $2
  !insertmacro STRIP_TRAILING_SLASH $3
  ${If} $0 != ""
  ${AndIf} ${FileExists} "$0\${LEGACY_EXE}"
  ${AndIfNot} ${FileExists} "$0\.shisui-owned"
  ${AndIfNot} ${FileExists} "$0\${PRODUCT_EXE}"
  ${If} $2 == "$0"
  ${OrIf} $3 == "$0"
    StrCpy $LegacyDir $0
  ${EndIf}
  ${ElseIf} ${FileExists} "$LOCALAPPDATA\Programs\${LEGACY_DIR}\${LEGACY_EXE}"
  ${AndIfNot} ${FileExists} "$LOCALAPPDATA\Programs\${LEGACY_DIR}\.shisui-owned"
  ${AndIfNot} ${FileExists} "$LOCALAPPDATA\Programs\${LEGACY_DIR}\${PRODUCT_EXE}"
    ReadRegStr $2 HKCU "Software\${LEGACY_DIR}" "InstallDir"
    ReadRegStr $3 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${LEGACY_DIR}" "InstallLocation"
    !insertmacro STRIP_TRAILING_SLASH $2
    !insertmacro STRIP_TRAILING_SLASH $3
    ${If} $2 == "$LOCALAPPDATA\Programs\${LEGACY_DIR}"
    ${OrIf} $3 == "$LOCALAPPDATA\Programs\${LEGACY_DIR}"
      StrCpy $LegacyDir "$LOCALAPPDATA\Programs\${LEGACY_DIR}"
    ${EndIf}
  ${EndIf}

  ; 判断是否升级：注册表旧目录中仍有旧版 exe、旧默认目录或当前默认目录已有程序
  ${If} $0 != ""
  ${AndIf} ${FileExists} "$0\${PRODUCT_EXE}"
    StrCpy $UpgradeInstall 1
  ${EndIf}
  ${If} $0 != ""
  ${AndIf} ${FileExists} "$0\${LEGACY_EXE}"
    StrCpy $UpgradeInstall 1
  ${EndIf}
  ${If} ${FileExists} "$LOCALAPPDATA\Programs\${PRODUCT_DIR}\${PRODUCT_EXE}"
    StrCpy $UpgradeInstall 1
  ${EndIf}
  ${If} ${FileExists} "$LOCALAPPDATA\Programs\${LEGACY_DIR}\${LEGACY_EXE}"
    StrCpy $UpgradeInstall 1
  ${EndIf}
  ; /D 指定的目录中若已有新版或旧版程序（便携版/旧版残留），同样按升级处理
  ${If} ${FileExists} "$INSTDIR\${PRODUCT_EXE}"
    StrCpy $UpgradeInstall 1
  ${EndIf}
  ${If} ${FileExists} "$INSTDIR\${LEGACY_EXE}"
    StrCpy $UpgradeInstall 1
  ${EndIf}

  ; 计划任务查询：0=不存在，3=存在（含禁用），4=查询失败（未知）。
  ; 查询失败时 $TaskExists=2：保留现有任务，绝不进入 /Create /F 覆盖分支。
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  File "/oname=$PLUGINSDIR\shisui-setup-helper.exe" "${PRODUCT_PAYLOAD_DIR}\shisui-setup-helper.exe"
  nsExec::ExecToStack '"$PLUGINSDIR\shisui-setup-helper.exe" task-migrate -QueryOnly'
  Pop $0
  ${If} $0 == "3"
    StrCpy $TaskExists 1
  ${ElseIf} $0 == "0"
    StrCpy $TaskExists 0
  ${Else}
    StrCpy $TaskExists 2
  ${EndIf}

  Call CheckWebView2
  Call CheckVCRuntime
  Call CloseRunningApps
FunctionEnd

; 检查 WebView2 Runtime。安装器是 32 位进程，32 位注册表视图在 64 位 Windows 上
; 会映射到 WOW6432Node；这是微软文档给出的 EdgeUpdate Clients 检测方式。
Function CheckWebView2
  SetRegView 32
  ReadRegStr $0 HKLM "SOFTWARE\Microsoft\EdgeUpdate\Clients\${WEBVIEW2_CLIENT_GUID}" "pv"
  ${If} $0 == ""
    ReadRegStr $0 HKCU "Software\Microsoft\EdgeUpdate\Clients\${WEBVIEW2_CLIENT_GUID}" "pv"
  ${EndIf}
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    MessageBox MB_OK|MB_ICONSTOP "未检测到 Microsoft Edge WebView2 Runtime。$\r$\n$\r$\n${PRODUCT_NAME} 需要 WebView2 才能显示界面。Windows 11 通常自带；部分 Windows 10 可能需要手动安装。$\r$\n$\r$\n请从以下地址下载并安装 WebView2 Runtime，然后重新运行安装程序：$\r$\n${WEBVIEW2_DOWNLOAD_URL}" /SD IDOK
    Abort
  ${EndIf}
  SetRegView lastused
FunctionEnd

; VC++ 运行库只做警告，不阻断安装；OCR（onnxruntime）在干净系统上可能依赖它。
Function CheckVCRuntime
  ; 优先用 Sysnative 访问 64 位系统目录，避免 32 位安装器被 WOW64 重定向到 SysWOW64。
  StrCpy $R7 "$WINDIR\System32"
  ${If} ${FileExists} "$WINDIR\Sysnative\*.*"
    StrCpy $R7 "$WINDIR\Sysnative"
  ${EndIf}
  ${IfNot} ${FileExists} "$R7\vcruntime140.dll"
  ${OrIfNot} ${FileExists} "$R7\msvcp140.dll"
    ${If} $UpdateView == 1
      DetailPrint "警告：未检测到 Microsoft Visual C++ 2015-2022 Redistributable，OCR 截图识别可能无法使用；更新将继续。"
    ${Else}
      MessageBox MB_OK|MB_ICONEXCLAMATION "未检测到 Microsoft Visual C++ 2015-2022 Redistributable（vcruntime140.dll / msvcp140.dll）。$\r$\n$\r$\nOCR 截图识别可能无法使用。建议安装 Microsoft Visual C++ 2015-2022 Redistributable（x64）后重新运行程序。$\r$\n$\r$\n安装程序将继续。" /SD IDOK
    ${EndIf}
  ${EndIf}
FunctionEnd

; 更新前关闭正在运行的新版/旧版程序，避免 exe 被占用。
; 注意：tasklist 的输出编码在 NSIS/nsExec 下不可靠，改用原生 helper 的进程快照退出码检测。
Function CloseRunningApps
  IfSilent close_silent
  ${If} $UpdateView == 1
    Goto close_silent
  ${EndIf}

  nsExec::ExecToStack '"$PLUGINSDIR\shisui-setup-helper.exe" process-exists -Name Shisui'
  Pop $0
  Pop $1
  ${If} $0 == 0
    MessageBox MB_YESNO|MB_ICONQUESTION "检测到 ${PRODUCT_NAME} 正在运行，安装程序需要先关闭它。是否继续？" IDYES kill_new IDNO abort_new
    Goto done_new
    kill_new:
      nsExec::Exec '"$SYSDIR\taskkill.exe" /IM ${PRODUCT_EXE} /F /T'
      Sleep 1500
      Goto done_new
    abort_new:
      Abort
    done_new:
  ${EndIf}

  nsExec::ExecToStack '"$PLUGINSDIR\shisui-setup-helper.exe" process-exists -Name CangMou'
  Pop $0
  Pop $1
  ${If} $0 == 0
    MessageBox MB_YESNO|MB_ICONQUESTION "检测到旧版程序正在运行，安装程序需要先关闭它。是否继续？" IDYES kill_old IDNO abort_old
    Goto done_old
    kill_old:
      nsExec::Exec '"$SYSDIR\taskkill.exe" /IM ${LEGACY_EXE} /F /T'
      Sleep 1500
      Goto done_old
    abort_old:
      Abort
    done_old:
  ${EndIf}

  nsExec::ExecToStack '"$PLUGINSDIR\shisui-setup-helper.exe" process-exists -Name shisui-cli'
  Pop $0
  Pop $1
  ${If} $0 == 0
    MessageBox MB_YESNO|MB_ICONQUESTION "检测到拾穗本地 MCP/CLI 桥（shisui-cli.exe）正在运行，安装程序需要先关闭它。是否继续？" IDYES kill_cli IDNO abort_cli
    Goto done_cli
    kill_cli:
      nsExec::Exec '"$SYSDIR\taskkill.exe" /IM ${CLI_EXE} /F'
      Sleep 800
      Goto done_cli
    abort_cli:
      Abort
    done_cli:
  ${EndIf}
  Goto close_done

  close_silent:
    ; 静默更新由独立原生更新助手启动安装器。这里只结束主程序与独立 CLI 桥本身，
    ; 不使用 /T：/T 可能连正在运行的安装器一起结束，导致更新中断。
    nsExec::Exec '"$SYSDIR\taskkill.exe" /IM ${PRODUCT_EXE} /F'
    nsExec::Exec '"$SYSDIR\taskkill.exe" /IM ${LEGACY_EXE} /F'
    nsExec::Exec '"$SYSDIR\taskkill.exe" /IM ${CLI_EXE} /F'
    Sleep 1500

  close_done:
FunctionEnd

; 目录归属与同名文件冲突预检：
; - 注册表 InstallLocation / Software\Shisui\InstallDir / 归属标记 / 旧品牌目录 → 视为本产品目录；
; - 否则若目标目录已有本产品的顶层同名文件或 assets/licenses，则中止，避免覆盖外来文件。
Function CheckInstallDirConflict
  StrCpy $CheckName ""
  !insertmacro STRIP_TRAILING_SLASH $INSTDIR
  ${If} $INSTDIR == ""
    IfSilent conflict_empty_silent
    MessageBox MB_OK|MB_ICONSTOP "安装目录不能为空。请选择有效的安装目录后重试。" /SD IDABORT
    Abort
    conflict_empty_silent:
      SetErrorLevel 2
      Abort
  ${EndIf}
  StrCpy $0 $INSTDIR 1 -1
  ${If} $0 == "\"
    StrCpy $CheckName "$INSTDIR"
    IfSilent conflict_root_silent
    MessageBox MB_OK|MB_ICONSTOP "不允许直接安装到磁盘根目录（$CheckName）。请选择子目录后重试。" /SD IDABORT
    Abort
    conflict_root_silent:
      SetErrorLevel 2
      Abort
  ${EndIf}
  StrCpy $OwnedInstall 0
  ${If} ${FileExists} "$INSTDIR\.shisui-owned"
  ${AndIf} ${FileExists} "$INSTDIR\.shisui-files"
  ${AndIf} ${FileExists} "$INSTDIR\.shisui-dirs"
    StrCpy $OwnedInstall 1
  ${EndIf}
  ReadRegStr $0 HKCU "${UNINST_KEY}" "InstallLocation"
  !insertmacro STRIP_TRAILING_SLASH $0
  ${If} $0 == "$INSTDIR"
    StrCpy $OwnedInstall 1
  ${EndIf}
  ReadRegStr $0 HKCU "Software\${PRODUCT_DIR}" "InstallDir"
  !insertmacro STRIP_TRAILING_SLASH $0
  ${If} $0 == "$INSTDIR"
    StrCpy $OwnedInstall 1
  ${EndIf}
  ; 旧品牌归属只来自实际旧品牌目录；现代拾穗原位升级不得因 PreviousShisuiDir==INSTDIR 获得清理权限。
  StrCpy $1 0
  ${If} $LegacyDir != ""
  ${AndIf} $LegacyDir == "$INSTDIR"
    StrCpy $1 1
  ${EndIf}

  ; 逐路径交给随包原生 helper：注册/标记只用于定位前代，不能授权整目录；
  ; 清单内文件才允许覆盖，清单外文件（含 CangMou.exe）保留并报冲突。
  InitPluginsDir
  ${IfNot} ${FileExists} "$PLUGINSDIR\payload-files.txt"
    File "/oname=$PLUGINSDIR\payload-files.txt" "${PRODUCT_PAYLOAD_DIR}\install-files.txt"
  ${EndIf}
  nsExec::ExecToStack '"$PLUGINSDIR\shisui-setup-helper.exe" check-install-conflict -Root "$INSTDIR" -Owned $OwnedInstall -LegacyOwned $1 -PayloadList "$PLUGINSDIR\payload-files.txt" -PendingVersion "${PRODUCT_VERSION_FULL}"'
  Pop $0
  Pop $1
  ${If} $0 != 0
    StrCpy $CheckName $1
    IfSilent conflict_silent
    MessageBox MB_OK|MB_ICONSTOP "目标目录中存在归属不清的文件或安装清单损坏：$CheckName$\r$\n$\r$\n安装程序不会覆盖或删除不属于本次安装的文件。请备份并移除冲突项，或选择空目录后重试。" /SD IDABORT
    Abort
    conflict_silent:
      SetErrorLevel 2
      Abort
  ${EndIf}
FunctionEnd

Function .onVerifyInstDir
  !insertmacro STRIP_TRAILING_SLASH $INSTDIR
  ${If} $INSTDIR == ""
    Abort
  ${EndIf}
  StrCpy $0 $INSTDIR 1 -1
  ${If} $0 == "\"
    Abort
  ${EndIf}
FunctionEnd

Section "主程序（必需）" SecMain
  ; C2：主程序组件不可取消（RO = read-only，勾选框置灰），避免任务/托盘等组件
  ; 指向一个没有被安装的主程序。
  SectionIn RO
  SetShellVarContext current
  ; 静默安装也要做冲突预检（GUI 已在目录页做过）。
  Call CheckInstallDirConflict
  ${If} $PreviousShisuiDir != ""
    !insertmacro STRIP_TRAILING_SLASH $PreviousShisuiDir
    StrCpy $0 $PreviousShisuiDir 1 -1
    ${If} $0 == "\"
      StrCpy $PreviousShisuiDir ""
    ${EndIf}
  ${EndIf}
  SetOutPath "$INSTDIR"
  ; C2.2：受控待完成状态。记录目标目录、候选版本、前代身份与阶段。
  InitPluginsDir
  ClearErrors
  nsExec::ExecToStack '"$PLUGINSDIR\shisui-setup-helper.exe" write-pending -Root "$INSTDIR" -Version "${PRODUCT_VERSION_FULL}" -PreviousDir "$PreviousShisuiDir" -Stage pre_payload'
  Pop $0
  Pop $1
  ${If} $0 != 0
    Goto install_payload_failed
  ${EndIf}

  ClearErrors
  File "${PRODUCT_PAYLOAD_DIR}\${PRODUCT_EXE}"
  File "${PRODUCT_PAYLOAD_DIR}\shisui-setup-helper.exe"
  File "${PRODUCT_PAYLOAD_DIR}\shisui-cli.exe"
  File "${PRODUCT_PAYLOAD_DIR}\README.txt"
  File "${PRODUCT_PAYLOAD_DIR}\THIRD_PARTY_NOTICES.md"
  File "${PRODUCT_PAYLOAD_DIR}\daily_report.cmd"
  File /r "${PRODUCT_PAYLOAD_DIR}\agent"
  File /r "${PRODUCT_PAYLOAD_DIR}\assets"
  ; C1：随包第三方许可证资料（正文 + 每 crate 副本 + 清单），缺文件时构建脚本已校验。
  File /r "${PRODUCT_PAYLOAD_DIR}\licenses"
  ; 备份上一代现代安装清单，新清单落盘后安全清理旧版已移除文件（防 N->N+1->N+2 升级自锁）。
  Delete "$PLUGINSDIR\prev-files.txt"
  Delete "$PLUGINSDIR\prev-dirs.txt"
  ${If} ${FileExists} "$INSTDIR\.shisui-files"
    CopyFiles /SILENT "$INSTDIR\.shisui-files" "$PLUGINSDIR\prev-files.txt"
  ${EndIf}
  ${If} ${FileExists} "$INSTDIR\.shisui-dirs"
    CopyFiles /SILENT "$INSTDIR\.shisui-dirs" "$PLUGINSDIR\prev-dirs.txt"
  ${EndIf}
  ; C2：卸载清单（安装时生成，卸载器按清单逐文件删除，不再递归删除整个目录）。
  File /oname=.shisui-files "${PRODUCT_PAYLOAD_DIR}\install-files.txt"
  File /oname=.shisui-dirs "${PRODUCT_PAYLOAD_DIR}\install-dirs.txt"
  SetFileAttributes "$INSTDIR\.shisui-files" HIDDEN
  SetFileAttributes "$INSTDIR\.shisui-dirs" HIDDEN
  IfErrors install_payload_failed
  ${IfNot} ${FileExists} "$INSTDIR\${PRODUCT_EXE}"
    Goto install_payload_failed
  ${EndIf}
  ${IfNot} ${FileExists} "$INSTDIR\.shisui-files"
    Goto install_payload_failed
  ${EndIf}
  ${IfNot} ${FileExists} "$INSTDIR\.shisui-dirs"
    Goto install_payload_failed
  ${EndIf}
  ${If} ${FileExists} "$PLUGINSDIR\prev-files.txt"
    ClearErrors
    nsExec::ExecToStack '"$PLUGINSDIR\shisui-setup-helper.exe" prune-obsolete -Root "$INSTDIR" -OldFiles "$PLUGINSDIR\prev-files.txt" -NewFiles "$INSTDIR\.shisui-files" -OldDirs "$PLUGINSDIR\prev-dirs.txt" -NewDirs "$INSTDIR\.shisui-dirs"'
    Pop $0
    Pop $1
    ${If} $0 != 0
      DetailPrint "清理旧版残留文件失败：$1"
      Goto install_payload_failed
    ${EndIf}
  ${EndIf}

  ClearErrors
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  IfErrors install_write_failed
  ${IfNot} ${FileExists} "$INSTDIR\Uninstall.exe"
    Goto install_write_failed
  ${EndIf}
  nsExec::ExecToStack '"$PLUGINSDIR\shisui-setup-helper.exe" write-pending -Root "$INSTDIR" -Version "${PRODUCT_VERSION_FULL}" -PreviousDir "$PreviousShisuiDir" -Stage payload_done'
  Pop $0
  Pop $1
  ${If} $0 != 0
    Goto install_stage_failed
  ${EndIf}

  ${If} $PreviousShisuiDir != ""
  ${AndIf} $PreviousShisuiDir != "$INSTDIR"
    InitPluginsDir
    nsExec::ExecToStack '"$PLUGINSDIR\shisui-setup-helper.exe" retire-old-uninstaller -NewDir "$INSTDIR" -PreviousDir "$PreviousShisuiDir" -Version "${PRODUCT_VERSION_FULL}" -Apply'
    Pop $0
    Pop $1
    ${If} $0 == 0
      DetailPrint "已退役旧卸载入口：$1；旧目录用户文件保留。"
    ${ElseIf} $0 == 11
      DetailPrint "旧安装与新安装是同一目录，无需退役卸载入口。"
    ${ElseIf} $0 == 13
      DetailPrint "旧安装没有卸载入口，无需退役。"
    ${Else}
      SetErrorLevel 2
      DetailPrint "旧卸载入口退役失败（exit $0）：$1；旧安装、快捷方式、注册项与任务保留。"
      IfSilent retire_abort_done
      MessageBox MB_OK|MB_ICONSTOP "旧版卸载入口退役失败（exit $0）：$1。旧安装、快捷方式、注册项与任务已保留；请手动处理旧卸载入口后重试。" /SD IDOK
      retire_abort_done:
      Quit
    ${EndIf}
    nsExec::ExecToStack '"$PLUGINSDIR\shisui-setup-helper.exe" write-pending -Root "$INSTDIR" -Version "${PRODUCT_VERSION_FULL}" -PreviousDir "$PreviousShisuiDir" -Stage retired'
    Pop $0
    Pop $1
    ${If} $0 != 0
      Goto install_stage_failed
    ${EndIf}
  ${EndIf}

  ; C2.2：退役成功后才迁移任务；任务失败时把旧卸载入口恢复，保留旧安装可用性。
  ${If} $TaskExists == 1
    Call MigrateDailyTask
    ${If} $TaskMigrateFailed == 1
      ${If} $PreviousShisuiDir != ""
      ${AndIf} $PreviousShisuiDir != "$INSTDIR"
        nsExec::ExecToStack '"$PLUGINSDIR\shisui-setup-helper.exe" retire-old-uninstaller -NewDir "$INSTDIR" -PreviousDir "$PreviousShisuiDir" -Version "${PRODUCT_VERSION_FULL}" -Undo'
        Pop $2
        Pop $3
        ${If} $2 != 0
        ${AndIf} $2 != 13
          SetErrorLevel 6
          DetailPrint "任务迁移失败且旧卸载入口撤销失败（exit $2）：$3；恢复件保留在 $PreviousShisuiDir\Uninstall.exe.retired-${PRODUCT_VERSION_FULL}。"
          IfSilent undo_abort_done
          MessageBox MB_OK|MB_ICONSTOP "任务迁移失败，且旧卸载入口撤销失败（exit $2）。恢复件保留在：$PreviousShisuiDir\Uninstall.exe.retired-${PRODUCT_VERSION_FULL}。请手动恢复后再试。" /SD IDOK
          undo_abort_done:
          Quit
        ${EndIf}
        DetailPrint "任务迁移失败后的退役回滚（exit $2）：$3"
      ${EndIf}
      SetErrorLevel 4
      DetailPrint "计划任务迁移失败：已恢复旧卸载入口（如已退役），保留旧安装、快捷方式与注册项，安装器返回非成功。"
      IfSilent task_abort_done
      MessageBox MB_OK|MB_ICONSTOP "计划任务迁移失败。已恢复旧卸载入口（如已退役），旧安装、快捷方式与注册项已保留；请修复任务后重新运行安装程序。" /SD IDOK
      task_abort_done:
      Quit
    ${EndIf}
  ${ElseIf} $TaskExists == 2
    DetailPrint "计划任务查询失败（状态未知）：保留现有任务，不创建、不覆盖；请稍后手动检查任务计划程序。"
  ${EndIf}
  nsExec::ExecToStack '"$PLUGINSDIR\shisui-setup-helper.exe" write-pending -Root "$INSTDIR" -Version "${PRODUCT_VERSION_FULL}" -PreviousDir "$PreviousShisuiDir" -Stage task_done'
  Pop $0
  Pop $1
  ${If} $0 != 0
    Goto install_stage_failed
  ${EndIf}

  CreateDirectory "$SMPROGRAMS\${PRODUCT_NAME}"
  CreateShortCut "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk" "$INSTDIR\${PRODUCT_EXE}"
  CreateShortCut "$SMPROGRAMS\${PRODUCT_NAME}\使用说明.lnk" "$INSTDIR\README.txt"
  CreateShortCut "$SMPROGRAMS\${PRODUCT_NAME}\卸载 ${PRODUCT_NAME}.lnk" "$INSTDIR\Uninstall.exe"
  CreateShortCut "$SMPROGRAMS\${PRODUCT_NAME}\立即生成研判报告.lnk" "$INSTDIR\daily_report.cmd" "" "$INSTDIR\${PRODUCT_EXE}" 0
  CreateShortCut "$SMPROGRAMS\${PRODUCT_NAME}\研判报告文件夹.lnk" "$APPDATA\ashare-quant\reports"
  CreateDirectory "$APPDATA\ashare-quant\reports"
  CreateShortCut "$DESKTOP\${PRODUCT_NAME}.lnk" "$INSTDIR\${PRODUCT_EXE}"

  WriteRegStr HKCU "Software\${PRODUCT_DIR}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${PRODUCT_NAME}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${PRODUCT_VERSION4}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "${PRODUCT_PUBLISHER}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\${PRODUCT_EXE}"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" "$0"

  ; C2：目录归属标记（仅用于识别“本安装写过这个目录”，不授权整目录递归删除）。
  FileOpen $2 "$INSTDIR\.shisui-owned" w
  FileWrite $2 "installed by ${PRODUCT_NAME} Setup ${PRODUCT_VERSION_FULL}"
  FileClose $2
  SetFileAttributes "$INSTDIR\.shisui-owned" HIDDEN

  ; 提交条件核验：快捷方式、注册项、归属标记必须实际落地，否则不得进入旧品牌清理。
  ${IfNot} ${FileExists} "$DESKTOP\${PRODUCT_NAME}.lnk"
    Goto install_commit_failed
  ${EndIf}
  ${IfNot} ${FileExists} "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk"
    Goto install_commit_failed
  ${EndIf}
  ${IfNot} ${FileExists} "$INSTDIR\.shisui-owned"
    Goto install_commit_failed
  ${EndIf}
  ReadRegStr $0 HKCU "${UNINST_KEY}" "DisplayVersion"
  ${If} $0 != "${PRODUCT_VERSION4}"
    Goto install_commit_failed
  ${EndIf}

  ; 旧品牌清理放到新安装提交成功之后；仅当本目录确属旧品牌时执行。
  ClearErrors
  ${If} $LegacyDir == "$INSTDIR"
  Delete "$INSTDIR\${LEGACY_EXE}"
  Delete "$DESKTOP\${LEGACY_NAME}.lnk"
  Delete "$SMPROGRAMS\${LEGACY_NAME}\${LEGACY_NAME}.lnk"
  Delete "$SMPROGRAMS\${LEGACY_NAME}\使用说明.lnk"
  Delete "$SMPROGRAMS\${LEGACY_NAME}\卸载 ${LEGACY_NAME}.lnk"
  Delete "$SMPROGRAMS\${LEGACY_NAME}\立即生成研判报告.lnk"
  Delete "$SMPROGRAMS\${LEGACY_NAME}\研判报告文件夹.lnk"
  RMDir "$SMPROGRAMS\${LEGACY_NAME}"
  nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /F /TN "CangMou Daily Report"'
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${LEGACY_DIR}"
  ${EndIf}
  ClearErrors

  ; 旧版遗留目录：当前安装不在旧目录时，只清理已知旧版文件并尝试删除空目录；
  ; 用户文件、资产与数据一律保留。
  ${If} $LegacyDir != ""
  ${AndIf} $LegacyDir != "$INSTDIR"
    Delete "$LegacyDir\${LEGACY_EXE}"
    ; 只删旧品牌主程序；同名用户文本保留。
    Delete "$DESKTOP\${LEGACY_NAME}.lnk"
    Delete "$SMPROGRAMS\${LEGACY_NAME}\${LEGACY_NAME}.lnk"
    Delete "$SMPROGRAMS\${LEGACY_NAME}\使用说明.lnk"
    Delete "$SMPROGRAMS\${LEGACY_NAME}\卸载 ${LEGACY_NAME}.lnk"
    RMDir "$SMPROGRAMS\${LEGACY_NAME}"
    nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /F /TN "CangMou Daily Report"'
    DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${LEGACY_DIR}"
    DeleteRegKey HKCU "Software\${LEGACY_DIR}"
    RMDir "$LegacyDir"
    DetailPrint "已清理旧版遗留目录 $LegacyDir 中的已知旧版文件；用户文件与非空子目录保留。"
  ${EndIf}

  ; 任务迁移与退役已在写入快捷方式/注册项之前完成；失败会 Quit 并保留旧状态。
  Delete "$INSTDIR\.shisui-pending"
  Goto install_done
  install_payload_failed:
    SetErrorLevel 5
    DetailPrint "写入安装载荷失败：保留 .shisui-pending 与已确认归属文件，修复磁盘/权限后可在原目录重试。"
    IfSilent install_payload_abort_done
    MessageBox MB_OK|MB_ICONSTOP "写入安装载荷失败。已保留待完成状态，修复磁盘/权限后可在同一目录重试。" /SD IDOK
    install_payload_abort_done:
    Quit
  install_commit_failed:
    ${If} $PreviousShisuiDir != ""
    ${AndIf} $PreviousShisuiDir != "$INSTDIR"
      nsExec::ExecToStack '"$PLUGINSDIR\shisui-setup-helper.exe" retire-old-uninstaller -NewDir "$INSTDIR" -PreviousDir "$PreviousShisuiDir" -Version "${PRODUCT_VERSION_FULL}" -Undo'
      Pop $2
      Pop $3
      DetailPrint "提交失败后的旧卸载入口回滚（exit $2）：$3"
    ${EndIf}
    SetErrorLevel 8
    DetailPrint "安装提交核验失败：快捷方式、注册项或归属标记未落地，旧品牌清理未执行。"
    IfSilent install_commit_abort_done
    MessageBox MB_OK|MB_ICONSTOP "安装提交核验失败。快捷方式、注册项或归属标记未全部落地；旧品牌清理已跳过，请检查权限后重试。" /SD IDOK
    install_commit_abort_done:
    Quit
  install_stage_failed:
    ${If} $PreviousShisuiDir != ""
    ${AndIf} $PreviousShisuiDir != "$INSTDIR"
      nsExec::ExecToStack '"$PLUGINSDIR\shisui-setup-helper.exe" retire-old-uninstaller -NewDir "$INSTDIR" -PreviousDir "$PreviousShisuiDir" -Version "${PRODUCT_VERSION_FULL}" -Undo'
      Pop $2
      Pop $3
      DetailPrint "阶段写入失败后的旧卸载入口回滚（exit $2）：$3"
    ${EndIf}
    SetErrorLevel 7
    DetailPrint "写入安装阶段记录失败：保留 .shisui-pending 与已发生的副作用，请检查磁盘/权限后按提示恢复。"
    IfSilent install_stage_abort_done
    MessageBox MB_OK|MB_ICONSTOP "写入安装阶段记录失败。已保留待完成状态；如旧卸载入口已退役，请检查旧目录恢复件后再重试。" /SD IDOK
    install_stage_abort_done:
    Quit
  install_write_failed:
    SetErrorLevel 3
    DetailPrint "写入新卸载入口失败：保留旧安装、快捷方式、注册项与任务，安装器返回非成功。"
    IfSilent install_abort_done
    MessageBox MB_OK|MB_ICONSTOP "写入新卸载入口失败。旧安装、快捷方式、注册项与任务已保留；请检查磁盘权限后重试。" /SD IDOK
    install_abort_done:
    Quit
  install_done:
SectionEnd

Function un.CloseRunningApps
  IfSilent un_close_silent

  nsExec::ExecToStack '"$PLUGINSDIR\shisui-setup-helper.exe" process-exists -Name Shisui'
  Pop $0
  Pop $1
  ${If} $0 == 0
    MessageBox MB_YESNO|MB_ICONQUESTION "检测到 ${PRODUCT_NAME} 正在运行，卸载程序需要先关闭它。是否继续？" IDYES un_kill_new IDNO un_abort_new
    Goto un_done_new
    un_kill_new:
      nsExec::Exec '"$SYSDIR\taskkill.exe" /IM ${PRODUCT_EXE} /F /T'
      Sleep 1500
      Goto un_done_new
    un_abort_new:
      Abort
    un_done_new:
  ${EndIf}

  nsExec::ExecToStack '"$PLUGINSDIR\shisui-setup-helper.exe" process-exists -Name CangMou'
  Pop $0
  Pop $1
  ${If} $0 == 0
    MessageBox MB_YESNO|MB_ICONQUESTION "检测到旧版程序正在运行，卸载程序需要先关闭它。是否继续？" IDYES un_kill_old IDNO un_abort_old
    Goto un_done_old
    un_kill_old:
      nsExec::Exec '"$SYSDIR\taskkill.exe" /IM ${LEGACY_EXE} /F /T'
      Sleep 1500
      Goto un_done_old
    un_abort_old:
      Abort
    un_done_old:
  ${EndIf}

  nsExec::ExecToStack '"$PLUGINSDIR\shisui-setup-helper.exe" process-exists -Name shisui-cli'
  Pop $0
  Pop $1
  ${If} $0 == 0
    MessageBox MB_YESNO|MB_ICONQUESTION "检测到拾穗本地 MCP/CLI 桥（shisui-cli.exe）正在运行，卸载程序需要先关闭它。是否继续？" IDYES un_kill_cli IDNO un_abort_cli
    Goto un_done_cli
    un_kill_cli:
      nsExec::Exec '"$SYSDIR\taskkill.exe" /IM ${CLI_EXE} /F'
      Sleep 800
      Goto un_done_cli
    un_abort_cli:
      Abort
    un_done_cli:
  ${EndIf}
  Goto un_close_done

  un_close_silent:
    nsExec::Exec '"$SYSDIR\taskkill.exe" /IM ${PRODUCT_EXE} /F /T'
    nsExec::Exec '"$SYSDIR\taskkill.exe" /IM ${LEGACY_EXE} /F /T'
    nsExec::Exec '"$SYSDIR\taskkill.exe" /IM ${CLI_EXE} /F'
    Sleep 1500

  un_close_done:
FunctionEnd

; 仅在确认任务不存在且需要创建时调用；/F 只在这里用于幂等创建。
; S6-1：必须消费 schtasks 返回码；失败不得以成功结束（静默安装同样返回非 0）。
Function CreateDailyTask
  ClearErrors
  nsExec::ExecToLog '"$SYSDIR\schtasks.exe" /Create /F /TN "Shisui Daily Report" /TR "\$\"$INSTDIR\${PRODUCT_EXE}\$\" --report" /SC WEEKLY /D MON,TUE,WED,THU,FRI /ST 16:10'
  Pop $0
  ${If} $0 == 0
    DetailPrint "计划任务创建成功（schtasks exit 0）。"
  ${Else}
    SetErrorLevel 9
    DetailPrint "计划任务创建失败（schtasks exit $0）：程序已安装，但每日自动研判未启用。"
    IfSilent task_create_failed_done
    MessageBox MB_OK|MB_ICONSTOP "每日自动研判计划任务创建失败（schtasks exit $0）。程序已安装，但每日自动研判未启用；请以管理员身份重新运行安装程序，或在 Windows 任务计划程序中手动创建。" /SD IDOK
    task_create_failed_done:
  ${EndIf}
FunctionEnd

; C2/C3：升级且目录变化时迁移已有任务的程序路径。
; 保留原任务的启用/禁用状态与时间设置（只改 XML 里的 Command/Arguments）；
; 不重新创建任务、不产生重复任务；用户禁用的任务保持禁用。
; 退出码：0=成功/无需变更；4=查询失败（区别于任务不存在）；其余=迁移失败。
Function MigrateDailyTask
  StrCpy $TaskMigrateFailed 0
  InitPluginsDir
  nsExec::ExecToStack '"$PLUGINSDIR\shisui-setup-helper.exe" task-migrate -TargetExe "$INSTDIR\${PRODUCT_EXE}"'
  Pop $0
  Pop $1
  ${If} $0 == "0"
    DetailPrint "计划任务检查完成：未发现已有任务（不创建）。"
  ${ElseIf} $0 == "3"
    DetailPrint "计划任务迁移成功：仅更新程序路径与参数，触发器、时间与启用/禁用状态保留。"
  ${ElseIf} $0 == "6"
    DetailPrint "计划任务已指向当前程序，无需变更。"
  ${ElseIf} $0 == "4"
    StrCpy $TaskMigrateFailed 1
    ; C2：查询失败与「任务不存在」分开提示，失败原因可见。
    DetailPrint "计划任务查询失败（exit 4）：$1；保留现有任务，未创建覆盖。"
  ${Else}
    StrCpy $TaskMigrateFailed 1
    DetailPrint "计划任务迁移未完成（exit $0）：$1；请重新运行安装程序或手动更新任务。"
  ${EndIf}
FunctionEnd

Section "每日自动研判（工作日 16:10）" SecDaily
  ; C2：已有任务的迁移已随主程序步骤完成；本组件只负责「新增」任务。
  ; H8：/UPDATEVIEW 是更新路径，即使任务不存在也绝不新增；普通交互安装才创建。
  ${If} $TaskExists == 1
    DetailPrint "已有「Shisui Daily Report」计划任务：启用/禁用与时间设置保持不变（路径迁移已随主程序完成）。"
  ${ElseIf} $TaskExists == 2
    DetailPrint "计划任务查询失败：保留现有任务，不创建、不覆盖。"
  ${ElseIf} $UpdateView == 1
    DetailPrint "更新模式且未发现计划任务：保持无任务状态，不新增每日任务。"
  ${ElseIf} $UpgradeInstall == 1
  ${AndIf} ${Silent}
    DetailPrint "静默升级且未发现计划任务，按用户此前选择不创建。"
  ${Else}
    Call CreateDailyTask
  ${EndIf}
SectionEnd

Section "Uninstall"
  InitPluginsDir
  File "/oname=$PLUGINSDIR\shisui-setup-helper.exe" "${PRODUCT_PAYLOAD_DIR}\shisui-setup-helper.exe"
  Call un.CloseRunningApps
  SetShellVarContext current
  !insertmacro UN_STRIP_TRAILING_SLASH $INSTDIR
  StrCpy $0 $INSTDIR 1 -1
  ${If} $INSTDIR == ""
  ${OrIf} $0 == "\"
    MessageBox MB_OK|MB_ICONSTOP "安装根目录无效（$INSTDIR），已停止卸载以避免误删。" /SD IDOK
    Abort
  ${EndIf}

  ; 归属判定：注册表 InstallLocation 指向本目录才算“当前安装”。
  ; 若注册表指向另一个目录（旧目录/迁移后遗留），只删除本目录内的自有文件，
  ; 不动快捷方式、计划任务、注册表与运行数据，避免破坏当前安装。
  StrCpy $OwnedInstall 0
  ReadRegStr $0 HKCU "${UNINST_KEY}" "InstallLocation"
  !insertmacro UN_STRIP_TRAILING_SLASH $0
  ${If} $0 == "$INSTDIR"
    StrCpy $OwnedInstall 1
  ${ElseIf} $0 == ""
    ${If} ${FileExists} "$INSTDIR\.shisui-owned"
      StrCpy $OwnedInstall 1
    ${EndIf}
  ${EndIf}

  ; C2/C2.4：清单卸载交给随包原生 helper 做规范化路径、重解析点与 EOF 校验；
  ; 助手失败时停止删除，避免被篡改的清单越界删除。
  ${If} ${FileExists} "$INSTDIR\.shisui-dirs"
  ${AndIfNot} ${FileExists} "$INSTDIR\.shisui-files"
    MessageBox MB_OK|MB_ICONSTOP "安装清单不完整（只有 .shisui-dirs，缺少 .shisui-files），已停止卸载以避免误删。" /SD IDOK
    Abort
  ${EndIf}
  ${If} ${FileExists} "$INSTDIR\.shisui-owned"
  ${AndIfNot} ${FileExists} "$INSTDIR\.shisui-files"
  ${AndIfNot} ${FileExists} "$INSTDIR\.shisui-dirs"
    MessageBox MB_OK|MB_ICONSTOP "检测到现代安装标记但两份卸载清单均缺失，已停止卸载以避免误删。" /SD IDOK
    Abort
  ${EndIf}
  ${If} ${FileExists} "$INSTDIR\.shisui-files"
    ${IfNot} ${FileExists} "$INSTDIR\.shisui-dirs"
      DetailPrint "现代安装缺少 .shisui-dirs，拒绝走旧版删除分支。"
      MessageBox MB_OK|MB_ICONSTOP "安装清单不完整（缺少 .shisui-dirs），已停止卸载以避免误删。请修复清单后重试。" /SD IDOK
      Abort
    ${EndIf}
    InitPluginsDir
    nsExec::ExecToStack '"$PLUGINSDIR\shisui-setup-helper.exe" uninstall-manifest -Root "$INSTDIR" -FilesManifest "$INSTDIR\.shisui-files" -DirsManifest "$INSTDIR\.shisui-dirs" -Apply'
    Pop $0
    Pop $1
    ${If} $0 != 0
      DetailPrint "卸载清单校验/删除失败（exit $0）：$1"
      MessageBox MB_OK|MB_ICONSTOP "卸载清单校验失败，已停止删除以避免误删：$1" /SD IDOK
      Abort
    ${EndIf}
    Delete "$INSTDIR\.shisui-files"
    Delete "$INSTDIR\.shisui-dirs"
  ${Else}
    ; 真旧版没有清单：只删除明确已知的本程序文件；assets/licenses 只删已知正文，
    ; 其余内容与目录保留。
    Delete "$INSTDIR\daily_report.cmd"
    Delete "$INSTDIR\${PRODUCT_EXE}"
    Delete "$INSTDIR\README.txt"
    Delete "$INSTDIR\THIRD_PARTY_NOTICES.md"
    Delete "$INSTDIR\Uninstall.exe"
    Delete "$INSTDIR\${LEGACY_EXE}"
    ; 使用说明.txt / task_setup.log 可能是用户同名文件，旧版分支也不删除。
    Delete "$INSTDIR\assets\ocr\onnxruntime.dll"
    Delete "$INSTDIR\assets\ocr\ch_PP-OCRv4_det_infer.onnx"
    Delete "$INSTDIR\assets\ocr\ch_PP-OCRv4_rec_infer.onnx"
    Delete "$INSTDIR\assets\ocr\ppocr_keys_v1.txt"
    Delete "$INSTDIR\licenses\APACHE-2.0.txt"
    Delete "$INSTDIR\licenses\MIT.txt"
    Delete "$INSTDIR\licenses\BSD-3-Clause.txt"
    Delete "$INSTDIR\licenses\MPL-2.0.txt"
    Delete "$INSTDIR\licenses\Zlib.txt"
    Delete "$INSTDIR\licenses\ONNX-Runtime-LICENSE.txt"
    Delete "$INSTDIR\licenses\ONNX-Runtime-ThirdPartyNotices.txt"
    Delete "$INSTDIR\licenses\ECharts-NOTICE.txt"
    RMDir "$INSTDIR\assets\ocr"
    RMDir "$INSTDIR\assets"
    RMDir "$INSTDIR\licenses"
  ${EndIf}

  Delete "$INSTDIR\.shisui-owned"
  Delete "$INSTDIR\Uninstall.exe"
  ; 只删除空目录；目录内还有清单外文件时 RMDir 自动失败并保留。
  RMDir "$INSTDIR"

  ${If} $OwnedInstall == 1
    Delete "$DESKTOP\${PRODUCT_NAME}.lnk"
    Delete "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk"
    Delete "$SMPROGRAMS\${PRODUCT_NAME}\使用说明.lnk"
    Delete "$SMPROGRAMS\${PRODUCT_NAME}\卸载 ${PRODUCT_NAME}.lnk"
    Delete "$SMPROGRAMS\${PRODUCT_NAME}\立即生成研判报告.lnk"
    Delete "$SMPROGRAMS\${PRODUCT_NAME}\研判报告文件夹.lnk"
    RMDir "$SMPROGRAMS\${PRODUCT_NAME}"
    Delete "$DESKTOP\${LEGACY_NAME}.lnk"
    Delete "$SMPROGRAMS\${LEGACY_NAME}\${LEGACY_NAME}.lnk"
    Delete "$SMPROGRAMS\${LEGACY_NAME}\使用说明.lnk"
    Delete "$SMPROGRAMS\${LEGACY_NAME}\卸载 ${LEGACY_NAME}.lnk"
    RMDir "$SMPROGRAMS\${LEGACY_NAME}"
    nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /F /TN "Shisui Daily Report"'
    nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /F /TN "CangMou Daily Report"'
    DeleteRegKey HKCU "${UNINST_KEY}"
    DeleteRegKey HKCU "Software\${PRODUCT_DIR}"
    DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${LEGACY_DIR}"
    DeleteRegKey HKCU "Software\${LEGACY_DIR}"
    RMDir /r "$LOCALAPPDATA\com.shisui.desk"
    RMDir /r "$LOCALAPPDATA\com.cangmou.desk"
    RMDir /r "$APPDATA\com.cangmou.desk"
    DetailPrint "已删除本安装的快捷方式、计划任务、注册项与 WebView2 运行数据。"
  ${Else}
    DetailPrint "当前安装归属不在 $INSTDIR（注册表 InstallLocation=$0）：跳过快捷方式、计划任务、注册项与运行数据，避免影响另一份安装。"
  ${EndIf}
  ; 产品文案承诺保留持仓、设置与研判报告。
  DetailPrint "保留持仓、设置与研判报告：$APPDATA\ashare-quant（未删除）。"
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} "拾穗主程序、OCR 模型与使用说明（必需；升级时同时迁移已有计划任务的程序路径，启用/禁用与时间不变）。"
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDaily} "新增每日自动任务（工作日 16:10 自动生成研判报告，保存在 %APPDATA%\ashare-quant\reports）。已有任务不受本选项影响，需移除请在卸载时或任务计划程序中操作。"
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function .onGUIEnd
FunctionEnd
