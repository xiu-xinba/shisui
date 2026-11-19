# C3 无副作用自检：安装包/清单成对提交的失败回滚 + 路径边界。
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
. (Join-Path $PSScriptRoot "release_common.ps1")
$dir = Join-Path $root "target\test-tmp\release-chain"
if (Test-Path -LiteralPath $dir) { Remove-Item -LiteralPath $dir -Recurse -Force }
New-Item -ItemType Directory -Force -Path $dir | Out-Null
$failed = 0
function Fail([string]$m) { Write-Output "RELEASE_CHAIN_FAIL: $m"; $script:failed++ }
function Hash([string]$p) { (Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash.ToLowerInvariant() }

# 1) 路径守卫（含空格、相对、同前缀兄弟）。
try { Test-ReleasePathGuard | Out-Null } catch { Fail ("路径守卫失败：" + $_.Exception.Message) }

# 2) 旧包+旧清单配对；切换清单阶段失败必须回滚。
$finalSetup = Join-Path $dir "Shisui-Setup-1.2.17.exe"
$finalManifest = Join-Path $dir "build-manifest-1.2.17.json"
$tempSetup = Join-Path $dir "Shisui-Setup-1.2.17.building.exe"
$tempManifest = Join-Path $dir "build-manifest-1.2.17.json.staging"
[IO.File]::WriteAllText($finalSetup, "OLD-SETUP", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText($tempSetup, "NEW-SETUP", (New-Object Text.UTF8Encoding($false)))
$oldHash = Hash $finalSetup
[IO.File]::WriteAllText($finalManifest, (@{ version = "1.2.17"; sha256 = $oldHash } | ConvertTo-Json), (New-Object Text.UTF8Encoding($false)))
$oldManifest = Get-Content -LiteralPath $finalManifest -Raw
$newHash = Hash $tempSetup
[IO.File]::WriteAllText($tempManifest, (@{ version = "1.2.17"; sha256 = $newHash } | ConvertTo-Json), (New-Object Text.UTF8Encoding($false)))
$threw = $false
try {
    Publish-BuildPair -TempSetup $tempSetup -FinalSetup $finalSetup -TempManifest $tempManifest -FinalManifest $finalManifest -ExpectedSha256 $newHash -FailStage "switch"
} catch { $threw = $true }
if (-not $threw) { Fail "FailStage=switch 未抛错" }
if ((Hash $finalSetup) -ne $oldHash) { Fail "失败后旧安装包未恢复" }
if ((Get-Content -LiteralPath $finalManifest -Raw) -ne $oldManifest) { Fail "失败后旧清单未恢复" }
if ((Get-Content -LiteralPath $finalSetup -Raw) -ne "OLD-SETUP") { Fail "旧安装包内容被改写" }

# 3) 成功切换：新包+新清单一致。
[IO.File]::WriteAllText($tempSetup, "NEW-SETUP-2", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText($tempManifest, (@{ version = "1.2.17"; sha256 = (Hash $tempSetup) } | ConvertTo-Json), (New-Object Text.UTF8Encoding($false)))
$newHash2 = Hash $tempSetup
Publish-BuildPair -TempSetup $tempSetup -FinalSetup $finalSetup -TempManifest $tempManifest -FinalManifest $finalManifest -ExpectedSha256 $newHash2
$manifest2 = Get-Content -LiteralPath $finalManifest -Raw | ConvertFrom-Json
if ((Hash $finalSetup) -ne [string]$manifest2.sha256) { Fail "成功后包/清单哈希不一致" }
if (-not (Test-Path -LiteralPath $finalSetup)) { Fail "成功后安装包缺失" }

if ($failed -gt 0) { Write-Output "RELEASE_CHAIN_SELFTEST_FAILED"; exit 1 }
Write-Output "RELEASE_CHAIN_SELFTEST_OK"
