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
    if ((Get-Item -LiteralPath $current -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "安装根是重解析点，拒绝：$current" }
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
$files = @(Get-Content -LiteralPath $FilesManifest -Encoding UTF8 | Where-Object { $_ -ne "" })
$dirs = @()
if ($DirsManifest -ne "" -and (Test-Path -LiteralPath $DirsManifest -PathType Leaf)) {
    $dirs = @(Get-Content -LiteralPath $DirsManifest -Encoding UTF8 | Where-Object { $_ -ne "" })
}
$fileCount = 0
foreach ($rel in $files) {
    $full = Resolve-ManifestPath $rel
    if (Test-Path -LiteralPath $full -PathType Leaf) {
        if ($Apply) { Remove-Item -LiteralPath $full -Force }
        $fileCount++
    } elseif (Test-Path -LiteralPath $full) {
        throw "清单文件项实际是目录，拒绝：$Rel"
    }
}
$dirCount = 0
$dirsSorted = @($dirs | ForEach-Object { Resolve-ManifestPath $_ } | Sort-Object Length -Descending)
foreach ($full in $dirsSorted) {
    if (Test-Path -LiteralPath $full -PathType Container) {
        if ($Apply) {
            try { [IO.Directory]::Delete($full, $false) } catch [IO.IOException] { }
        }
        $dirCount++
    }
}
Write-Output "UNINSTALL_MANIFEST_OK files=$fileCount dirs=$dirCount apply=$($Apply.IsPresent)"
