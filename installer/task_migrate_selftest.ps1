# C2 自检：不访问真实计划任务，只用合成 XML 验证原生 helper 的任务迁移语义。
# 覆盖：无引号路径、带引号路径、含空格路径、缺 <Arguments>、原路径已正确、
# 非本程序任务、查询分类（未找到 / 查询失败）。
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$helper = if ($env:SHISUI_HELPER_EXE) { $env:SHISUI_HELPER_EXE } else { Join-Path $root "src-tauri\target\debug\shisui-setup-helper.exe" }
if (-not (Test-Path -LiteralPath $helper -PathType Leaf)) { throw "未找到原生 helper：$helper；请先构建 shisui-setup-helper" }
$dir = Join-Path $root "target\test-tmp\c2-fixtures"
if (Test-Path -LiteralPath $dir) { Remove-Item -LiteralPath $dir -Recurse -Force }
New-Item -ItemType Directory -Force -Path $dir | Out-Null
try {
$failed = 0
$utf16 = New-Object Text.UnicodeEncoding($false, $true)

function New-TaskXml([string]$command, [string]$arguments, [string]$enabled, [string]$start) {
    $argsXml = if ($null -eq $arguments) { "" } else { "<Arguments>$arguments</Arguments>" }
    return @"
<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Triggers><CalendarTrigger><StartBoundary>$start</StartBoundary><ScheduleByWeek><WeeksInterval>1</WeeksInterval><DaysOfWeek><Monday /></DaysOfWeek></ScheduleByWeek></CalendarTrigger></Triggers>
  <Settings><Enabled>$enabled</Enabled><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy></Settings>
  <Actions Context="Author"><Exec><Command>$command</Command>$argsXml</Exec></Actions>
</Task>
"@
}

function Invoke-Case([string]$name, [string]$xml, [string]$target, [int]$expectedExit, [scriptblock]$assert) {
    $path = Join-Path $dir "$name.xml"
    [IO.File]::WriteAllText($path, $xml, $utf16)
    & $helper task-migrate -SelfTest -TargetExe $target -SampleXml $path | Out-Null
    $code = $LASTEXITCODE
    if ($code -ne $expectedExit) {
        Write-Output "C2_SELFTEST_FAIL: $name exit=$code expected=$expectedExit"
        $script:failed++
        return
    }
    $out = "$path.migrated.xml"
    if (-not (Test-Path -LiteralPath $out)) {
        Write-Output "C2_SELFTEST_FAIL: $name 未生成迁移输出"
        $script:failed++
        return
    }
    [xml]$doc = Get-Content -LiteralPath $out -Raw
    & $assert $doc
}

Invoke-Case "old-unquoted" (New-TaskXml "C:\Old\Shisui.exe" "--report" "false" "2026-01-01T16:10:00") "D:\New Shisui Dir\Shisui.exe" 0 {
    param($doc)
    if ([string]$doc.Task.Actions.Exec.Command -ne "D:\New Shisui Dir\Shisui.exe") { throw "command" }
    if ([string]$doc.Task.Actions.Exec.Arguments -ne "--report") { throw "arguments" }
    if ([string]$doc.Task.Settings.Enabled -ne "false") { throw "enabled" }
    if ([string]$doc.Task.Triggers.CalendarTrigger.StartBoundary -ne "2026-01-01T16:10:00") { throw "trigger" }
}
Invoke-Case "quoted-missing-args" (New-TaskXml '"C:\Old Path With Spaces\Shisui.exe"' $null "true" "2026-02-02T16:10:00") "D:\New Shisui Dir\Shisui.exe" 0 {
    param($doc)
    if ([string]$doc.Task.Actions.Exec.Command -ne "D:\New Shisui Dir\Shisui.exe") { throw "command" }
    if ([string]$doc.Task.Actions.Exec.Arguments -ne "--report") { throw "arguments" }
    if ([string]$doc.Task.Settings.Enabled -ne "true") { throw "enabled" }
}
Invoke-Case "already-correct" (New-TaskXml "D:\New Shisui Dir\Shisui.exe" "--report" "true" "2026-03-03T16:10:00") "D:\New Shisui Dir\Shisui.exe" 6 {
    param($doc)
    if ([string]$doc.Task.Actions.Exec.Command -ne "D:\New Shisui Dir\Shisui.exe") { throw "command" }
}
Invoke-Case "not-our-task" (New-TaskXml "C:\Windows\notepad.exe" "" "true" "2026-04-04T16:10:00") "D:\New Shisui Dir\Shisui.exe" 6 {
    param($doc)
    if ([string]$doc.Task.Actions.Exec.Command -ne "C:\Windows\notepad.exe") { throw "command changed" }
}

& $helper task-migrate -SelfTestQuery | Out-Null
if ($LASTEXITCODE -ne 0) {
    Write-Output "C2_SELFTEST_FAIL: query classify exit=$LASTEXITCODE"
    $failed++
}

# 生产 -QueryOnly 入口：替代 schtasks 的合成响应，覆盖不存在/启用/禁用/权限/未知。
$nl = [char]13 + [char]10
$fake = @{
    "q-notfound" = @{ Body = "echo ERROR: The system cannot find the file specified. 1>&2" + $nl + "exit /b 1"; Expect = 0 }
    "q-enabled" = @{ Body = "echo ^<Task^>^<Settings^>^<Enabled^>true^</Enabled^>^</Settings^>^</Task^>" + $nl + "exit /b 0"; Expect = 3 }
    "q-disabled" = @{ Body = "echo ^<Task^>^<Settings^>^<Enabled^>false^</Enabled^>^</Settings^>^</Task^>" + $nl + "exit /b 0"; Expect = 3 }
    "q-denied" = @{ Body = "echo ERROR: Access is denied. 1>&2" + $nl + "exit /b 1"; Expect = 4 }
    "q-unknown" = @{ Body = "echo ERROR: Some unknown failure. 1>&2" + $nl + "exit /b 5"; Expect = 4 }
}
foreach ($key in $fake.Keys) {
    $cmd = Join-Path $dir "$key.cmd"
    [IO.File]::WriteAllText($cmd, ("@echo off" + $nl + $fake[$key].Body + $nl), (New-Object Text.UTF8Encoding($false)))
    & $helper task-migrate -QueryOnly -SchtasksPath $cmd | Out-Null
    $code = $LASTEXITCODE
    if ($code -ne [int]$fake[$key].Expect) {
        Write-Output "C2_SELFTEST_FAIL: $key exit=$code expected=$($fake[$key].Expect)"
        $failed++
    }
}
$nsi = Get-Content -LiteralPath (Join-Path $PSScriptRoot "setup.nsi") -Raw -Encoding UTF8
foreach ($need in @('TaskExists == 1', 'TaskExists == 2', '保留现有任务，不创建、不覆盖', 'shisui-setup-helper.exe" task-migrate -QueryOnly', 'shisui-setup-helper.exe" task-migrate -TargetExe')) {
    if (-not $nsi.Contains($need)) { Write-Output "C2_SELFTEST_FAIL: setup.nsi 缺少 $need"; $failed++ }
}

if ($failed -gt 0) {
    Write-Output "C2_SELFTEST_FAILED"
    exit 1
}
Write-Output "C2_SELFTEST_OK"
} finally {
    if (Test-Path -LiteralPath $dir) { Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction SilentlyContinue }
}
