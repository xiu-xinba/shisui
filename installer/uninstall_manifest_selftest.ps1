# C2 无副作用检查：安装清单卸载模拟 + setup.nsi 静态断言。
# 不运行安装器、不写注册表、不创建计划任务；只在 target/test-tmp 下构造合成目录。
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $root "target\test-tmp\c2-uninstall"
if (Test-Path -LiteralPath $dir) { Remove-Item -LiteralPath $dir -Recurse -Force }
New-Item -ItemType Directory -Force -Path $dir | Out-Null
$failed = 0
function Fail([string]$m) { Write-Output "C2_MANIFEST_FAIL: $m"; $script:failed++ }

# 1) 合成“安装目录”：自有文件 + 用户后放入文件 + assets/licenses 外来文件。
$inst = Join-Path $dir "install with spaces"
$owned = @(
    "Shisui.exe",
    "README.txt",
    "THIRD_PARTY_NOTICES.md",
    "daily_report.cmd",
    "assets\ocr\onnxruntime.dll",
    "licenses\ECharts-NOTICE.txt",
    "licenses\crates\serde-1.0.0\LICENSE"
)
$foreign = @(
    "user-notes.txt",
    "assets\ocr\my-model.onnx",
    "licenses\vendor-extra.txt",
    "licenses\crates\serde-1.0.0\NOTICE-extra.txt"
)
foreach ($rel in ($owned + $foreign)) {
    $p = Join-Path $inst $rel
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $p) | Out-Null
    [IO.File]::WriteAllText($p, "x")
}
$dirs = @("assets", "assets\ocr", "licenses", "licenses\crates", "licenses\crates\serde-1.0.0")
[IO.File]::WriteAllLines((Join-Path $inst ".shisui-files"), $owned, (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllLines((Join-Path $inst ".shisui-dirs"), ($dirs | Sort-Object { ($_.Split('\')).Count } -Descending), (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $inst ".shisui-owned"), "test", (New-Object Text.UTF8Encoding($false)))

# 2) 模拟卸载器：只删清单文件；再按深度倒序 RMDir（非递归）。
foreach ($rel in $owned) { Remove-Item -LiteralPath (Join-Path $inst $rel) -Force -ErrorAction SilentlyContinue }
foreach ($rel in ($dirs | Sort-Object { ($_.Split('\')).Count } -Descending)) {
    $p = Join-Path $inst $rel
    if ((Test-Path -LiteralPath $p -PathType Container) -and @(Get-ChildItem -LiteralPath $p -Force).Count -eq 0) {
        Remove-Item -LiteralPath $p -Force
    }
}
Remove-Item -LiteralPath (Join-Path $inst ".shisui-files") -Force -ErrorAction SilentlyContinue
Remove-Item -LiteralPath (Join-Path $inst ".shisui-dirs") -Force -ErrorAction SilentlyContinue
Remove-Item -LiteralPath (Join-Path $inst ".shisui-owned") -Force -ErrorAction SilentlyContinue
foreach ($rel in $owned) { if (Test-Path -LiteralPath (Join-Path $inst $rel)) { Fail "自有文件未删除：$rel" } }
foreach ($rel in $foreign) { if (-not (Test-Path -LiteralPath (Join-Path $inst $rel))) { Fail "外来/用户文件被删除：$rel" } }
if (-not (Test-Path -LiteralPath $inst -PathType Container)) { Fail "安装目录含外来文件时不应被删除" }

# 3) 归属判定：注册表指向新目录时，旧目录卸载不得动共享入口。
function Test-Owned([string]$registryDir, [string]$target, [bool]$marker) {
    if ($registryDir -eq $target) { return $true }
    if ([string]::IsNullOrEmpty($registryDir) -and $marker) { return $true }
    return $false
}
if (Test-Owned "D:\New Dir" "D:\Old Dir" $true) { Fail "旧目录被误判为当前安装" }
if (-not (Test-Owned "D:\Old Dir" "D:\Old Dir" $false)) { Fail "当前安装未被识别" }
if (-not (Test-Owned "" "D:\Old Dir" $true)) { Fail "无注册表但带归属标记的当前安装未被识别" }

# 4) setup.nsi 静态断言：不得整目录递归删除；必须使用清单与归属检查。
$nsi = Get-Content -LiteralPath (Join-Path $PSScriptRoot "setup.nsi") -Raw -Encoding UTF8
foreach ($bad in @('RMDir /r "$INSTDIR"', 'RMDir /r "$INSTDIR\assets"', 'RMDir /r "$INSTDIR\licenses"')) {
    if ($nsi.Contains($bad)) { Fail "仍存在整目录递归删除：$bad" }
}
foreach ($need in @('.shisui-files', 'install-files.txt', 'install-dirs.txt', 'InstallLocation', 'CheckInstallDirConflict', 'TaskExists == 2')) {
    if (-not $nsi.Contains($need)) { Fail "setup.nsi 缺少：$need" }
}

if ($failed -gt 0) { Write-Output "C2_MANIFEST_SELFTEST_FAILED"; exit 1 }
Write-Output "C2_MANIFEST_SELFTEST_OK"
