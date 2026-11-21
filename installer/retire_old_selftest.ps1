# C2.2 无副作用模拟：经生产退役助手完成“发现前代 → 跨目录判断 → 退役/失败”。
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $root "target\test-tmp\c2-retire"
if (Test-Path -LiteralPath $dir) { Remove-Item -LiteralPath $dir -Recurse -Force }
New-Item -ItemType Directory -Force -Path $dir | Out-Null
$failed = 0
function Fail([string]$m) { Write-Output "C2_RETIRE_FAIL: $m"; $script:failed++ }
$helper = Join-Path $PSScriptRoot "retire_old_uninstaller.ps1"

$old = Join-Path $dir "Old Shisui 1.2.16"
$new = Join-Path $dir "New Shisui 1.2.23"
New-Item -ItemType Directory -Force -Path $old | Out-Null
New-Item -ItemType Directory -Force -Path $new | Out-Null
[IO.File]::WriteAllText((Join-Path $old "Shisui.exe"), "OLD-EXE", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $old "Uninstall.exe"), "OLD-UNINSTALLER", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $old "用户自建.txt"), "KEEP", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $new "Shisui.exe"), "NEW-EXE", (New-Object Text.UTF8Encoding($false)))

$oldPackage = "C:\Users\31948\AppData\Local\Temp\shisui-dist-1216\Shisui-Setup-1.2.16.exe"
$expectedOldSha = "004d9b8ed5d34a425b04436ee76373d6659aa9242887adf96bee05e5bcd7493f"
$oldPackageSha = if (Test-Path -LiteralPath $oldPackage) { (Get-FileHash $oldPackage -Algorithm SHA256).Hash.ToLowerInvariant() } else { "MISSING" }
Write-Output "C2_RETIRE_SOURCE_PACKAGE_SHA256=$oldPackageSha"
if ($oldPackageSha -ne "MISSING" -and $oldPackageSha -ne $expectedOldSha) { Fail "旧包哈希与审查记录不一致：$oldPackageSha" }

# 生产助手：从 RegistryInstallDir 发现前代，跨目录时退役。
& $helper -NewDir $new -RegistryInstallDir $old -Apply | Out-Null
$retireExit = $LASTEXITCODE
if ($retireExit -ne 0) { Fail "生产助手退役 exit=$retireExit" }
if (Test-Path -LiteralPath (Join-Path $old "Uninstall.exe")) { Fail "旧卸载入口未退役" }
if (-not (Test-Path -LiteralPath (Join-Path $old "Uninstall.exe.retired-1.2.23"))) { Fail "旧卸载入口未留下退役标记" }
if (-not (Test-Path -LiteralPath (Join-Path $old "Shisui.exe"))) { Fail "旧程序被误删" }
if (-not (Test-Path -LiteralPath (Join-Path $old "用户自建.txt"))) { Fail "旧目录用户文件被误删" }
if (-not (Test-Path -LiteralPath (Join-Path $new "Shisui.exe"))) { Fail "新安装主程序缺失" }

# 任务迁移失败时可通过 -Undo 恢复旧卸载入口。
& $helper -NewDir $new -PreviousDir $old -Version "1.2.23" -Undo | Out-Null
if ($LASTEXITCODE -ne 0) { Fail "退役撤销应 exit 0，实际 $LASTEXITCODE" }
if (-not (Test-Path -LiteralPath (Join-Path $old "Uninstall.exe"))) { Fail "撤销后旧卸载入口未恢复" }

# 未发现前代：PreviousDir 只初始化未赋值时必须明确失败（不能静默通过）。
$empty = Join-Path $dir "empty-new"
New-Item -ItemType Directory -Force -Path $empty | Out-Null
[IO.File]::WriteAllText((Join-Path $empty "Shisui.exe"), "NEW", (New-Object Text.UTF8Encoding($false)))
& $helper -NewDir $empty -PreviousDir "" -Apply | Out-Null
if ($LASTEXITCODE -ne 10) { Fail "未发现前代时应 exit 10，实际 $LASTEXITCODE" }

# 同一目录不同路径写法：不退役，exit 11。
$same = Join-Path $dir "same-dir"
New-Item -ItemType Directory -Force -Path $same | Out-Null
[IO.File]::WriteAllText((Join-Path $same "Shisui.exe"), "SAME", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $same "Uninstall.exe"), "SAME-UNINST", (New-Object Text.UTF8Encoding($false)))
& $helper -NewDir ($same + "\") -PreviousDir $same -Apply | Out-Null
if ($LASTEXITCODE -ne 11) { Fail "同一目录应 exit 11，实际 $LASTEXITCODE" }
if (-not (Test-Path -LiteralPath (Join-Path $same "Uninstall.exe"))) { Fail "同一目录不应重命名旧入口" }

# 退役失败：目标名被目录占用，必须 exit 2 且保留旧入口。
$badOld = Join-Path $dir "Bad Old"
$badNew = Join-Path $dir "Bad New"
New-Item -ItemType Directory -Force -Path $badOld | Out-Null
New-Item -ItemType Directory -Force -Path $badNew | Out-Null
[IO.File]::WriteAllText((Join-Path $badNew "Shisui.exe"), "NEW", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $badOld "Uninstall.exe"), "LOCKED", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $badOld "Uninstall.exe.retired-1.2.23"), "OCCUPIED", (New-Object Text.UTF8Encoding($false)))
$stateFile = Join-Path $badOld "old-state.json"
[IO.File]::WriteAllText($stateFile, '{"InstallLocation":"old"}', (New-Object Text.UTF8Encoding($false)))
$stateBefore = (Get-FileHash $stateFile -Algorithm SHA256).Hash
$userBefore = (Get-FileHash (Join-Path $badOld "Uninstall.exe") -Algorithm SHA256).Hash
& $helper -NewDir $badNew -PreviousDir $badOld -Apply | Out-Null
if ($LASTEXITCODE -ne 2) { Fail "退役失败应 exit 2，实际 $LASTEXITCODE" }
if (-not (Test-Path -LiteralPath (Join-Path $badOld "Uninstall.exe"))) { Fail "退役失败时旧入口被删除" }
if ((Get-FileHash $stateFile -Algorithm SHA256).Hash -ne $stateBefore) { Fail "退役失败时共享状态被改写" }
if ((Get-FileHash (Join-Path $badOld "Uninstall.exe") -Algorithm SHA256).Hash -ne $userBefore) { Fail "退役失败时旧入口内容被改写" }

$nsi = Get-Content -LiteralPath (Join-Path $PSScriptRoot "setup.nsi") -Raw -Encoding UTF8
foreach ($need in @("PreviousShisuiDir", "retire_old_uninstaller.ps1", 'StrCpy $PreviousShisuiDir $0')) {
    if (-not $nsi.Contains($need)) { Fail "setup.nsi 缺少生产接线：$need" }
}
$retireAt = $nsi.IndexOf("retire_old_uninstaller.ps1")
$taskAt = $nsi.IndexOf("Call MigrateDailyTask")
$shortcutAt = $nsi.IndexOf('CreateShortCut "$SMPROGRAMS\${PRODUCT_NAME}')
$registryAt = $nsi.IndexOf('WriteRegStr HKCU "${UNINST_KEY}" "DisplayName"')
if ($retireAt -lt 0 -or $shortcutAt -lt 0 -or $retireAt -gt $shortcutAt) { Fail "退役未发生在写快捷方式之前" }
if ($retireAt -lt 0 -or $registryAt -lt 0 -or $retireAt -gt $registryAt) { Fail "退役未发生在写注册项之前" }
if ($taskAt -lt 0 -or $retireAt -gt $taskAt -or $taskAt -gt $shortcutAt) { Fail "任务迁移未发生在退役之后、快捷方式之前" }
if (-not $nsi.Contains("SetErrorLevel 2")) { Fail "退役失败未设置非成功退出码" }
if (-not $nsi.Contains("-Undo")) { Fail "任务失败未接入退役回滚" }
if ($failed -gt 0) { Write-Output "C2_RETIRE_SELFTEST_FAILED"; exit 1 }
Write-Output "C2_RETIRE_SELFTEST_OK"
