param(
    [Parameter(Mandatory = $true)][string]$Root,
    [Parameter(Mandatory = $true)][string]$Version,
    [string]$PreviousDir = "",
    [string]$Stage = "pre_payload"
)
$ErrorActionPreference = "Stop"
function Norm([string]$p) { return [IO.Path]::GetFullPath($p).TrimEnd([IO.Path]::DirectorySeparatorChar, [IO.Path]::AltDirectorySeparatorChar) }
$root = Norm $Root
$pending = Join-Path $root ".shisui-pending"
$target = $root
$prev = if ([string]::IsNullOrWhiteSpace($PreviousDir)) { $root } else { Norm $PreviousDir }
$old = @{}
if (Test-Path -LiteralPath $pending -PathType Leaf) {
    foreach ($line in @(Get-Content -LiteralPath $pending -Encoding UTF8)) {
        $i = $line.IndexOf('=')
        if ($i -gt 0) { $old[$line.Substring(0, $i)] = $line.Substring($i + 1) }
    }
    if ($old.ContainsKey("target") -and $old["target"] -ne $target) { throw "pending 目标目录不匹配：$($old['target']) != $target" }
}
$prevHash = if ($old.ContainsKey("previous_exe_sha256")) { $old["previous_exe_sha256"] } else { "" }
$prevVer = if ($old.ContainsKey("previous_version")) { $old["previous_version"] } else { "" }
if ($old.ContainsKey("previous_dir") -and $old["previous_dir"] -ne "") { $prev = Norm $old["previous_dir"] }
# 只在首次 pre_payload 且尚无身份时采集；重试/后续阶段必须保留首次前代身份。
$exe = Join-Path $prev "Shisui.exe"
if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { $exe = Join-Path $root "Shisui.exe" }
if ($Stage -eq "pre_payload" -and $prevHash -eq "" -and (Test-Path -LiteralPath $exe -PathType Leaf)) {
    $stream = [IO.File]::OpenRead($exe)
    try {
        $sha = [System.Security.Cryptography.SHA256]::Create()
        try { $bytes = $sha.ComputeHash($stream) } finally { $sha.Dispose() }
        $prevHash = ([BitConverter]::ToString($bytes)).Replace('-', '').ToLowerInvariant()
    } finally {
        $stream.Dispose()
    }
    $prevVer = (Get-Item -LiteralPath $exe).VersionInfo.FileVersion
}
$lines = @(
    "version=$Version",
    "target=$target",
    "previous_dir=$prev",
    "previous_exe_sha256=$prevHash",
    "previous_version=$prevVer",
    "stage=$Stage"
)
$temp = Join-Path $root (".shisui-pending." + [guid]::NewGuid().ToString("N"))
[IO.File]::WriteAllText($temp, ($lines -join [Environment]::NewLine), (New-Object Text.UTF8Encoding($false)))
Move-Item -LiteralPath $temp -Destination $pending -Force
Set-ItemProperty -LiteralPath $pending -Name Attributes -Value ([IO.FileAttributes]::Hidden)
Write-Output "PENDING_OK stage=$Stage"
