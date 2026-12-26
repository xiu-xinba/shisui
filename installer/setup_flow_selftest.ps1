$ErrorActionPreference = "Stop"
$nsiPath = Join-Path $PSScriptRoot "setup.nsi"
$nsi = Get-Content -LiteralPath $nsiPath -Raw -Encoding UTF8
$failed = 0
function Fail([string]$m) { Write-Output "SETUP_FLOW_FAIL: $m"; $script:failed++ }
$payloadAt = $nsi.IndexOf('File "${PRODUCT_PAYLOAD_DIR}')
$legacyRegAt = $nsi.IndexOf('DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${LEGACY_DIR}"')
$shortcutAt = $nsi.IndexOf('CreateShortCut "$SMPROGRAMS')
$pendingAt = $nsi.IndexOf('write-pending')
if ($payloadAt -lt 0 -or $legacyRegAt -lt 0 -or $shortcutAt -lt 0) { Fail "关键锚点缺失" }
if ($legacyRegAt -lt $payloadAt) { Fail "旧品牌注册项仍在载荷写入前清理" }
if ($legacyRegAt -lt $shortcutAt) { Fail "旧品牌清理未放到提交成功之后" }
if ($pendingAt -lt 0 -or $pendingAt -gt $payloadAt) { Fail "pending 未在载荷前建立" }
$clearAt = $nsi.LastIndexOf("ClearErrors", $payloadAt)
if ($clearAt -lt 0 -or $payloadAt - $clearAt -gt 200) { Fail "载荷前未清理上一阶段错误标志" }
if (-not $nsi.Contains("IfErrors install_payload_failed")) { Fail "载荷写入错误未接入 exit 5 分支" }
if (-not $nsi.Contains("SetErrorLevel 5")) { Fail "载荷失败未设置 exit 5" }
if (-not $nsi.Contains("SetErrorLevel 3")) { Fail "新卸载入口失败未设置 exit 3" }
if (-not $nsi.Contains("SetErrorLevel 6")) { Fail "撤销失败未设置 exit 6" }
if (-not $nsi.Contains("SetErrorLevel 7")) { Fail "阶段记录失败未设置 exit 7" }
if (-not $nsi.Contains("SetErrorLevel 8")) { Fail "提交核验失败未设置 exit 8" }
if (-not $nsi.Contains("install_commit_failed")) { Fail "缺少提交核验失败分支" }
if (-not $nsi.Contains('WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${PRODUCT_VERSION4}"')) { Fail "卸载项 DisplayVersion 未写四段版本" }
if (-not $nsi.Contains('${If} $0 != "${PRODUCT_VERSION4}"')) { Fail "提交核验未按四段版本比对 DisplayVersion" }
if (-not $nsi.Contains("-Stage payload_done") -or -not $nsi.Contains("-Stage retired") -or -not $nsi.Contains("-Stage task_done")) { Fail "pending 阶段更新不完整" }
$ownedStart = $nsi.IndexOf('StrCpy $1 0')
if ($ownedStart -lt 0 -or $ownedStart + 500 -gt $nsi.Length) {
    Fail "缺少 StrCpy `$1 0 归属判定块"
} else {
    $ownedBlock = $nsi.Substring($ownedStart, 500)
    if ($ownedBlock -match "PreviousShisuiDir") { Fail "PreviousShisuiDir 仍在授予旧品牌清理权限" }
}
$cleanupGuard = $nsi.IndexOf('$' + '{If} $LegacyDir == "$INSTDIR"')
$legacyDelete = $nsi.IndexOf('Delete "$INSTDIR\$' + '{LEGACY_EXE}"')
if ($cleanupGuard -lt 0 -or $legacyDelete -lt 0 -or $cleanupGuard -gt $legacyDelete) { Fail "旧品牌清理未按 LegacyDir 守卫" }

# 1.3.9：/UPDATEVIEW 可视安装模式（更新助手传入；显示进度条与文件展开日志）。
if (-not $nsi.Contains('${GetOptions} "$CMDLINE" "/UPDATEVIEW"')) { Fail "缺少 /UPDATEVIEW 参数检测" }
if (-not $nsi.Contains('StrCpy $UpdateView 1')) { Fail "缺少 UpdateView 置位" }
foreach ($fn in @("ui.maybe_skip_welcome", "ui.maybe_skip_components", "ui.maybe_skip_directory", "ui.maybe_skip_finish")) {
    if (-not $nsi.Contains("Function $fn")) { Fail "缺少向导跳过函数 $fn" }
}
# InstFiles 必须不被跳过（更新窗口的进度/日志依赖它）；Finish 前的 PRE 必须是 skip_finish。
$instfilesAt = $nsi.IndexOf("!insertmacro MUI_PAGE_INSTFILES")
if ($instfilesAt -lt 0) { Fail "缺少 InstFiles 页" }
$preDefineLen = "MUI_PAGE_CUSTOMFUNCTION_PRE".Length
$preBeforeInst = $nsi.LastIndexOf("MUI_PAGE_CUSTOMFUNCTION_PRE", $instfilesAt)
if ($preBeforeInst -lt 0) {
    Fail "InstFiles 前未找到 PRE 定义（页序被改动？）"
} else {
    $fnHead = $nsi.Substring($preBeforeInst + $preDefineLen, 60)
    if ($fnHead -match "skip_finish") { Fail "InstFiles 不得被跳过（更新进度窗口依赖它）" }
}
$finishAt = $nsi.IndexOf("!insertmacro MUI_PAGE_FINISH")
if ($finishAt -lt 0) {
    Fail "缺少 Finish 页"
} else {
    $preBeforeFin = $nsi.LastIndexOf("MUI_PAGE_CUSTOMFUNCTION_PRE", $finishAt)
    if ($preBeforeFin -lt 0 -or -not $nsi.Substring($preBeforeFin + $preDefineLen, 60).Contains("skip_finish")) {
        Fail "Finish 页在更新模式下未被跳过"
    }
}

# S6-1：模拟 schtasks 创建失败（返回非 0）——函数必须消费返回码，
# 失败分支必须写日志/交互提示，并设置非 0 安装退出码；成功分支才允许报成功。
$createAt = $nsi.IndexOf("Function CreateDailyTask")
if ($createAt -lt 0) {
    Fail "缺少 CreateDailyTask"
} else {
    $createEnd = $nsi.IndexOf("FunctionEnd", $createAt)
    if ($createEnd -lt 0) {
        Fail "CreateDailyTask 未闭合"
    } else {
        $createBlock = $nsi.Substring($createAt, $createEnd - $createAt)
        if ($createBlock -notmatch 'nsExec::ExecToLog\s+''"\$SYSDIR\\schtasks\.exe" /Create') { Fail "CreateDailyTask 未通过绝对路径 `"$SYSDIR\schtasks.exe`" 调用 /Create" }
        if ($createBlock -notmatch 'Pop\s+\$0') { Fail "CreateDailyTask 未消费 schtasks 返回码" }
        if ($createBlock -notmatch '\$\{If\}\s+\$0\s*==\s*0') { Fail "CreateDailyTask 未区分成功/失败返回码" }
        if ($createBlock -notmatch 'SetErrorLevel\s+9') { Fail "计划任务创建失败未设置非 0 安装退出码" }
        if ($createBlock -notmatch 'IfSilent') { Fail "计划任务创建失败未区分静默安装" }
        if ($createBlock -notmatch 'MB_ICONSTOP') { Fail "交互安装计划任务创建失败缺少明确提示" }
        $successAt = $createBlock.IndexOf('计划任务创建成功')
        $failAt = $createBlock.IndexOf('计划任务创建失败')
        $errorLevelAt = $createBlock.IndexOf('SetErrorLevel 9')
        if ($successAt -lt 0 -or $failAt -lt 0 -or $errorLevelAt -lt 0) {
            Fail "计划任务创建成功/失败分支锚点缺失"
        } elseif (-not ($successAt -lt $errorLevelAt -and $errorLevelAt -lt $failAt)) {
            Fail "计划任务创建成功提示必须只在成功分支，失败分支需先写日志再返回非 0"
        }
    }
}

if (-not $nsi.Contains('process-exists -Name shisui-cli') -or -not $nsi.Contains('/IM ${CLI_EXE} /F')) {
    Fail "setup.nsi 未在安装/卸载前关闭正在运行的 shisui-cli.exe"
}

if ($failed -gt 0) { Write-Output "SETUP_FLOW_SELFTEST_FAILED"; exit 1 }
Write-Output "SETUP_FLOW_SELFTEST_OK"
