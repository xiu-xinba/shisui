# H8 自检：/UPDATEVIEW 更新路径只迁移已有任务；任务不存在时不新增。
# 不访问真实计划任务或 APPDATA：使用合成任务 XML 与合成 schtasks 响应。
$ErrorActionPreference = "Stop"
$repoRoot = Split-Path -Parent $PSScriptRoot
$nsiPath = Join-Path $PSScriptRoot "setup.nsi"
$helper = if ($env:SHISUI_HELPER_EXE) { $env:SHISUI_HELPER_EXE } else { Join-Path $repoRoot "src-tauri\target\debug\shisui-setup-helper.exe" }
if (-not (Test-Path -LiteralPath $helper -PathType Leaf)) { throw "未找到原生 helper：$helper；请先构建 shisui-setup-helper" }
$updateRust = Join-Path $repoRoot "src-tauri\src\core\update.rs"
$dir = Join-Path $repoRoot "target\test-tmp\updateview-fixtures"
if (Test-Path -LiteralPath $dir) { Remove-Item -LiteralPath $dir -Recurse -Force }
New-Item -ItemType Directory -Force -Path $dir | Out-Null
try {

$failed = 0
function Fail([string]$message) {
    Write-Output "UPDATEVIEW_SELFTEST_FAIL: $message"
    $script:failed++
}

function Assert([bool]$condition, [string]$message) {
    if (-not $condition) { Fail $message }
}

$nsi = Get-Content -LiteralPath $nsiPath -Raw -Encoding UTF8

# --- SecDaily 分支：/UPDATEVIEW + 任务不存在不得进入 CreateDailyTask ---
$sectionHead = 'Section "每日自动研判（工作日 16:10）" SecDaily'
$sectionStart = $nsi.IndexOf($sectionHead)
if ($sectionStart -lt 0) {
    Fail "缺少 SecDaily section"
    $sectionStart = 0
}
$sectionEnd = $nsi.IndexOf('Section "Uninstall"', $sectionStart)
if ($sectionEnd -lt 0) { Fail "缺少 Uninstall section"; $sectionEnd = $nsi.Length }
$section = $nsi.Substring($sectionStart, $sectionEnd - $sectionStart)

$updateViewAt = $section.IndexOf('${ElseIf} $UpdateView == 1')
$elseAt = if ($updateViewAt -ge 0) { $section.IndexOf('${Else}', $updateViewAt) } else { -1 }
$endifAt = if ($elseAt -ge 0) { $section.IndexOf('${EndIf}', $elseAt) } else { -1 }
Assert ($updateViewAt -ge 0) "SecDaily 缺少 /UPDATEVIEW 分支"
Assert ($elseAt -gt $updateViewAt) "SecDaily 的 /UPDATEVIEW 分支后缺少 Else"
Assert ($endifAt -gt $elseAt) "SecDaily 分支结构不完整"
if ($updateViewAt -ge 0 -and $elseAt -gt $updateViewAt) {
    $updateViewBranch = $section.Substring($updateViewAt, $elseAt - $updateViewAt)
    Assert (-not $updateViewBranch.Contains("Call CreateDailyTask")) "/UPDATEVIEW 任务不存在分支不得创建任务"
    Assert ($updateViewBranch.Contains("保持无任务状态，不新增每日任务")) "/UPDATEVIEW 分支缺少明确的不创建说明"
}
if ($elseAt -ge 0 -and $endifAt -gt $elseAt) {
    $interactiveBranch = $section.Substring($elseAt, $endifAt - $elseAt)
    Assert ($interactiveBranch.Contains("Call CreateDailyTask")) "普通交互安装仍应保留创建任务入口"
}

# 已有任务分支在前，且不直接创建；主安装阶段先迁移。
$taskExistsAt = $section.IndexOf('${If} $TaskExists == 1')
Assert ($taskExistsAt -ge 0 -and $taskExistsAt -lt $updateViewAt) "已有任务分支应先于 /UPDATEVIEW 分支"
$mainBeforeSection = $nsi.Substring(0, $sectionStart)
$migrateAt = $mainBeforeSection.IndexOf("Call MigrateDailyTask")
Assert ($migrateAt -ge 0) "主安装阶段缺少已有任务迁移"
$failAt = if ($migrateAt -ge 0) { $mainBeforeSection.IndexOf('${If} $TaskMigrateFailed == 1', $migrateAt) } else { -1 }
Assert ($failAt -gt $migrateAt) "缺少任务迁移失败分支"
$errorAt = if ($failAt -ge 0) { $mainBeforeSection.IndexOf('SetErrorLevel 4', $failAt) } else { -1 }
$quitAt = if ($errorAt -ge 0) { $mainBeforeSection.IndexOf('Quit', $errorAt) } else { -1 }
Assert ($errorAt -gt $failAt -and $quitAt -gt $errorAt) "迁移失败必须设置非成功退出码并终止"

# --- 合成任务 XML：已有任务只迁移路径/参数，不改变触发器/状态 ---
$utf16 = New-Object Text.UnicodeEncoding($false, $true)
$xmlPath = Join-Path $dir "existing-task.xml"
$xml = @'
<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Triggers><CalendarTrigger><StartBoundary>2026-01-01T16:10:00</StartBoundary><ScheduleByWeek><WeeksInterval>1</WeeksInterval><DaysOfWeek><Monday /></DaysOfWeek></ScheduleByWeek></CalendarTrigger></Triggers>
  <Settings><Enabled>false</Enabled><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy></Settings>
  <Actions Context="Author"><Exec><Command>C:\Old\Shisui.exe</Command><Arguments>--report</Arguments></Exec></Actions>
</Task>
'@
[IO.File]::WriteAllText($xmlPath, $xml, $utf16)
& $helper task-migrate -SelfTest -TargetExe "D:\New Shisui\Shisui.exe" -SampleXml $xmlPath | Out-Null
$code = $LASTEXITCODE
if ($code -ne 0) {
    Fail "已有任务迁移失败（exit $code）"
} else {
    $migratedPath = "$xmlPath.migrated.xml"
    [xml]$doc = Get-Content -LiteralPath $migratedPath -Raw
    if ([string]$doc.Task.Actions.Exec.Command -ne "D:\New Shisui\Shisui.exe") { Fail "迁移未更新程序路径" }
    if ([string]$doc.Task.Settings.Enabled -ne "false") { Fail "迁移不得改变启用状态" }
    if ([string]$doc.Task.Triggers.CalendarTrigger.StartBoundary -ne "2026-01-01T16:10:00") { Fail "迁移不得改变触发器" }
}

# --- 合成 schtasks：任务不存在 => task_migrate 返回 0，NSIS TaskExists=0 ---
$notFoundCmd = Join-Path $dir "schtasks-notfound.cmd"
$nl = [char]13 + [char]10
[IO.File]::WriteAllText(
    $notFoundCmd,
    ("@echo off" + $nl + "echo ERROR: The system cannot find the file specified. 1>&2" + $nl + "exit /b 1" + $nl),
    (New-Object Text.UTF8Encoding($false))
)
& $helper task-migrate -QueryOnly -SchtasksPath $notFoundCmd | Out-Null
$notFoundCode = $LASTEXITCODE
Assert ($notFoundCode -eq 0) "任务不存在应被识别为 0（不迁移、不创建）"

# --- 原生更新助手：应用只启动 helper update-agent，不再生成隐藏 PowerShell ---
$update = Get-Content -LiteralPath $updateRust -Raw -Encoding UTF8
Assert ($update.Contains('shisui-setup-helper.exe')) "应用更新路径缺少原生 helper"
Assert ($update.Contains('.arg("update-agent")')) "应用未启动 update-agent 子命令"
Assert ($update.Contains('.arg("-Sha256")')) "应用未把冻结清单 SHA 传给更新助手"
Assert ($update.Contains('.arg("-Result")')) "应用未把结果路径传给更新助手"
Assert (-not $update.Contains('powershell.exe')) "应用更新路径仍引用 powershell.exe"
Assert ($nsi.Contains('shisui-setup-helper.exe')) "安装器未携带原生 helper"

# --- 原生 helper 的更新代理/版本校验行为由 Rust 单测覆盖（cargo test）：
# 安装器非 0、安装后版本不一致、运行回读版本不一致都必须返回失败并写 failed。
$agentSource = Join-Path $repoRoot "src-tauri\src\bin\shisui-setup-helper\update_agent.rs"
if (-not (Test-Path -LiteralPath $agentSource -PathType Leaf)) {
    Fail "缺少原生更新代理源码：$agentSource"
} else {
    $agent = Get-Content -LiteralPath $agentSource -Raw -Encoding UTF8
    Assert ($agent.Contains('安装器退出码非 0')) "原生代理缺少安装器退出码检查"
    Assert ($agent.Contains('安装后版本为 {installed}，与目标 {target} 不一致')) "原生代理缺少安装后版本一致校验"
    Assert ($agent.Contains('运行版本 {reported} 与目标 {target} 不一致')) "原生代理缺少运行版本回读一致校验"
    Assert ($agent.Contains('write_result(&result, "success"')) "原生代理缺少 success 写入"
    Assert ($agent.Contains('write_result(&result, "failed"')) "原生代理缺少 failed 写入"
}

if ($failed -gt 0) {
    Write-Output "UPDATEVIEW_SELFTEST_FAILED"
    exit 1
}
Write-Output "UPDATEVIEW_SELFTEST_OK"
} finally {
    if (Test-Path -LiteralPath $dir) { Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction SilentlyContinue }
}
