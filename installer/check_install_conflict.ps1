param(
    [Parameter(Mandatory = $true)][string]$Root,
    [int]$Owned = 0,
    [int]$LegacyOwned = 0,
    [string]$PayloadList = "",
    [string]$PendingVersion = ""
)
$ErrorActionPreference = "Stop"
function Norm([string]$p) { return [IO.Path]::GetFullPath($p).TrimEnd([IO.Path]::DirectorySeparatorChar, [IO.Path]::AltDirectorySeparatorChar) }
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
    $pendingText = Get-Content -LiteralPath $pending -Raw -Encoding UTF8
    if ($pendingText -match ("version=" + [regex]::Escape($PendingVersion))) { $pendingOk = $true }
}
$payloadAllowed = @{}
if ($pendingOk -and $PayloadList -ne "" -and (Test-Path -LiteralPath $PayloadList -PathType Leaf)) {
    foreach ($line in @(Get-Content -LiteralPath $PayloadList -Encoding UTF8)) {
        $rel = $line.Trim()
        if ($rel -ne "") { $payloadAllowed[$rel.Replace("/", "\").ToLowerInvariant()] = $true }
    }
}
$expected1216Hash = "3e1f0184bccad1ef45a11da237c91f8282b667b05c63336b548cda91c50d3e31"
$trusted1216 = $false
$shisuiExe = Join-Path $root "Shisui.exe"
if ($marker -and (Test-Path -LiteralPath $shisuiExe -PathType Leaf)) {
    $ver = (Get-Item -LiteralPath $shisuiExe).VersionInfo.FileVersion
    $hash = (Get-FileHash -LiteralPath $shisuiExe -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($ver -eq "1.2.16" -and $hash -eq $expected1216Hash) { $trusted1216 = $true }
}
if ($marker -and (-not $hasFiles -or -not $hasDirs)) {
    if (-not $trusted1216) { Write-Output "CONFLICT=.shisui-files/.shisui-dirs（现代安装清单缺失或损坏，且非可信 1.2.16）"; exit 2 }
}
if ($Owned -eq 0 -and -not $marker -and -not $pendingOk) {
    $first = Get-ChildItem -LiteralPath $root -Force | Select-Object -First 1
    if ($first) { Write-Output "CONFLICT=$($first.Name)"; exit 2 }
    Write-Output "OK"; exit 0
}
$allowed = @{}
foreach ($fixed in @(".shisui-owned", ".shisui-files", ".shisui-dirs", ".shisui-pending", "Uninstall.exe")) { $allowed[$fixed.ToLowerInvariant()] = $true }
foreach ($k in $payloadAllowed.Keys) { $allowed[$k] = $true }
if ($hasFiles) {
    foreach ($line in @(Get-Content -LiteralPath $filesManifest -Encoding UTF8)) {
        $rel = $line.Trim()
        if ($rel -eq "") { continue }
        if ($rel.IndexOf(':') -ge 0 -or $rel.StartsWith("\") -or $rel.StartsWith("/") -or $rel.Split([char[]]@('\','/')) -contains "..") {
            Write-Output "CONFLICT=.shisui-files 含非法路径：$rel"; exit 2
        }
        $allowed[$rel.Replace("/", "\").ToLowerInvariant()] = $true
    }
} elseif ($trusted1216) {
    # 可信 1.2.16：以实际二进制哈希 + 标记 + 该版本归档文件清单授权，不再按目录前缀放行。
    $legacyList = Join-Path $PSScriptRoot "legacy_1216_files.txt"
    if (-not (Test-Path -LiteralPath $legacyList -PathType Leaf)) { Write-Output "CONFLICT=legacy_1216_files.txt 缺失，无法确认 1.2.16 归属"; exit 2 }
    foreach ($line in @(Get-Content -LiteralPath $legacyList -Encoding UTF8)) {
        $rel = $line.Trim()
        if ($rel -ne "") { $allowed[$rel.Replace("/", "\").ToLowerInvariant()] = $true }
    }
    # 1.2.16 安装器可能写出的日志/说明文件；升级不删除，允许其存在。
    foreach ($extra in @("使用说明.txt", "task_setup.log")) { $allowed[$extra.ToLowerInvariant()] = $true }
} elseif ($pendingOk) {
    # 待完成状态：只允许当前版本载荷清单内的路径，未知用户文件仍拒绝。
} elseif ($LegacyOwned -eq 1) {
    # 仅旧品牌原位升级：只允许明确已知的旧品牌顶层文件；assets/licenses 不再整目录放行。
    foreach ($known in @("CangMou.exe", "使用说明.txt", "task_setup.log")) { $allowed[$known.ToLowerInvariant()] = $true }
}
$bad = $null
foreach ($f in @(Get-ChildItem -LiteralPath $root -Recurse -File -Force -ErrorAction Stop)) {
    $rel = $f.FullName.Substring($root.Length).TrimStart("\")
    $key = $rel.Replace("/", "\").ToLowerInvariant()
    if ($allowed.ContainsKey($key)) { continue }
    if ($key.StartsWith(".shisui-backup-")) { $bad = $rel; break }
    $bad = $rel; break
}
if ($bad) { Write-Output "CONFLICT=$bad"; exit 2 }
Write-Output "OK"
exit 0
