param(
    [Parameter(Mandatory = $true)][string]$Root,
    [int]$Owned = 0,
    [int]$LegacyOwned = 0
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
if ($marker -and (-not $hasFiles -or -not $hasDirs)) { Write-Output "CONFLICT=.shisui-files/.shisui-dirs（现代安装清单缺失或损坏）"; exit 2 }
if ($Owned -eq 0 -and -not $marker) {
    $first = Get-ChildItem -LiteralPath $root -Force | Select-Object -First 1
    if ($first) { Write-Output "CONFLICT=$($first.Name)"; exit 2 }
    Write-Output "OK"; exit 0
}
$allowed = @{}
foreach ($fixed in @(".shisui-owned", ".shisui-files", ".shisui-dirs", "Uninstall.exe")) { $allowed[$fixed.ToLowerInvariant()] = $true }
if ($hasFiles) {
    foreach ($line in @(Get-Content -LiteralPath $filesManifest -Encoding UTF8)) {
        $rel = $line.Trim()
        if ($rel -eq "") { continue }
        if ($rel.IndexOf(':') -ge 0 -or $rel.StartsWith("\") -or $rel.StartsWith("/") -or $rel.Split([char[]]@('\','/')) -contains "..") {
            Write-Output "CONFLICT=.shisui-files 含非法路径：$rel"; exit 2
        }
        $allowed[$rel.Replace("/", "\").ToLowerInvariant()] = $true
    }
} elseif ($LegacyOwned -eq 1) {
    # 真旧版没有清单：只允许已知旧品牌/产品顶层文件与 assets/licenses 子树。
    foreach ($known in @("CangMou.exe", "Shisui.exe", "README.txt", "THIRD_PARTY_NOTICES.md", "daily_report.cmd", "使用说明.txt", "task_setup.log")) { $allowed[$known.ToLowerInvariant()] = $true }
}
$bad = $null
foreach ($f in @(Get-ChildItem -LiteralPath $root -Recurse -File -Force -ErrorAction Stop)) {
    $rel = $f.FullName.Substring($root.Length).TrimStart("\")
    $key = $rel.Replace("/", "\").ToLowerInvariant()
    if ($allowed.ContainsKey($key)) { continue }
    if ($LegacyOwned -eq 1 -and ($key.StartsWith("assets\") -or $key.StartsWith("licenses\"))) { continue }
    if ($key.StartsWith(".shisui-backup-")) { $bad = $rel; break }
    $bad = $rel; break
}
if ($bad) { Write-Output "CONFLICT=$bad"; exit 2 }
Write-Output "OK"
exit 0
