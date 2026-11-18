param(
    [string]$Notes = "",
    [string]$KeyPath = (Join-Path $env:USERPROFILE ".shisui\update-signing-key.pem"),
    [string]$DistDir = "",
    [string]$UpdatesDir = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
# C3：规范化 -DistDir 为绝对路径，后续全部使用该路径（隔离验证可复现）。
$dist = if ([string]::IsNullOrWhiteSpace($DistDir)) {
    Join-Path $root "dist"
} else {
    if (Test-Path -LiteralPath $DistDir) {
        (Resolve-Path -LiteralPath $DistDir).Path
    } else {
        [IO.Path]::GetFullPath($DistDir)
    }
}
$updates = if ([string]::IsNullOrWhiteSpace($UpdatesDir)) { Join-Path $env:APPDATA "ashare-quant\updates" } else { $UpdatesDir }

# C3：版本字符串只接受 1.2.N 或等价 1.2.N.0；拒绝 1.2.N.invalid / 1.2.N.0.1 / 1.2.N-rc。
function Get-NormalizedVersion([string]$Value) {
    $m = [regex]::Match($Value.Trim(), '^(\d+)\.(\d+)\.(\d+)(?:\.0)?$')
    if (-not $m.Success) { return $null }
    return "$($m.Groups[1].Value).$($m.Groups[2].Value).$($m.Groups[3].Value)"
}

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
$expectedVersion = Get-NormalizedVersion $cargoMatch.Groups[1].Value
if (-not $expectedVersion) {
    throw "Cargo.toml 版本 '$($cargoMatch.Groups[1].Value)' 不是可发布的 1.2.N（或 1.2.N.0）格式，拒绝发布"
}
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

$version = Get-NormalizedVersion ($setup.BaseName -replace "^Shisui-Setup-", "")
if (-not $version -or $version -ne $expectedVersion -or $setup.Name -ne $expectedSetupName) {
    throw "安装包版本与 Cargo.toml 不一致：Cargo=$expectedVersion，安装包=$($setup.Name)"
}

# C5：不能只信任安装包文件名——旧包改名或损坏的版本元数据都会在这里被拦截。
# 校验安装器自身的 FileVersion 与 payload 里主程序的 FileVersion 是否等于本次构建版本。
# C3：版本只接受 1.2.N / 1.2.N.0；1.2.N.invalid、1.2.N.0.1、1.2.N-rc 一律拒绝。
$installerVersion = $setup.VersionInfo.FileVersion
if ([string]::IsNullOrWhiteSpace($installerVersion)) {
    throw "安装包缺少版本元数据（FileVersion），拒绝发布"
}
$installerVersionNorm = Get-NormalizedVersion $installerVersion
if (-not $installerVersionNorm) {
    throw "安装包 FileVersion '$installerVersion' 不是 1.2.N / 1.2.N.0 格式，拒绝发布"
}
if ($installerVersionNorm -ne $expectedVersion) {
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
$payloadVersionNorm = Get-NormalizedVersion $payloadVersion
if (-not $payloadVersionNorm) {
    throw "payload 主程序 FileVersion '$payloadVersion' 不是 1.2.N / 1.2.N.0 格式，拒绝发布"
}
if ($payloadVersionNorm -ne $expectedVersion) {
    throw "payload 主程序版本与 Cargo.toml 不一致：Cargo=$expectedVersion，Shisui.exe FileVersion=$payloadVersionNorm"
}
Write-Output "version check: installer=$installerVersionNorm payload=$payloadVersionNorm expected=$expectedVersion"

# C3：构建溯源——build-manifest-<version>.json 必须存在且安装包哈希一致，
# build_source_commit 随更新清单一起发布（发布产物可追溯到源码提交）。
$manifestPath = Join-Path $dist "build-manifest-$expectedVersion.json"
if (-not (Test-Path -LiteralPath $manifestPath -PathType Leaf)) {
    throw "缺少构建溯源清单：$manifestPath（由 installer/build_release.ps1 生成）"
}
$buildManifest = Get-Content -LiteralPath $manifestPath -Raw -Encoding UTF8 | ConvertFrom-Json
if ([string]::IsNullOrWhiteSpace($buildManifest.build_source_commit)) {
    throw "构建溯源清单缺少 build_source_commit：$manifestPath"
}
$setupHash = (Get-FileHash -LiteralPath $setup.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
if ($setupHash -ne ([string]$buildManifest.sha256).ToLowerInvariant()) {
    throw "安装包哈希与构建溯源清单不一致：清单=$($buildManifest.sha256)，实际=$setupHash（安装包可能被替换，拒绝发布）"
}
Write-Output "build manifest: commit=$($buildManifest.build_source_commit) sha256=$($buildManifest.sha256)"

# C3：验证 NSIS 归档内实际内嵌的 Shisui.exe 与 payload 主程序一致
# （不能只信任 dist\Shisui\ 目录——归档内嵌文件才真正进入用户机器）。
$sevenZip = Get-Command 7z.exe -ErrorAction SilentlyContinue
if (-not $sevenZip) {
    $sevenZipExe = "C:\Program Files\7-Zip\7z.exe"
    if (Test-Path -LiteralPath $sevenZipExe -PathType Leaf) {
        $sevenZip = @{ Source = $sevenZipExe }
    }
}
if (-not $sevenZip) {
    throw "未找到 7z.exe（7-Zip）。发布前必须解包验证安装包内嵌的 Shisui.exe。"
}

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

    # C3：解包 NSIS 归档，比对内嵌 Shisui.exe 的哈希与 dist payload 主程序一致。
    $extractDir = Join-Path $tempRoot "nsis-extract"
    & $sevenZip.Source e -y "-o$extractDir" $setup.FullName "Shisui.exe" | Out-Null
    if ($LASTEXITCODE -ne 0) {
        throw "安装包解包失败（7z exit $LASTEXITCODE），无法验证内嵌主程序"
    }
    $embeddedExe = Join-Path $extractDir "Shisui.exe"
    if (-not (Test-Path -LiteralPath $embeddedExe -PathType Leaf)) {
        throw "安装包内未找到 Shisui.exe（解包目录：$extractDir）"
    }
    $embeddedVersion = (Get-Item -LiteralPath $embeddedExe).VersionInfo.FileVersion
    $embeddedVersionNorm = Get-NormalizedVersion $embeddedVersion
    if (-not $embeddedVersionNorm -or $embeddedVersionNorm -ne $expectedVersion) {
        throw "安装包内嵌 Shisui.exe FileVersion（$embeddedVersion）与 Cargo.toml（$expectedVersion）不一致"
    }
    $embeddedHash = (Get-FileHash -LiteralPath $embeddedExe -Algorithm SHA256).Hash.ToLowerInvariant()
    $payloadExeHash = (Get-FileHash -LiteralPath $payloadExe -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($embeddedHash -ne $payloadExeHash) {
        throw "安装包内嵌 Shisui.exe 与 payload 主程序哈希不一致：内嵌=$embeddedHash，payload=$payloadExeHash"
    }
    Write-Output "embedded exe check: sha256=$embeddedHash version=$embeddedVersionNorm"

    $hash = $setupHash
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
    # C3：任一步失败保留旧发布——复制/打标/写清单全部收进一个事务块：
    # latest.json 最后一步原子移动；中间失败时回滚本次新增的安装包副本，
    # 旧 latest.json 仍然有效（同版本重发失败也不会留下半套状态）。
    $updatesSetup = Join-Path $updates $setup.Name
    $setupExistedBefore = Test-Path -LiteralPath $updatesSetup -PathType Leaf
    $stagedLatest = Join-Path $updates ("latest.json.staging-" + [guid]::NewGuid().ToString("N"))
    try {
        Copy-Item -LiteralPath $setup.FullName -Destination $updatesSetup -Force
        & icacls.exe $updatesSetup /setintegritylevel Medium | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "设置更新包完整性标签失败：$updatesSetup" }

        $manifest = [ordered]@{
            version = $version
            file = $setup.Name
            sha256 = $hash
            notes = $Notes
            signature = $signatureHex
            build_source_commit = [string]$buildManifest.build_source_commit
        }
        $json = $manifest | ConvertTo-Json
        $utf8 = New-Object System.Text.UTF8Encoding($false)
        [IO.File]::WriteAllText($stagedLatest, $json, $utf8)
        Move-Item -LiteralPath $stagedLatest -Destination (Join-Path $updates "latest.json") -Force
    } catch {
        Remove-Item -LiteralPath $stagedLatest -Force -ErrorAction SilentlyContinue
        if (-not $setupExistedBefore) {
            Remove-Item -LiteralPath $updatesSetup -Force -ErrorAction SilentlyContinue
        }
        throw
    }
    Write-Output "published v$version -> $updates"
}
finally {
    if ($tempRoot -and (Test-Path -LiteralPath $tempRoot)) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction SilentlyContinue
    }
}