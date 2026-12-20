# C2.2 无副作用模拟：经生产退役助手完成“发现前代 → 跨目录判断 → 退役/失败”。
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $root "target\test-tmp\c2-retire"
if (Test-Path -LiteralPath $dir) { Remove-Item -LiteralPath $dir -Recurse -Force }
New-Item -ItemType Directory -Force -Path $dir | Out-Null
try {
$failed = 0
function Fail([string]$m) { Write-Output "C2_RETIRE_FAIL: $m"; $script:failed++ }
$helper = if ($env:SHISUI_HELPER_EXE) { $env:SHISUI_HELPER_EXE } else { Join-Path $root "src-tauri\target\debug\shisui-setup-helper.exe" }
if (-not (Test-Path -LiteralPath $helper -PathType Leaf)) { throw "未找到原生 helper：$helper；请先构建 shisui-setup-helper" }
$helperSource = Join-Path $root "src-tauri\src\bin\shisui-setup-helper\install_ops.rs"

$testVer = "1.4.0.10"
$old = Join-Path $dir "Old Shisui 1.2.16"
$new = Join-Path $dir "New Shisui $testVer"
New-Item -ItemType Directory -Force -Path $old | Out-Null
New-Item -ItemType Directory -Force -Path $new | Out-Null
[IO.File]::WriteAllText((Join-Path $old "Shisui.exe"), "OLD-EXE", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $old "Uninstall.exe"), "OLD-UNINSTALLER", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $old "用户自建.txt"), "KEEP", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $new "Shisui.exe"), "NEW-EXE", (New-Object Text.UTF8Encoding($false)))

# 缺省不得回退到旧硬编码版本：未传 -Version 时必须明确拒绝。
& $helper retire-old-uninstaller -NewDir $new -RegistryInstallDir $old -Apply | Out-Null
if ($LASTEXITCODE -ne 12) { Fail "未传 -Version 时应 exit 12，实际 $LASTEXITCODE" }

# 生产助手：从 RegistryInstallDir 发现前代，跨目录时退役。
& $helper retire-old-uninstaller -NewDir $new -RegistryInstallDir $old -Version $testVer -Apply | Out-Null
$retireExit = $LASTEXITCODE
if ($retireExit -ne 0) { Fail "生产助手退役 exit=$retireExit" }
if (Test-Path -LiteralPath (Join-Path $old "Uninstall.exe")) { Fail "旧卸载入口未退役" }
if (-not (Test-Path -LiteralPath (Join-Path $old "Uninstall.exe.retired-$testVer"))) { Fail "旧卸载入口未留下退役标记" }
if (-not (Test-Path -LiteralPath (Join-Path $old "Shisui.exe"))) { Fail "旧程序被误删" }
if (-not (Test-Path -LiteralPath (Join-Path $old "用户自建.txt"))) { Fail "旧目录用户文件被误删" }
if (-not (Test-Path -LiteralPath (Join-Path $new "Shisui.exe"))) { Fail "新安装主程序缺失" }

# 任务迁移失败时可通过 -Undo 恢复旧卸载入口。
& $helper retire-old-uninstaller -NewDir $new -PreviousDir $old -Version $testVer -Undo | Out-Null
if ($LASTEXITCODE -ne 0) { Fail "退役撤销应 exit 0，实际 $LASTEXITCODE" }
if (-not (Test-Path -LiteralPath (Join-Path $old "Uninstall.exe"))) { Fail "撤销后旧卸载入口未恢复" }

# 未发现前代：PreviousDir 只初始化未赋值时必须明确失败（不能静默通过）。
$empty = Join-Path $dir "empty-new"
New-Item -ItemType Directory -Force -Path $empty | Out-Null
[IO.File]::WriteAllText((Join-Path $empty "Shisui.exe"), "NEW", (New-Object Text.UTF8Encoding($false)))
& $helper retire-old-uninstaller -NewDir $empty -PreviousDir "" -Version $testVer -Apply | Out-Null
if ($LASTEXITCODE -ne 10) { Fail "未发现前代时应 exit 10，实际 $LASTEXITCODE" }

# 同一目录不同路径写法：不退役，exit 11。
$same = Join-Path $dir "same-dir"
New-Item -ItemType Directory -Force -Path $same | Out-Null
[IO.File]::WriteAllText((Join-Path $same "Shisui.exe"), "SAME", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $same "Uninstall.exe"), "SAME-UNINST", (New-Object Text.UTF8Encoding($false)))
& $helper retire-old-uninstaller -NewDir ($same + "\sub\..") -PreviousDir $same -Version $testVer -Apply | Out-Null
if ($LASTEXITCODE -ne 11) { Fail "同一目录应 exit 11，实际 $LASTEXITCODE" }
if (-not (Test-Path -LiteralPath (Join-Path $same "Uninstall.exe"))) { Fail "同一目录不应重命名旧入口" }

# 退役失败：目标名被目录占用，必须 exit 2 且保留旧入口。
$badOld = Join-Path $dir "Bad Old"
$badNew = Join-Path $dir "Bad New"
New-Item -ItemType Directory -Force -Path $badOld | Out-Null
New-Item -ItemType Directory -Force -Path $badNew | Out-Null
[IO.File]::WriteAllText((Join-Path $badNew "Shisui.exe"), "NEW", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $badOld "Uninstall.exe"), "LOCKED", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $badOld "Uninstall.exe.retired-$testVer"), "OCCUPIED", (New-Object Text.UTF8Encoding($false)))
$stateFile = Join-Path $badOld "old-state.json"
[IO.File]::WriteAllText($stateFile, '{"InstallLocation":"old"}', (New-Object Text.UTF8Encoding($false)))
$stateBefore = (Get-FileHash $stateFile -Algorithm SHA256).Hash
$userBefore = (Get-FileHash (Join-Path $badOld "Uninstall.exe") -Algorithm SHA256).Hash
& $helper retire-old-uninstaller -NewDir $badNew -PreviousDir $badOld -Version $testVer -Apply | Out-Null
if ($LASTEXITCODE -ne 2) { Fail "退役失败应 exit 2，实际 $LASTEXITCODE" }
if (-not (Test-Path -LiteralPath (Join-Path $badOld "Uninstall.exe"))) { Fail "退役失败时旧入口被删除" }
if ((Get-FileHash $stateFile -Algorithm SHA256).Hash -ne $stateBefore) { Fail "退役失败时共享状态被改写" }
if ((Get-FileHash (Join-Path $badOld "Uninstall.exe") -Algorithm SHA256).Hash -ne $userBefore) { Fail "退役失败时旧入口内容被改写" }

$nsi = Get-Content -LiteralPath (Join-Path $PSScriptRoot "setup.nsi") -Raw -Encoding UTF8
foreach ($need in @("PreviousShisuiDir", "retire-old-uninstaller", 'StrCpy $PreviousShisuiDir $0')) {
    if (-not $nsi.Contains($need)) { Fail "setup.nsi 缺少生产接线：$need" }
}
$retireAt = $nsi.IndexOf("retire-old-uninstaller")
$taskAt = $nsi.IndexOf("Call MigrateDailyTask")
$shortcutAt = $nsi.IndexOf('CreateShortCut "$SMPROGRAMS\${PRODUCT_NAME}')
$registryAt = $nsi.IndexOf('WriteRegStr HKCU "${UNINST_KEY}" "DisplayName"')
if ($retireAt -lt 0 -or $shortcutAt -lt 0 -or $retireAt -gt $shortcutAt) { Fail "退役未发生在写快捷方式之前" }
if ($retireAt -lt 0 -or $registryAt -lt 0 -or $retireAt -gt $registryAt) { Fail "退役未发生在写注册项之前" }
if ($taskAt -lt 0 -or $retireAt -gt $taskAt -or $taskAt -gt $shortcutAt) { Fail "任务迁移未发生在退役之后、快捷方式之前" }
if (-not $nsi.Contains("SetErrorLevel 2")) { Fail "退役失败未设置非成功退出码" }
if (-not $nsi.Contains("-Undo")) { Fail "任务失败未接入退役回滚" }
if (-not $nsi.Contains("Function StripTrailingSlash")) { Fail "setup.nsi 缺少 StripTrailingSlash 目录尾斜杠剥离助手" }
if (-not $nsi.Contains('Uninstall.exe.retired-${PRODUCT_VERSION_FULL}')) { Fail "setup.nsi 退役备份路径未使用 PRODUCT_VERSION_FULL" }
$helperText = Get-Content -LiteralPath $helperSource -Raw -Encoding UTF8
if ($helperText.Contains("1.2.23")) { Fail "原生 retire 助手仍包含陈旧默认版本 1.2.23" }
if (([regex]::Matches($helperText, 'opts\.flag\("undo"\)')).Count -ne 1) { Fail "原生 retire 助手的 undo 分支存在重复或缺失" }
if ($failed -gt 0) { Write-Output "C2_RETIRE_SELFTEST_FAILED"; exit 1 }
Write-Output "C2_RETIRE_SELFTEST_OK"
} finally {
    if (Test-Path -LiteralPath $dir) { Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction SilentlyContinue }
}
