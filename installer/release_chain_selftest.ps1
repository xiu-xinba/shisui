# C3 无副作用自检：整组提交（安装包/清单/payload）回滚、备份失败、路径边界。
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
. (Join-Path $PSScriptRoot "release_common.ps1")
$dir = Join-Path $root "target\test-tmp\release-chain"
if (Test-Path -LiteralPath $dir) { Remove-Item -LiteralPath $dir -Recurse -Force }
New-Item -ItemType Directory -Force -Path $dir | Out-Null
$failed = 0
function Fail([string]$m) { Write-Output "RELEASE_CHAIN_FAIL: $m"; $script:failed++ }
function Hash([string]$p) { (Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash.ToLowerInvariant() }

# 1) 路径守卫（含空格、相对、同前缀兄弟、相对路径精确相等）。
try { Test-ReleasePathGuard | Out-Null } catch { Fail ("路径守卫失败：" + $_.Exception.Message) }

$finalSetup = Join-Path $dir "Shisui-Setup-1.2.20.exe"
$finalManifest = Join-Path $dir "build-manifest-1.2.20.json"
$finalPayload = Join-Path $dir "Shisui"
$tempSetup = Join-Path $dir "Shisui-Setup-1.2.20.building.exe"
$tempManifest = Join-Path $dir "build-manifest-1.2.20.json.staging"
$tempPayload = Join-Path $dir "Shisui.staging"
New-Item -ItemType Directory -Force -Path $finalPayload | Out-Null
[IO.File]::WriteAllText((Join-Path $finalPayload "Shisui.exe"), "OLD-EXE", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText($finalSetup, "OLD-SETUP", (New-Object Text.UTF8Encoding($false)))
$oldSetupHash = Hash $finalSetup
$oldManifest = (@{ version = "1.2.20"; sha256 = $oldSetupHash; payload_exe_sha256 = (Hash (Join-Path $finalPayload "Shisui.exe")) } | ConvertTo-Json)
[IO.File]::WriteAllText($finalManifest, $oldManifest, (New-Object Text.UTF8Encoding($false)))
$oldManifestHash = Hash $finalManifest
$oldPayloadHash = Hash (Join-Path $finalPayload "Shisui.exe")

function Reset-Fixtures {
    if (Test-Path -LiteralPath $finalSetup) { Remove-Item -LiteralPath $finalSetup -Force }
    if (Test-Path -LiteralPath $finalManifest) { Remove-Item -LiteralPath $finalManifest -Force }
    if (Test-Path -LiteralPath $finalPayload) { Remove-Item -LiteralPath $finalPayload -Recurse -Force }
    if (Test-Path -LiteralPath $tempSetup) { Remove-Item -LiteralPath $tempSetup -Force }
    if (Test-Path -LiteralPath $tempManifest) { Remove-Item -LiteralPath $tempManifest -Force }
    if (Test-Path -LiteralPath $tempPayload) { Remove-Item -LiteralPath $tempPayload -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $finalPayload | Out-Null
    [IO.File]::WriteAllText((Join-Path $finalPayload "Shisui.exe"), "OLD-EXE", (New-Object Text.UTF8Encoding($false)))
    [IO.File]::WriteAllText($finalSetup, "OLD-SETUP", (New-Object Text.UTF8Encoding($false)))
    [IO.File]::WriteAllText($finalManifest, $oldManifest, (New-Object Text.UTF8Encoding($false)))
    New-Item -ItemType Directory -Force -Path $tempPayload | Out-Null
    [IO.File]::WriteAllText((Join-Path $tempPayload "Shisui.exe"), "NEW-EXE", (New-Object Text.UTF8Encoding($false)))
    [IO.File]::WriteAllText($tempSetup, "NEW-SETUP", (New-Object Text.UTF8Encoding($false)))
    $newHash = Hash $tempSetup
    [IO.File]::WriteAllText($tempManifest, (@{ version = "1.2.20"; sha256 = $newHash; payload_exe_sha256 = (Hash (Join-Path $tempPayload "Shisui.exe")) } | ConvertTo-Json), (New-Object Text.UTF8Encoding($false)))
    return $newHash
}

foreach ($stage in @("backup-setup", "backup-manifest", "payload", "switch")) {
    $newHash = Reset-Fixtures
    $threw = $false
    try {
        Publish-BuildPair -TempSetup $tempSetup -FinalSetup $finalSetup -TempManifest $tempManifest -FinalManifest $finalManifest -ExpectedSha256 $newHash -TempPayload $tempPayload -FinalPayload $finalPayload -FailStage $stage
    } catch { $threw = $true }
    if (-not $threw) { Fail "FailStage=$stage 未抛错" }
    if ((Hash $finalSetup) -ne $oldSetupHash) { Fail "FailStage=$stage 后旧安装包未保留" }
    if ((Hash $finalManifest) -ne $oldManifestHash) { Fail "FailStage=$stage 后旧清单未保留" }
    if ((Hash (Join-Path $finalPayload "Shisui.exe")) -ne $oldPayloadHash) { Fail "FailStage=$stage 后旧 payload 未保留" }
}

# 2) 成功整组提交：新包/清单/payload 一致，旧配对已被替换。
$newHash2 = Reset-Fixtures
Publish-BuildPair -TempSetup $tempSetup -FinalSetup $finalSetup -TempManifest $tempManifest -FinalManifest $finalManifest -ExpectedSha256 $newHash2 -TempPayload $tempPayload -FinalPayload $finalPayload
$manifest2 = Get-Content -LiteralPath $finalManifest -Raw | ConvertFrom-Json
if ((Hash $finalSetup) -ne [string]$manifest2.sha256) { Fail "成功后包/清单哈希不一致" }
if ((Hash (Join-Path $finalPayload "Shisui.exe")) -ne [string]$manifest2.payload_exe_sha256) { Fail "成功后 payload/清单哈希不一致" }
if ((Get-Content -LiteralPath (Join-Path $finalPayload "Shisui.exe") -Raw) -ne "NEW-EXE") { Fail "成功后 payload 未切换" }

if ($failed -gt 0) { Write-Output "RELEASE_CHAIN_SELFTEST_FAILED"; exit 1 }
Write-Output "RELEASE_CHAIN_SELFTEST_OK"
