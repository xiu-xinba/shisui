# C2.1 生产冲突助手：逐路径归属，不因注册/标记放行整目录。
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $root "target\test-tmp\c2-conflict"
if (Test-Path -LiteralPath $dir) { Remove-Item -LiteralPath $dir -Recurse -Force }
New-Item -ItemType Directory -Force -Path $dir | Out-Null
$failed = 0
function Fail([string]$m) { Write-Output "C2_CONFLICT_FAIL: $m"; $script:failed++ }
$helper = Join-Path $PSScriptRoot "check_install_conflict.ps1"
function Run([string]$r, [int]$owned, [int]$legacy = 0) {
    $out = & powershell -NoProfile -ExecutionPolicy Bypass -File $helper -Root $r -Owned $owned -LegacyOwned $legacy 2>&1
    return @{ Code = $LASTEXITCODE; Out = ($out -join [Environment]::NewLine) }
}
function HashOf([string]$p) { if (Test-Path -LiteralPath $p -PathType Leaf) { return (Get-FileHash $p -Algorithm SHA256).Hash } return "" }
function WriteLines([string]$p, [string[]]$lines) { [IO.File]::WriteAllText($p, ($lines -join [Environment]::NewLine), (New-Object Text.UTF8Encoding($false))) }

$empty = Join-Path $dir "empty"
New-Item -ItemType Directory -Force -Path $empty | Out-Null
$r = Run $empty 0
if ($r.Code -ne 0) { Fail "空目录应允许，实际 $($r.Code)：$($r.Out)" }

$plain = Join-Path $dir "plain-user"
New-Item -ItemType Directory -Force -Path $plain | Out-Null
[IO.File]::WriteAllText((Join-Path $plain "Shisui.exe"), "USER-FILE", (New-Object Text.UTF8Encoding($false)))
$before = HashOf (Join-Path $plain "Shisui.exe")
$r = Run $plain 0
if ($r.Code -ne 2) { Fail "普通用户文件应冲突，实际 $($r.Code)" }
if ((HashOf (Join-Path $plain "Shisui.exe")) -ne $before) { Fail "冲突预检改写了用户文件" }

$stale = Join-Path $dir "stale-registry"
New-Item -ItemType Directory -Force -Path $stale | Out-Null
[IO.File]::WriteAllText((Join-Path $stale "foreign.txt"), "KEEP", (New-Object Text.UTF8Encoding($false)))
$before = HashOf (Join-Path $stale "foreign.txt")
$r = Run $stale 1
if ($r.Code -ne 2) { Fail "陈旧注册路径的外来文件应冲突，实际 $($r.Code)" }
if ((HashOf (Join-Path $stale "foreign.txt")) -ne $before) { Fail "陈旧注册路径冲突改写了外来文件" }

$modern = Join-Path $dir "modern"
New-Item -ItemType Directory -Force -Path (Join-Path $modern "assets") | Out-Null
[IO.File]::WriteAllText((Join-Path $modern "Shisui.exe"), "OLD", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $modern "README.txt"), "OLD", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $modern "assets\a.txt"), "OLD", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $modern ".shisui-owned"), "owned", (New-Object Text.UTF8Encoding($false)))
WriteLines (Join-Path $modern ".shisui-files") @("Shisui.exe", "README.txt", "assets\a.txt")
WriteLines (Join-Path $modern ".shisui-dirs") @("assets")
$r = Run $modern 1
if ($r.Code -ne 0) { Fail "有效现代安装应允许，实际 $($r.Code)：$($r.Out)" }

[IO.File]::WriteAllText((Join-Path $modern "CangMou.exe"), "USER-CANGMOU", (New-Object Text.UTF8Encoding($false)))
$before = HashOf (Join-Path $modern "CangMou.exe")
$r = Run $modern 1
if ($r.Code -ne 2) { Fail "现代目录中的 CangMou.exe 应冲突，实际 $($r.Code)" }
if ((HashOf (Join-Path $modern "CangMou.exe")) -ne $before) { Fail "CangMou.exe 冲突时被改写" }
Remove-Item -LiteralPath (Join-Path $modern "CangMou.exe") -Force

$single = Join-Path $dir "single-marker"
New-Item -ItemType Directory -Force -Path $single | Out-Null
[IO.File]::WriteAllText((Join-Path $single ".shisui-owned"), "owned", (New-Object Text.UTF8Encoding($false)))
$r = Run $single 1
if ($r.Code -ne 2) { Fail "只有单一标记应拒绝，实际 $($r.Code)" }

$broken = Join-Path $dir "broken-manifest"
New-Item -ItemType Directory -Force -Path $broken | Out-Null
[IO.File]::WriteAllText((Join-Path $broken "Shisui.exe"), "KEEP", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $broken ".shisui-owned"), "owned", (New-Object Text.UTF8Encoding($false)))
WriteLines (Join-Path $broken ".shisui-files") @("Shisui.exe", "..\outside")
$r = Run $broken 1
if ($r.Code -ne 2) { Fail "损坏清单应拒绝，实际 $($r.Code)" }
if (-not (Test-Path -LiteralPath (Join-Path $broken "Shisui.exe"))) { Fail "损坏清单预检删除了文件" }

$old = Join-Path $dir "old-inplace"
New-Item -ItemType Directory -Force -Path $old | Out-Null
foreach ($n in @("Shisui.exe", "CangMou.exe", "README.txt")) { [IO.File]::WriteAllText((Join-Path $old $n), "OLD", (New-Object Text.UTF8Encoding($false))) }
$r = Run $old 1 1
if ($r.Code -ne 0) { Fail "真旧版原位升级应允许，实际 $($r.Code)：$($r.Out)" }

$nsi = Get-Content -LiteralPath (Join-Path $PSScriptRoot "setup.nsi") -Raw -Encoding UTF8
if (-not $nsi.Contains("check_install_conflict.ps1")) { Fail "setup.nsi 未调用生产冲突助手" }
$fn = $nsi.Substring($nsi.IndexOf("Function CheckInstallDirConflict"))
$fn = $fn.Substring(0, $fn.IndexOf("FunctionEnd"))
if ($fn.Contains("Goto conflict_done")) { Fail "CheckInstallDirConflict 仍凭归属直接跳过整目录" }
if ($failed -gt 0) { Write-Output "C2_CONFLICT_SELFTEST_FAILED"; exit 1 }
Write-Output "C2_CONFLICT_SELFTEST_OK"
