param(
    [string]$Notes = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$dist = Join-Path $root "dist"
$setup = Get-ChildItem $dist -Filter "Shisui-Setup-*.exe" |
    Sort-Object LastWriteTime -Descending |
    Select-Object -First 1
if (-not $setup) { throw "dist 下没有 Shisui-Setup-*.exe" }

$version = $setup.BaseName -replace "^Shisui-Setup-", ""
$updates = Join-Path $env:APPDATA "ashare-quant\updates"
New-Item -ItemType Directory -Force -Path $updates | Out-Null
$updatesSetup = Join-Path $updates $setup.Name
Copy-Item $setup.FullName $updatesSetup -Force
& icacls.exe $updatesSetup /setintegritylevel Medium | Out-Null
if ($LASTEXITCODE -ne 0) { throw "设置更新包完整性标签失败：$updatesSetup" }
$hash = (Get-FileHash $setup.FullName -Algorithm SHA256).Hash.ToLower()
$manifest = [ordered]@{
    version = $version
    file = $setup.Name
    sha256 = $hash
    notes = $Notes
}
$json = $manifest | ConvertTo-Json
$utf8 = New-Object System.Text.UTF8Encoding($false)
[IO.File]::WriteAllText((Join-Path $updates "latest.json"), $json, $utf8)
Write-Output "published v$version -> $updates"
