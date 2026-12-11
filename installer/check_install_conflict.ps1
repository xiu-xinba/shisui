param(
    [Parameter(Mandatory = $true)][string]$Root,
    [int]$Owned = 0,
    [int]$LegacyOwned = 0,
    [string]$PayloadList = "",
    [string]$PendingVersion = "",
    [switch]$SelfTest,
    [string]$SelfTest1216Hash = "",
    [string]$SelfTest1215Hash = ""
)
$ErrorActionPreference = "Stop"
function Norm([string]$p) { return [IO.Path]::GetFullPath($p).TrimEnd([IO.Path]::DirectorySeparatorChar, [IO.Path]::AltDirectorySeparatorChar) }
function Rel-Key([string]$rel) { return $rel.Replace("/", "\").TrimStart("\").ToLowerInvariant() }
function Get-Sha256([string]$path) {
    $stream = [IO.File]::OpenRead($path)
    try {
        $sha = [System.Security.Cryptography.SHA256]::Create()
        try { $bytes = $sha.ComputeHash($stream) } finally { $sha.Dispose() }
        return ([BitConverter]::ToString($bytes)).Replace('-', '').ToLowerInvariant()
    } finally {
        $stream.Dispose()
    }
}
function Test-Rel([string]$rel) {
    if ([string]::IsNullOrWhiteSpace($rel)) { return $false }
    if ($rel.IndexOf(':') -ge 0 -or $rel.StartsWith("\") -or $rel.StartsWith("/")) { return $false }
    foreach ($part in $rel.Split([char[]]@('\','/'))) {
        if ($part -eq "" -or $part -eq "." -or $part -eq "..") { return $false }
    }
    return $true
}
$root = Norm $Root
if (-not (Test-Path -LiteralPath $root -PathType Container)) { Write-Output "OK"; exit 0 }
$marker = Test-Path -LiteralPath (Join-Path $root ".shisui-owned") -PathType Leaf
$filesManifest = Join-Path $root ".shisui-files"
$dirsManifest = Join-Path $root ".shisui-dirs"
$hasFiles = Test-Path -LiteralPath $filesManifest -PathType Leaf
$hasDirs = Test-Path -LiteralPath $dirsManifest -PathType Leaf
$pending = Join-Path $root ".shisui-pending"
$pendingOk = $false
if ((Test-Path -LiteralPath $pending -PathType Leaf) -and $PendingVersion -ne "") {
    $pendingFields = @{}
    foreach ($line in @(Get-Content -LiteralPath $pending -Encoding UTF8)) {
        $i = $line.IndexOf('=')
        if ($i -gt 0) { $pendingFields[$line.Substring(0, $i)] = $line.Substring($i + 1) }
    }
    if ($pendingFields.ContainsKey("version") -and $pendingFields["version"] -eq $PendingVersion -and
        $pendingFields.ContainsKey("target") -and $pendingFields["target"] -eq $root) { $pendingOk = $true }
}
$expected1216Hash = "3e1f0184bccad1ef45a11da237c91f8282b667b05c63336b548cda91c50d3e31"
$expected1215Hash = "02c433d102f42f312bab6dee6f9e22579320ba9402f50cbdf48936f49ef3b3eb"
if ($SelfTest) {
    if ($SelfTest1216Hash -match '^[0-9a-fA-F]{64}$') { $expected1216Hash = $SelfTest1216Hash.ToLowerInvariant() }
    if ($SelfTest1215Hash -match '^[0-9a-fA-F]{64}$') { $expected1215Hash = $SelfTest1215Hash.ToLowerInvariant() }
}
$trustedLegacy = $false
$legacyListName = ""
$shisuiExe = Join-Path $root "Shisui.exe"
if (Test-Path -LiteralPath $shisuiExe -PathType Leaf) {
    $ver = (Get-Item -LiteralPath $shisuiExe).VersionInfo.FileVersion
    $hash = Get-Sha256 $shisuiExe
    if ($marker -and $ver -eq "1.2.16" -and $hash -eq $expected1216Hash) {
        $trustedLegacy = $true; $legacyListName = "legacy_1216_files.txt"
    } elseif (-not $marker -and $Owned -eq 1 -and $ver -eq "1.2.15" -and $hash -eq $expected1215Hash) {
        # 本机实际安装的 1.2.15 没有 .shisui-owned/清单；以注册路径 + 唯一二进制身份识别。
        $trustedLegacy = $true; $legacyListName = "legacy_1215_files.txt"
    }
}
if ($marker -and (-not $hasFiles -or -not $hasDirs)) {
    if (-not $trustedLegacy -and -not $pendingOk) { Write-Output "CONFLICT=.shisui-files/.shisui-dirs（现代安装清单缺失或损坏，且非可信旧版）"; exit 2 }
}
if ($Owned -eq 0 -and -not $marker -and -not $pendingOk) {
    $first = Get-ChildItem -LiteralPath $root -Force | Select-Object -First 1
    if ($first) { Write-Output "CONFLICT=$($first.Name)"; exit 2 }
    Write-Output "OK"; exit 0
}
$allowed = @{}
foreach ($fixed in @(".shisui-owned", ".shisui-files", ".shisui-dirs", ".shisui-pending")) { $allowed[$fixed] = $true }
$fileTargets = New-Object System.Collections.Generic.List[string]
$dirTargets = New-Object System.Collections.Generic.List[string]
function Add-FileList([string]$manifest) {
    foreach ($line in @(Get-Content -LiteralPath $manifest -Encoding UTF8)) {
        $rel = $line.Trim()
        if ($rel -eq "") { continue }
        if (-not (Test-Rel $rel)) { Write-Output "CONFLICT=清单含非法路径：$rel"; exit 2 }
        $allowed[(Rel-Key $rel)] = $true
        $script:fileTargets.Add($rel)
    }
}
function Add-DirList([string]$manifest) {
    foreach ($line in @(Get-Content -LiteralPath $manifest -Encoding UTF8)) {
        $rel = $line.Trim()
        if ($rel -eq "") { continue }
        if (-not (Test-Rel $rel)) { Write-Output "CONFLICT=目录清单含非法路径：$rel"; exit 2 }
        $script:dirTargets.Add($rel)
    }
}
if ($hasFiles) { Add-FileList $filesManifest }
if ($hasFiles -and $marker) {
    # 现代目录中可能残留 1.2.15/1.2.16 的旧产品文件（旧 OCR 模型、旧许可证副本等）。
    # 只按已核验的旧版清单允许其存在，不删除、不覆盖；用户新增路径仍冲突。
    foreach ($legacyName in @("legacy_1215_files.txt", "legacy_1216_files.txt")) {
        $legacyPath = Join-Path $PSScriptRoot $legacyName
        if (Test-Path -LiteralPath $legacyPath -PathType Leaf) { Add-FileList $legacyPath }
    }
}
if ($hasDirs) { Add-DirList $dirsManifest }
if ($trustedLegacy) {
    $legacyList = Join-Path $PSScriptRoot $legacyListName
    if (-not (Test-Path -LiteralPath $legacyList -PathType Leaf)) { Write-Output "CONFLICT=$legacyListName 缺失，无法确认旧版归属"; exit 2 }
    Add-FileList $legacyList
    foreach ($extra in @("使用说明.txt", "task_setup.log")) { $allowed[$extra.ToLowerInvariant()] = $true }
}
if ($pendingOk) {
    if ($PayloadList -eq "" -or -not (Test-Path -LiteralPath $PayloadList -PathType Leaf)) { Write-Output "CONFLICT=pending 缺少当前载荷清单"; exit 2 }
    Add-FileList $PayloadList
    # pending 记录的前代哈希必须匹配可信旧版，才允许其旧独有文件继续存在。
    $pendingPrev = if ($pendingFields.ContainsKey("previous_exe_sha256")) { $pendingFields["previous_exe_sha256"] } else { "" }
    if ($pendingPrev -eq $expected1216Hash -or $pendingPrev -eq $expected1215Hash) {
        foreach ($legacyName in @("legacy_1215_files.txt", "legacy_1216_files.txt")) {
            $legacyPath = Join-Path $PSScriptRoot $legacyName
            if (Test-Path -LiteralPath $legacyPath -PathType Leaf) { Add-FileList $legacyPath }
        }
    }
}
# 旧品牌权限只授予“无现代标记/收据”的旧品牌目录；现代拾穗即使被传入 LegacyOwned=1 也不得放行同名文件。
$legacyBrand = ($LegacyOwned -eq 1 -and -not $marker -and -not $hasFiles -and -not $hasDirs -and -not $trustedLegacy)
if ($legacyBrand) {
    foreach ($known in @("CangMou.exe", "使用说明.txt", "task_setup.log")) { $allowed[$known.ToLowerInvariant()] = $true }
}
# Uninstall.exe 只在现代收据、可信旧版、pending 或旧品牌场景允许；陈旧注册路径不能凭文件名放行。
if ($hasFiles -or $trustedLegacy -or $pendingOk -or $legacyBrand) { $allowed["uninstall.exe"] = $true }

# 先校验目标类型：空目录占用文件目标、文件占用目录目标都在修改前拒绝。
foreach ($rel in $fileTargets) {
    $full = Join-Path $root $rel
    if (Test-Path -LiteralPath $full -PathType Container) { Write-Output "CONFLICT=文件目标实际是目录：$rel"; exit 2 }
}
foreach ($rel in $dirTargets) {
    $full = Join-Path $root $rel
    if (Test-Path -LiteralPath $full -PathType Leaf) { Write-Output "CONFLICT=目录目标实际是文件：$rel"; exit 2 }
}
$bad = $null
foreach ($f in @(Get-ChildItem -LiteralPath $root -Recurse -File -Force -ErrorAction Stop)) {
    $rel = $f.FullName.Substring($root.Length).TrimStart("\")
    $key = Rel-Key $rel
    if ($allowed.ContainsKey($key)) { continue }
    $bad = $rel; break
}
if ($bad) { Write-Output "CONFLICT=$bad"; exit 2 }
Write-Output "OK"
exit 0
