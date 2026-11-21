param(
    [Parameter(Mandatory = $true)][string]$Root,
    [Parameter(Mandatory = $true)][string]$FilesManifest,
    [string]$DirsManifest = "",
    [switch]$Apply
)
$ErrorActionPreference = "Stop"
$rootFull = [IO.Path]::GetFullPath($Root).TrimEnd([IO.Path]::DirectorySeparatorChar, [IO.Path]::AltDirectorySeparatorChar)
if (-not (Test-Path -LiteralPath $rootFull -PathType Container)) { throw "安装根不存在：$rootFull" }

function Test-ReparseComponent([string]$Path) {
    $current = $rootFull
    $rootItem = Get-Item -LiteralPath $current -Force
    if ($rootItem.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "安装根是重解析点，拒绝：$current" }
    $rel = $Path.Substring($rootFull.Length).TrimStart([IO.Path]::DirectorySeparatorChar, [IO.Path]::AltDirectorySeparatorChar)
    foreach ($part in $rel.Split([IO.Path]::DirectorySeparatorChar, [IO.Path]::AltDirectorySeparatorChar)) {
        if ($part -eq "") { continue }
        $current = Join-Path $current $part
        if (Test-Path -LiteralPath $current) {
            $item = Get-Item -LiteralPath $current -Force
            if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "清单路径包含重解析点，拒绝：$current" }
        }
    }
}

function Resolve-ManifestPath([string]$Rel) {
    if ([string]::IsNullOrWhiteSpace($Rel)) { throw "清单包含空路径" }
    if ($Rel.IndexOfAny([char[]]@('*', '?')) -ge 0) { throw "清单路径含通配符，拒绝：$Rel" }
    if ($Rel.IndexOf(':') -ge 0) { throw "清单路径含冒号/绝对盘符，拒绝：$Rel" }
    if ($Rel.StartsWith([IO.Path]::DirectorySeparatorChar) -or $Rel.StartsWith([IO.Path]::AltDirectorySeparatorChar)) { throw "清单路径是绝对路径，拒绝：$Rel" }
    $parts = $Rel.Split([IO.Path]::DirectorySeparatorChar, [IO.Path]::AltDirectorySeparatorChar)
    foreach ($part in $parts) {
        if ($part -eq "" -or $part -eq "." -or $part -eq "..") { throw "清单路径含空/./.. 组件，拒绝：$Rel" }
    }
    $full = [IO.Path]::GetFullPath((Join-Path $rootFull $Rel))
    $prefix = $rootFull + [IO.Path]::DirectorySeparatorChar
    if (-not $full.StartsWith($prefix, [System.StringComparison]::OrdinalIgnoreCase)) { throw "清单路径越界，拒绝：$Rel" }
    Test-ReparseComponent $full
    return $full
}

# 第一阶段：读取并校验两份清单的所有目标，不删除任何东西。
$fileTargets = @()
$dirTargets = @()
$seen = @{}
foreach ($rel in @(Get-Content -LiteralPath $FilesManifest -Encoding UTF8 | Where-Object { $_ -ne "" })) {
    $full = Resolve-ManifestPath $rel
    if ($seen.ContainsKey($full.ToLowerInvariant())) { throw "清单重复路径，拒绝：$Rel" }
    $seen[$full.ToLowerInvariant()] = $true
    if (Test-Path -LiteralPath $full -PathType Container) { throw "文件清单项实际是目录，拒绝且不删除任何内容：$Rel" }
    $fileTargets += [pscustomobject]@{ Rel = $rel; Full = $full }
}
if ($DirsManifest -ne "") {
    if (-not (Test-Path -LiteralPath $DirsManifest -PathType Leaf)) { throw "目录清单缺失或不是普通文件，拒绝删除：$DirsManifest" }
    foreach ($rel in @(Get-Content -LiteralPath $DirsManifest -Encoding UTF8 | Where-Object { $_ -ne "" })) {
        $full = Resolve-ManifestPath $rel
        if ($seen.ContainsKey($full.ToLowerInvariant())) { throw "清单重复路径，拒绝：$Rel" }
        $seen[$full.ToLowerInvariant()] = $true
        if (Test-Path -LiteralPath $full -PathType Leaf) { throw "目录清单项实际是文件，拒绝且不删除任何内容：$Rel" }
        $dirTargets += [pscustomobject]@{ Rel = $rel; Full = $full }
    }
}

if (-not $Apply) {
    Write-Output "UNINSTALL_MANIFEST_OK files=$($fileTargets.Count) dirs=$($dirTargets.Count) apply=False"
    exit 0
}

# 第二阶段：校验全部通过后才开始删除；单个 I/O 失败保留诊断并继续其余项。
$fileCount = 0
$dirCount = 0
$errors = @()
foreach ($t in $fileTargets) {
    if (Test-Path -LiteralPath $t.Full -PathType Leaf) {
        try { Remove-Item -LiteralPath $t.Full -Force; $fileCount++ }
        catch { $errors += "文件删除失败 $($t.Rel)：$($_.Exception.Message)" }
    }
}
foreach ($t in @($dirTargets | Sort-Object { $_.Full.Length } -Descending)) {
    if (Test-Path -LiteralPath $t.Full -PathType Container) {
        try { [IO.Directory]::Delete($t.Full, $false); $dirCount++ }
        catch [IO.IOException] { }
        catch { $errors += "目录清理失败 $($t.Rel)：$($_.Exception.Message)" }
    }
}
if ($errors.Count -gt 0) {
    foreach ($e in $errors) { Write-Output "UNINSTALL_MANIFEST_ERROR=$e" }
    Write-Output "UNINSTALL_MANIFEST_PARTIAL files=$fileCount dirs=$dirCount errors=$($errors.Count)"
    exit 2
}
Write-Output "UNINSTALL_MANIFEST_OK files=$fileCount dirs=$dirCount apply=True"
