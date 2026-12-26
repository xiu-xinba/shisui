# C2 无副作用检查：安装清单卸载模拟 + setup.nsi 静态断言。
# 不运行安装器、不写注册表、不创建计划任务；只在 target/test-tmp 下构造合成目录。
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $root "target\test-tmp\c2-uninstall"
if (Test-Path -LiteralPath $dir) { Remove-Item -LiteralPath $dir -Recurse -Force }
New-Item -ItemType Directory -Force -Path $dir | Out-Null
try {
$failed = 0
function Fail([string]$m) { Write-Output "C2_MANIFEST_FAIL: $m"; $script:failed++ }

# 1) 合成“安装目录”：自有文件 + 用户后放入文件 + assets/licenses 外来文件。
$inst = Join-Path $dir "install with spaces"
$owned = @(
    "Shisui.exe",
    "shisui-cli.exe",
    "README.txt",
    "THIRD_PARTY_NOTICES.md",
    "daily_report.cmd",
    "agent\skills\daily-report\SKILL.md",
    "assets\ocr\onnxruntime.dll",
    "licenses\ECharts-NOTICE.txt",
    "licenses\crates\serde-1.0.0\LICENSE"
)
$foreign = @(
    "user-notes.txt",
    "agent\user-custom.md",
    "assets\ocr\my-model.onnx",
    "licenses\vendor-extra.txt",
    "licenses\crates\serde-1.0.0\NOTICE-extra.txt"
)
foreach ($rel in ($owned + $foreign)) {
    $p = Join-Path $inst $rel
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $p) | Out-Null
    [IO.File]::WriteAllText($p, "x")
}
$dirs = @("agent", "agent\skills", "agent\skills\daily-report", "assets", "assets\ocr", "licenses", "licenses\crates", "licenses\crates\serde-1.0.0")
# 清单故意不带末尾换行：最后一项分别是 THIRD_PARTY_NOTICES.md / licenses。
[IO.File]::WriteAllText((Join-Path $inst ".shisui-files"), ($owned -join "`r`n"), (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $inst ".shisui-dirs"), (($dirs | Sort-Object { ($_.Split('\')).Count } -Descending) -join "`r`n"), (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $inst ".shisui-owned"), "test", (New-Object Text.UTF8Encoding($false)))

# 2) 生产卸载助手：读无末尾换行的清单，逐文件删除并只清理空目录。
$helper = if ($env:SHISUI_HELPER_EXE) { $env:SHISUI_HELPER_EXE } else { Join-Path $root "src-tauri\target\debug\shisui-setup-helper.exe" }
if (-not (Test-Path -LiteralPath $helper -PathType Leaf)) { throw "未找到原生 helper：$helper；请先构建 shisui-setup-helper" }
$helperSource = Join-Path $root "src-tauri\src\bin\shisui-setup-helper\install_ops.rs"
try {
    $out = & $helper uninstall-manifest -Root $inst -FilesManifest (Join-Path $inst ".shisui-files") -DirsManifest (Join-Path $inst ".shisui-dirs") -Apply
    if ($LASTEXITCODE -ne 0 -or (($out -join "`n") -notmatch "UNINSTALL_MANIFEST_OK")) { Fail "卸载助手未返回成功标记" }
} catch { Fail ("卸载助手失败：" + $_.Exception.Message) }
Remove-Item -LiteralPath (Join-Path $inst ".shisui-files") -Force -ErrorAction SilentlyContinue
Remove-Item -LiteralPath (Join-Path $inst ".shisui-dirs") -Force -ErrorAction SilentlyContinue
Remove-Item -LiteralPath (Join-Path $inst ".shisui-owned") -Force -ErrorAction SilentlyContinue
foreach ($rel in $owned) { if (Test-Path -LiteralPath (Join-Path $inst $rel)) { Fail "自有文件未删除：$rel" } }
foreach ($rel in $foreign) { if (-not (Test-Path -LiteralPath (Join-Path $inst $rel))) { Fail "外来/用户文件被删除：$rel" } }
if (-not (Test-Path -LiteralPath $inst -PathType Container)) { Fail "安装目录含外来文件时不应被删除" }

# 3) 归属判定：静态断言 setup.nsi Section "Uninstall" 的真实归属控制块。
$nsi = Get-Content -LiteralPath (Join-Path $PSScriptRoot "setup.nsi") -Raw -Encoding UTF8
$uninstStart = $nsi.IndexOf('Section "Uninstall"')
if ($uninstStart -lt 0) {
    Fail 'setup.nsi 缺少 Section "Uninstall"'
} else {
    $uninstBlock = $nsi.Substring($uninstStart)
    foreach ($needOwned in @(
        'StrCpy $OwnedInstall 0',
        'ReadRegStr $0 HKCU "${UNINST_KEY}" "InstallLocation"',
        '${If} $0 == "$INSTDIR"',
        '${ElseIf} $0 == ""',
        '${If} ${FileExists} "$INSTDIR\.shisui-owned"',
        'StrCpy $OwnedInstall 1',
        '${If} $OwnedInstall == 1'
    )) {
        if (-not $uninstBlock.Contains($needOwned)) { Fail "setup.nsi 卸载归属块缺少：$needOwned" }
    }
    $ownedGuardAt = $uninstBlock.IndexOf('${If} $OwnedInstall == 1')
    $delShortcutAt = $uninstBlock.IndexOf('Delete "$DESKTOP\${PRODUCT_NAME}.lnk"')
    $delTaskAt = $uninstBlock.IndexOf('/Delete /F /TN "Shisui Daily Report"')
    $delRegAt = $uninstBlock.IndexOf('DeleteRegKey HKCU "${UNINST_KEY}"')
    if ($ownedGuardAt -lt 0 -or $delShortcutAt -lt $ownedGuardAt -or $delTaskAt -lt $ownedGuardAt -or $delRegAt -lt $ownedGuardAt) {
        Fail "setup.nsi 快捷方式/计划任务/注册表清理未置于 `$OwnedInstall == 1 守卫内"
    }
}

# 4) setup.nsi 静态断言：不得整目录递归删除；必须使用清单与归属检查。
foreach ($bad in @('RMDir /r "$INSTDIR"', 'RMDir /r "$INSTDIR\assets"', 'RMDir /r "$INSTDIR\licenses"')) {
    if ($nsi.Contains($bad)) { Fail "仍存在整目录递归删除：$bad" }
}
foreach ($need in @('.shisui-files', 'install-files.txt', 'install-dirs.txt', 'InstallLocation', 'CheckInstallDirConflict', 'TaskExists == 2')) {
    if (-not $nsi.Contains($need)) { Fail "setup.nsi 缺少：$need" }
}

# 5) 清单越界：..\outside.txt 必须被拒绝且外部文件不被删除。
$badInst = Join-Path $dir "bad-install"
New-Item -ItemType Directory -Force -Path $badInst | Out-Null
$outside = Join-Path $dir "outside.txt"
[IO.File]::WriteAllText($outside, "keep", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $badInst ".shisui-files"), "..\outside.txt", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $badInst ".shisui-dirs"), "", (New-Object Text.UTF8Encoding($false)))
$badOut = & $helper uninstall-manifest -Root $badInst -FilesManifest (Join-Path $badInst ".shisui-files") -DirsManifest (Join-Path $badInst ".shisui-dirs") -Apply 2>&1
if ($LASTEXITCODE -eq 0) { Fail "越界清单未被拒绝" }
if (-not (Test-Path -LiteralPath $outside)) { Fail "越界清单删除了安装根外文件" }

# 5b) 预校验先于删除：第一个文件有效、第二个文件项实际是目录 → 零删除。
$pre = Join-Path $dir "prevalidate-install"
New-Item -ItemType Directory -Force -Path (Join-Path $pre "assets\ocr") | Out-Null
[IO.File]::WriteAllText((Join-Path $pre "Shisui.exe"), "KEEP", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $pre ".shisui-files"), ("Shisui.exe" + "`r`n" + "assets\ocr"), (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $pre ".shisui-dirs"), "", (New-Object Text.UTF8Encoding($false)))
$preOut = & $helper uninstall-manifest -Root $pre -FilesManifest (Join-Path $pre ".shisui-files") -DirsManifest (Join-Path $pre ".shisui-dirs") -Apply 2>&1
if ($LASTEXITCODE -eq 0) { Fail "文件项为目录未被预校验拒绝" }
if (-not (Test-Path -LiteralPath (Join-Path $pre "Shisui.exe"))) { Fail "预校验拒绝前已删除第一个文件" }

# 5c) 文件清单合法、目录清单后部越界 → 零删除。
$pre2 = Join-Path $dir "prevalidate-dirs"
New-Item -ItemType Directory -Force -Path $pre2 | Out-Null
[IO.File]::WriteAllText((Join-Path $pre2 "Shisui.exe"), "KEEP", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $pre2 ".shisui-files"), "Shisui.exe", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $pre2 ".shisui-dirs"), ("assets" + "`r`n" + "..\outside"), (New-Object Text.UTF8Encoding($false)))
$pre2Out = & $helper uninstall-manifest -Root $pre2 -FilesManifest (Join-Path $pre2 ".shisui-files") -DirsManifest (Join-Path $pre2 ".shisui-dirs") -Apply 2>&1
if ($LASTEXITCODE -eq 0) { Fail "目录清单越界未被预校验拒绝" }
if (-not (Test-Path -LiteralPath (Join-Path $pre2 "Shisui.exe"))) { Fail "目录预校验拒绝前已删除文件" }

# 5d) 现代安装目录清单缺失/是目录：首项零删除。
$modernBad = Join-Path $dir "modern-missing-dirs"
New-Item -ItemType Directory -Force -Path $modernBad | Out-Null
[IO.File]::WriteAllText((Join-Path $modernBad "Shisui.exe"), "KEEP", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $modernBad ".shisui-owned"), "owned", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $modernBad ".shisui-files"), "Shisui.exe", (New-Object Text.UTF8Encoding($false)))
$badDirs = Join-Path $modernBad ".shisui-dirs"
New-Item -ItemType Directory -Force -Path $badDirs | Out-Null
$modernOut = & $helper uninstall-manifest -Root $modernBad -FilesManifest (Join-Path $modernBad ".shisui-files") -DirsManifest $badDirs -Apply 2>&1
if ($LASTEXITCODE -eq 0) { Fail "现代目录清单是目录未被拒绝" }
if (-not (Test-Path -LiteralPath (Join-Path $modernBad "Shisui.exe"))) { Fail "现代目录清单坏时删除了首项" }

# 6) setup.nsi 静态断言：冲突名、退役旧入口、助手调用。
foreach ($need in @("shisui-setup-helper.exe", "shisui-cli.exe", "uninstall-manifest", "使用说明.txt", "task_setup.log", "PreviousShisuiDir", "retire-old-uninstaller", "CangMou.exe", ".shisui-files", ".shisui-dirs", "CheckInstallDirConflict")) {
    if (-not $nsi.Contains($need)) { Fail "setup.nsi 缺少：$need" }
}
if (-not (Get-Content -LiteralPath $helperSource -Raw -Encoding UTF8).Contains("is_reparse")) { Fail "卸载助手未检查重解析点" }
if (-not $nsi.Contains("只有 .shisui-dirs")) { Fail "setup.nsi 未拒绝只有目录收据的现代卸载" }
if (-not $nsi.Contains("两份卸载清单均缺失")) { Fail "setup.nsi 未拒绝标记存在但两份收据均缺失的卸载" }
if ($nsi.Contains('Delete "$INSTDIR\使用说明.txt"')) { Fail "升级仍会删除用户同名 使用说明.txt" }
if ($nsi.Contains('Delete "$INSTDIR\task_setup.log"')) { Fail "升级仍会删除用户同名 task_setup.log" }

if ($failed -gt 0) { Write-Output "C2_MANIFEST_SELFTEST_FAILED"; exit 1 }
Write-Output "C2_MANIFEST_SELFTEST_OK"
} finally {
    if (Test-Path -LiteralPath $dir) { Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction SilentlyContinue }
}
