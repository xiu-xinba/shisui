param(
    [string]$Notes = "",
    [string]$KeyPath = (Join-Path $env:USERPROFILE ".shisui\update-signing-key.pem"),
    [string]$DistDir = "",
    [string]$UpdatesDir = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$dist = if ([string]::IsNullOrWhiteSpace($DistDir)) { Join-Path $root "dist" } else { $DistDir }
$updates = if ([string]::IsNullOrWhiteSpace($UpdatesDir)) { Join-Path $env:APPDATA "ashare-quant\updates" } else { $UpdatesDir }

if (-not (Test-Path -LiteralPath $KeyPath -PathType Leaf)) {
    throw "找不到更新签名私钥：$KeyPath"
}
$openssl = Get-Command openssl.exe -ErrorAction SilentlyContinue
if (-not $openssl) {
    throw "未找到 openssl.exe。请先安装 OpenSSL，并把其所在目录加入 PATH。"
}
if (-not (Test-Path -LiteralPath $dist -PathType Container)) {
    throw "发布目录不存在：$dist"
}

# 以 Cargo.toml 为唯一版本来源，避免 dist 残留多个安装包时发错版本。
$cargoToml = Join-Path $root "src-tauri\Cargo.toml"
if (-not (Test-Path -LiteralPath $cargoToml -PathType Leaf)) {
    throw "找不到 Cargo.toml：$cargoToml"
}
$cargoText = Get-Content -LiteralPath $cargoToml -Raw -Encoding UTF8
$cargoMatch = [regex]::Match($cargoText, '(?m)^\s*version\s*=\s*"([^"]+)"\s*$')
if (-not $cargoMatch.Success) {
    throw "无法从 src-tauri/Cargo.toml 读取 [package] version"
}
$expectedVersion = $cargoMatch.Groups[1].Value
$expectedSetupName = "Shisui-Setup-$expectedVersion.exe"
$expectedSetupPath = Join-Path $dist $expectedSetupName

$candidates = @(Get-ChildItem -LiteralPath $dist -Filter "Shisui-Setup-*.exe" -File)
if ($candidates.Count -gt 1) {
    $listed = $candidates |
        Sort-Object Name |
        ForEach-Object { "  $($_.Name)（修改时间 $($_.LastWriteTime.ToString('yyyy-MM-dd HH:mm:ss'))）" }
    throw (@(
        "dist 下存在多个 Shisui-Setup-*.exe，拒绝静默选择："
        $listed
        "请先清理旧版本安装包，或用 -DistDir 指向只包含目标安装包的目录。"
    ) -join [Environment]::NewLine)
}
if (-not (Test-Path -LiteralPath $expectedSetupPath -PathType Leaf)) {
    $available = if ($candidates.Count -gt 0) {
        ($candidates | ForEach-Object { $_.Name }) -join ", "
    } else {
        "无"
    }
    throw (@(
        "未找到当前版本安装包：$expectedSetupName"
        "dist 中的候选包：$available"
        "请先运行 installer/build_release.ps1，或用 -DistDir 指向正确目录。"
    ) -join [Environment]::NewLine)
}
$setup = Get-Item -LiteralPath $expectedSetupPath

$version = $setup.BaseName -replace "^Shisui-Setup-", ""
if ($version -ne $expectedVersion -or $setup.Name -ne $expectedSetupName) {
    throw "安装包版本与 Cargo.toml 不一致：Cargo=$expectedVersion，安装包=$($setup.Name)"
}

# C5：不能只信任安装包文件名——旧包改名或损坏的版本元数据都会在这里被拦截。
# 校验安装器自身的 FileVersion 与 payload 里主程序的 FileVersion 是否等于本次构建版本。
$installerVersion = $setup.VersionInfo.FileVersion
if ([string]::IsNullOrWhiteSpace($installerVersion)) {
    throw "安装包缺少版本元数据（FileVersion），拒绝发布"
}
$installerVersionNorm = $installerVersion.Trim()
if ($installerVersionNorm -ne $expectedVersion -and $installerVersionNorm -ne "$expectedVersion.0") {
    throw "安装包内嵌版本与 Cargo.toml 不一致：Cargo=$expectedVersion，安装包 FileVersion=$installerVersionNorm"
}
$payloadExe = Join-Path $dist "Shisui\Shisui.exe"
if (-not (Test-Path -LiteralPath $payloadExe -PathType Leaf)) {
    throw "找不到 payload 主程序：$payloadExe（请先运行 installer/build_release.ps1）"
}
$payloadVersion = (Get-Item -LiteralPath $payloadExe).VersionInfo.FileVersion
if ([string]::IsNullOrWhiteSpace($payloadVersion)) {
    throw "payload 主程序缺少版本元数据（FileVersion），拒绝发布"
}
$payloadVersionNorm = $payloadVersion.Trim()
if ($payloadVersionNorm -ne $expectedVersion -and $payloadVersionNorm -ne "$expectedVersion.0") {
    throw "payload 主程序版本与 Cargo.toml 不一致：Cargo=$expectedVersion，Shisui.exe FileVersion=$payloadVersionNorm"
}
Write-Output "version check: installer=$installerVersionNorm payload=$payloadVersionNorm expected=$expectedVersion"

$tempRoot = Join-Path ([IO.Path]::GetTempPath()) ("shisui-publish-" + [guid]::NewGuid().ToString("N"))
$payloadPath = $null
$signaturePath = $null
$pubDerPath = $null
$pubPemPath = $null
try {
    New-Item -ItemType Directory -Force -Path $tempRoot | Out-Null
    $payloadPath = Join-Path $tempRoot "payload.bin"
    $signaturePath = Join-Path $tempRoot "signature.bin"
    $pubDerPath = Join-Path $tempRoot "update-signing-key.pub.der"
    $pubPemPath = Join-Path $tempRoot "update-signing-key.pub.pem"

    $hash = (Get-FileHash -LiteralPath $setup.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    $nl = [char]10
    $payload = "shisui-update-v1" + $nl + $version + $nl + $setup.Name + $nl + $hash + $nl + $Notes
    $utf8 = New-Object System.Text.UTF8Encoding($false)
    [IO.File]::WriteAllText($payloadPath, $payload, $utf8)

    & $openssl.Source pkeyutl -sign -inkey $KeyPath -rawin -in $payloadPath -out $signaturePath 2>$null
    if ($LASTEXITCODE -ne 0) { throw "生成更新清单签名失败（openssl exit $LASTEXITCODE）" }

    & $openssl.Source pkey -in $KeyPath -pubout -outform DER -out $pubDerPath 2>$null
    if ($LASTEXITCODE -ne 0) { throw "导出签名公钥失败（openssl exit $LASTEXITCODE）" }
    & $openssl.Source pkey -in $KeyPath -pubout -out $pubPemPath 2>$null
    if ($LASTEXITCODE -ne 0) { throw "导出签名公钥 PEM 失败（openssl exit $LASTEXITCODE）" }

    $der = [IO.File]::ReadAllBytes($pubDerPath)
    if ($der.Length -eq 32) {
        $raw = $der
    } elseif ($der.Length -eq 44) {
        $raw = $der[($der.Length - 32)..($der.Length - 1)]
    } else {
        throw "签名公钥 DER 长度异常：$($der.Length)"
    }
    $pubHex = -join ($raw | ForEach-Object { $_.ToString("x2") })
    if ($pubHex -notmatch '^[0-9a-f]{64}$') {
        throw "签名公钥不是 64 位小写十六进制"
    }

    $builtinPath = Join-Path $root "src-tauri\update_signing_pub.hex"
    if (-not (Test-Path -LiteralPath $builtinPath -PathType Leaf)) {
        throw "找不到内置更新公钥：$builtinPath"
    }
    $builtin = (Get-Content -LiteralPath $builtinPath -Raw).Trim()
    if ($builtin -notmatch '^[0-9a-f]{64}$') {
        throw "内置更新公钥格式无效：$builtinPath"
    }
    if ($pubHex -ne $builtin) {
        throw "签名私钥与内置公钥不匹配，拒绝发布"
    }

    & $openssl.Source pkeyutl -verify -pubin -inkey $pubPemPath -rawin -in $payloadPath -sigfile $signaturePath 2>$null | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "发布前签名自检失败" }

    $signatureBytes = [IO.File]::ReadAllBytes($signaturePath)
    if ($signatureBytes.Length -ne 64) {
        throw "签名长度异常：$($signatureBytes.Length) 字节"
    }
    $signatureHex = -join ($signatureBytes | ForEach-Object { $_.ToString("x2") })
    if ($signatureHex -notmatch '^[0-9a-f]{128}$') {
        throw "签名不是 128 位小写十六进制"
    }

    New-Item -ItemType Directory -Force -Path $updates | Out-Null
    $updatesSetup = Join-Path $updates $setup.Name
    Copy-Item -LiteralPath $setup.FullName -Destination $updatesSetup -Force
    & icacls.exe $updatesSetup /setintegritylevel Medium | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "设置更新包完整性标签失败：$updatesSetup" }

    $manifest = [ordered]@{
        version = $version
        file = $setup.Name
        sha256 = $hash
        notes = $Notes
        signature = $signatureHex
    }
    $json = $manifest | ConvertTo-Json
    [IO.File]::WriteAllText((Join-Path $updates "latest.json"), $json, $utf8)
    Write-Output "published v$version -> $updates"
}
finally {
    if ($tempRoot -and (Test-Path -LiteralPath $tempRoot)) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction SilentlyContinue
    }
}