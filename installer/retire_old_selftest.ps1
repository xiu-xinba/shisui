# C2.2 无副作用模拟：跨目录升级后旧 Uninstall.exe 退役，旧目录用户文件保留。
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $root "target\test-tmp\c2-retire"
if (Test-Path -LiteralPath $dir) { Remove-Item -LiteralPath $dir -Recurse -Force }
New-Item -ItemType Directory -Force -Path $dir | Out-Null
$failed = 0
function Fail([string]$m) { Write-Output "C2_RETIRE_FAIL: $m"; $script:failed++ }

$old = Join-Path $dir "Old Shisui 1.2.16"
$new = Join-Path $dir "New Shisui 1.2.20"
New-Item -ItemType Directory -Force -Path $old | Out-Null
New-Item -ItemType Directory -Force -Path $new | Out-Null
[IO.File]::WriteAllText((Join-Path $old "Shisui.exe"), "OLD-EXE", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $old "Uninstall.exe"), "OLD-UNINSTALLER", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $old "用户自建.txt"), "KEEP", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $new "Shisui.exe"), "NEW-EXE", (New-Object Text.UTF8Encoding($false)))

# 来源：1.2.16 安装包（若存在）的 SHA256，仅用于说明本轮模拟绑定哪个前代包。
$oldPackage = Join-Path $root "target\release dist 1216\Shisui-Setup-1.2.16.exe"
$oldPackageSha = if (Test-Path -LiteralPath $oldPackage) { (Get-FileHash $oldPackage -Algorithm SHA256).Hash.ToLowerInvariant() } else { "MISSING" }
Write-Output "C2_RETIRE_SOURCE_PACKAGE_SHA256=$oldPackageSha"

# 与 setup.nsi 相同的条件：新 EXE 已落地、旧目录不同、旧 Uninstall.exe 存在。
$retired = Join-Path $old "Uninstall.exe.retired-1.2.20"
if ((Test-Path -LiteralPath (Join-Path $new "Shisui.exe")) -and $old -ne $new -and (Test-Path -LiteralPath (Join-Path $old "Uninstall.exe"))) {
    Rename-Item -LiteralPath (Join-Path $old "Uninstall.exe") -NewName "Uninstall.exe.retired-1.2.20"
}
if (Test-Path -LiteralPath (Join-Path $old "Uninstall.exe")) { Fail "旧卸载入口未退役" }
if (-not (Test-Path -LiteralPath $retired)) { Fail "旧卸载入口未留下退役标记" }
if (-not (Test-Path -LiteralPath (Join-Path $old "Shisui.exe"))) { Fail "旧程序被误删" }
if (-not (Test-Path -LiteralPath (Join-Path $old "用户自建.txt"))) { Fail "旧目录用户文件被误删" }
if (-not (Test-Path -LiteralPath (Join-Path $new "Shisui.exe"))) { Fail "新安装主程序缺失" }

# 退役失败：旧入口是目录（无法按文件重命名），必须保留原状并报告。
$badOld = Join-Path $dir "Bad Old"
New-Item -ItemType Directory -Force -Path $badOld | Out-Null
[IO.File]::WriteAllText((Join-Path $badOld "Uninstall.exe"), "LOCKED", (New-Object Text.UTF8Encoding($false)))
New-Item -ItemType Directory -Force -Path (Join-Path $badOld "Uninstall.exe.retired-1.2.20") | Out-Null
$failedAsExpected = $false
try {
    Rename-Item -LiteralPath (Join-Path $badOld "Uninstall.exe") -NewName "Uninstall.exe.retired-1.2.20"
} catch { $failedAsExpected = $true }
if (-not $failedAsExpected) { Fail "退役失败用例未失败" }
if (-not (Test-Path -LiteralPath (Join-Path $badOld "Uninstall.exe"))) { Fail "退役失败时旧入口被删除" }

$nsi = Get-Content -LiteralPath (Join-Path $PSScriptRoot "setup.nsi") -Raw -Encoding UTF8
foreach ($need in @("PreviousShisuiDir", "Uninstall.exe.retired-", "IfErrors retire_failed retire_ok")) {
    if (-not $nsi.Contains($need)) { Fail "setup.nsi 缺少退役逻辑：$need" }
}
if ($failed -gt 0) { Write-Output "C2_RETIRE_SELFTEST_FAILED"; exit 1 }
Write-Output "C2_RETIRE_SELFTEST_OK"
