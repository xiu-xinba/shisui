[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"

$installerDir = $PSScriptRoot
$root = Split-Path -Parent $installerDir
$cargoToml = Join-Path $root "src-tauri\Cargo.toml"
$tauriConf = Join-Path $root "src-tauri\tauri.conf.json"
$setupNsi = Join-Path $installerDir "setup.nsi"
$indexHtml = Join-Path $root "src\index.html"
$webAdapter = Join-Path $root "src\web-adapter.js"
$webFixtures = Join-Path $root "src\web-fixtures.js"

foreach ($path in @($cargoToml, $tauriConf, $setupNsi, $indexHtml, $webAdapter, $webFixtures)) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        throw "找不到版本检查所需文件：$path"
    }
}

$cargoText = Get-Content -LiteralPath $cargoToml -Raw -Encoding UTF8
$cargoMatch = [regex]::Match($cargoText, '(?m)^\s*version\s*=\s*"([^"]+)"\s*$')
if (-not $cargoMatch.Success) {
    throw "无法从 src-tauri/Cargo.toml 读取 [package] version"
}
$cargoVersion = $cargoMatch.Groups[1].Value

$partsMatch = [regex]::Match($cargoVersion, '^(\d+)\.(\d+)\.(\d+)$')
if (-not $partsMatch.Success) {
    throw "Cargo 版本 '$cargoVersion' 必须是三段数字（如 1.2.1），才能生成 NSIS 四段版本"
}
# 第四段修订号（installer/version.4th）：0 = 普通三段版；N = 同 patch 内的小步更新（1.3.10.N）。
$fourth = "0"
$fourthFile = Join-Path $installerDir "version.4th"
if (Test-Path -LiteralPath $fourthFile -PathType Leaf) {
    $fourthBytes = [IO.File]::ReadAllBytes($fourthFile)
    if ($fourthBytes.Length -ge 3 -and $fourthBytes[0] -eq 0xEF -and $fourthBytes[1] -eq 0xBB -and $fourthBytes[2] -eq 0xBF) {
        throw "installer/version.4th 不得包含 UTF-8 BOM（请保存为 UTF-8 无 BOM / ASCII）"
    }
    $fourthRaw = [Text.Encoding]::UTF8.GetString($fourthBytes).Trim()
    if ($fourthRaw -notmatch '^(0|[1-9][0-9]*)$' -or [int]$fourthRaw -gt 65535) {
        throw "installer/version.4th 必须是 0 或无前导零的正整数（当前 '$fourthRaw'）"
    }
    $fourth = $fourthRaw
}
$expected4 = "$($partsMatch.Groups[1].Value).$($partsMatch.Groups[2].Value).$($partsMatch.Groups[3].Value).$fourth"
$expectedFull = if ($fourth -eq "0") { $cargoVersion } else { $expected4 }

$tauriText = Get-Content -LiteralPath $tauriConf -Raw -Encoding UTF8
try {
    $tauri = $tauriText | ConvertFrom-Json
} catch {
    throw "src-tauri/tauri.conf.json 不是有效 JSON：$($_.Exception.Message)"
}
$tauriVersion = [string]$tauri.version

$setupText = Get-Content -LiteralPath $setupNsi -Raw -Encoding UTF8
$setupVersionMatch = [regex]::Match($setupText, '(?m)^\s*!define\s+PRODUCT_VERSION\s+"([^"]+)"\s*$')
$setupVersion4Match = [regex]::Match($setupText, '(?m)^\s*!define\s+PRODUCT_VERSION4\s+"([^"]+)"\s*$')
$setupVersionFullMatch = [regex]::Match($setupText, '(?m)^\s*!define\s+PRODUCT_VERSION_FULL\s+"([^"]+)"\s*$')

$setupVersion = if ($setupVersionMatch.Success) { $setupVersionMatch.Groups[1].Value } else { "<缺失>" }
$setupVersion4 = if ($setupVersion4Match.Success) { $setupVersion4Match.Groups[1].Value } else { "<缺失>" }
$setupVersionFull = if ($setupVersionFullMatch.Success) { $setupVersionFullMatch.Groups[1].Value } else { "<缺失>" }

$buildReleasePath = Join-Path $installerDir "build_release.ps1"
$buildReleaseText = if (Test-Path -LiteralPath $buildReleasePath -PathType Leaf) { Get-Content -LiteralPath $buildReleasePath -Raw -Encoding UTF8 } else { "" }

$indexText = Get-Content -LiteralPath $indexHtml -Raw -Encoding UTF8

Write-Output "Cargo.toml:              $cargoVersion"
Write-Output "tauri.conf.json:         $tauriVersion"
Write-Output "version.4th:             $fourth"
Write-Output "setup.nsi fallback:      $setupVersion"
Write-Output "setup.nsi 4-part:        $setupVersion4"
Write-Output "setup.nsi full:          $setupVersionFull"
Write-Output "src/index.html 侧栏:     动态（id=side-version）"

$errors = @()
if ($tauriVersion -ne $cargoVersion) {
    $errors += "tauri.conf.json 的 version '$tauriVersion' 与 Cargo '$cargoVersion' 不一致"
}
if (-not $setupVersionMatch.Success) {
    $errors += "setup.nsi 缺少 !define PRODUCT_VERSION 回退定义"
} elseif ($setupVersion -ne $cargoVersion) {
    $errors += "setup.nsi 的 PRODUCT_VERSION 回退值 '$setupVersion' 与 Cargo '$cargoVersion' 不一致"
}
if (-not $setupVersion4Match.Success) {
    $errors += "setup.nsi 缺少 !define PRODUCT_VERSION4 回退定义"
} elseif ($setupVersion4 -ne $expected4) {
    $errors += "setup.nsi 的 PRODUCT_VERSION4 回退值 '$setupVersion4' 与期望 '$expected4' 不一致"
}
if (-not $setupVersionFullMatch.Success) {
    $errors += "setup.nsi 缺少 !define PRODUCT_VERSION_FULL 回退定义"
} elseif ($setupVersionFull -ne $expectedFull) {
    $errors += "setup.nsi 的 PRODUCT_VERSION_FULL 回退值 '$setupVersionFull' 与期望 '$expectedFull' 不一致"
}
if ($setupText -notmatch 'VIProductVersion\s+"\$\{PRODUCT_VERSION4\}"') {
    $errors += "setup.nsi 的 VIProductVersion 必须使用 PRODUCT_VERSION4 宏"
}
if ($setupText -notmatch 'BrandingText\s+"\$\{PRODUCT_NAME\}\s+v\$\{PRODUCT_VERSION_FULL\}"') {
    $errors += "setup.nsi 的 BrandingText 必须使用 PRODUCT_VERSION_FULL 宏"
}
if ($setupText -notmatch 'MUI_WELCOMEPAGE_TEXT\s+"[^"]*\$\{PRODUCT_VERSION_FULL\}') {
    $errors += "setup.nsi 的欢迎页文本必须使用 PRODUCT_VERSION_FULL 宏"
}
if ($setupText -notmatch 'installed by \$\{PRODUCT_NAME\} Setup \$\{PRODUCT_VERSION_FULL\}') {
    $errors += "setup.nsi 的 .shisui-owned 标记必须使用 PRODUCT_VERSION_FULL 宏"
}
if ($setupText -notmatch 'PRODUCT_OUTFILE\s+"\.\.\\dist\\Shisui-Setup-\$\{PRODUCT_VERSION_FULL\}\.exe"') {
    $errors += "setup.nsi 的 PRODUCT_OUTFILE 必须使用 PRODUCT_VERSION_FULL 宏"
}
if ($setupText -notmatch 'check-install-conflict[^\r\n]*-PendingVersion\s+"\$\{PRODUCT_VERSION_FULL\}"' -or $setupText -match 'check-install-conflict[^\r\n]*-PendingVersion\s+"\$\{PRODUCT_VERSION\}"') {
    $errors += "setup.nsi 调用原生 check-install-conflict 必须全部传入 PRODUCT_VERSION_FULL"
}
if ($setupText -notmatch 'write-pending[^\r\n]*-Version\s+"\$\{PRODUCT_VERSION_FULL\}"' -or $setupText -match 'write-pending[^\r\n]*-Version\s+"\$\{PRODUCT_VERSION\}"') {
    $errors += "setup.nsi 调用原生 write-pending 必须全部传入 PRODUCT_VERSION_FULL"
}
if ($setupText -notmatch 'retire-old-uninstaller[^\r\n]*-Version\s+"\$\{PRODUCT_VERSION_FULL\}"' -or $setupText -match 'retire-old-uninstaller[^\r\n]*-Version\s+"\$\{PRODUCT_VERSION\}"') {
    $errors += "setup.nsi 调用原生 retire-old-uninstaller 必须全部传入 PRODUCT_VERSION_FULL"
}
if ($buildReleaseText -notmatch '/DPRODUCT_VERSION_FULL=\$versionFull') {
    $errors += "build_release.ps1 未向 makensis 传入 /DPRODUCT_VERSION_FULL=`$versionFull"
}
if ($indexText -notmatch 'id="side-version"') {
    $errors += "src/index.html 的侧栏版本缺少 id=side-version，无法动态填充"
}
if ($indexText -match 'id="side-version"[^>]*>v\d+\.\d+\.\d+') {
    $errors += "src/index.html 的侧栏仍硬编码了版本号，应改为动态填充"
}
$expectedWebVersion = "$cargoVersion-web"
$webAdapterText = Get-Content -LiteralPath $webAdapter -Raw -Encoding UTF8
$webFixturesText = Get-Content -LiteralPath $webFixtures -Raw -Encoding UTF8
$webAdapterVerMatch = [regex]::Match($webAdapterText, '(?m)^\s*current\s*:\s*"([^"]+)"\s*,?\s*$')
if (-not $webAdapterVerMatch.Success) {
    $errors += "src/web-adapter.js 缺少 current 版本字段"
} elseif ($webAdapterVerMatch.Groups[1].Value -ne $expectedWebVersion) {
    $errors += "src/web-adapter.js 的 current '$($webAdapterVerMatch.Groups[1].Value)' 与期望 '$expectedWebVersion' 不一致"
}
$webFixturesVerMatch = [regex]::Match($webFixturesText, '(?m)^\s*version\s*:\s*"([^"]+)"\s*,?\s*$')
if (-not $webFixturesVerMatch.Success) {
    $errors += "src/web-fixtures.js 缺少 version 版本字段"
} elseif ($webFixturesVerMatch.Groups[1].Value -ne $expectedWebVersion) {
    $errors += "src/web-fixtures.js 的 version '$($webFixturesVerMatch.Groups[1].Value)' 与期望 '$expectedWebVersion' 不一致"
}
Write-Output "web-adapter.js current:  $(if ($webAdapterVerMatch.Success) { $webAdapterVerMatch.Groups[1].Value } else { '<缺失>' })"
Write-Output "web-fixtures.js version: $(if ($webFixturesVerMatch.Success) { $webFixturesVerMatch.Groups[1].Value } else { '<缺失>' })"

if ($errors.Count -gt 0) {
    foreach ($e in $errors) {
        Write-Output "ERROR: $e"
    }
    throw "版本检查失败：发现 $($errors.Count) 处不一致"
}

Write-Output "OK: Cargo / tauri.conf / setup.nsi fallback / web-adapter / web-fixtures 一致；侧栏版本为动态。"
