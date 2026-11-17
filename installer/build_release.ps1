[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"

$installerDir = $PSScriptRoot
$root = Split-Path -Parent $installerDir
$distDir = Join-Path $root "dist"
$stageDir = Join-Path $distDir "Shisui.staging"
$payloadDir = Join-Path $distDir "Shisui"
$srcTauri = Join-Path $root "src-tauri"
$updatePubKey = Join-Path $srcTauri "update_signing_pub.hex"
$targetExe = Join-Path $srcTauri "target\release\shisui.exe"
$ocrSource = Join-Path $root "assets\ocr"
$noticesSource = Join-Path $root "THIRD_PARTY_NOTICES.md"
$makensis = "C:\Program Files (x86)\NSIS\makensis.exe"

function Remove-SetupArtifacts {
    if (Test-Path -LiteralPath $distDir) {
        Get-ChildItem -LiteralPath $distDir -Filter "Shisui-Setup-*.exe" -File -ErrorAction SilentlyContinue |
            Remove-Item -Force -ErrorAction SilentlyContinue
    }
}

function Get-Sha256([string]$Path) {
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

try {
    if (-not (Test-Path -LiteralPath $distDir)) {
        New-Item -ItemType Directory -Force -Path $distDir | Out-Null
    }
    Remove-SetupArtifacts
    if (Test-Path -LiteralPath $stageDir) {
        Remove-Item -LiteralPath $stageDir -Recurse -Force
    }

    $cargoToml = Join-Path $srcTauri "Cargo.toml"
    if (-not (Test-Path -LiteralPath $cargoToml)) {
        throw "找不到 Cargo.toml：$cargoToml"
    }
    $cargoText = Get-Content -LiteralPath $cargoToml -Raw -Encoding UTF8
    $cargoMatch = [regex]::Match($cargoText, '(?m)^\s*version\s*=\s*"([^"]+)"\s*$')
    if (-not $cargoMatch.Success) {
        throw "无法从 src-tauri/Cargo.toml 读取 [package] version"
    }
    $version = $cargoMatch.Groups[1].Value

    $partsMatch = [regex]::Match($version, '^(\d+)\.(\d+)\.(\d+)$')
    if (-not $partsMatch.Success) {
        throw "Cargo 版本 '$version' 必须是三段数字（如 1.2.1），才能生成 NSIS 四段版本"
    }
    $parts = @(
        [int]$partsMatch.Groups[1].Value,
        [int]$partsMatch.Groups[2].Value,
        [int]$partsMatch.Groups[3].Value
    )
    foreach ($p in $parts) {
        if ($p -lt 0 -or $p -gt 65535) {
            throw "Cargo 版本 '$version' 的数字段超出 NSIS 允许范围 0-65535"
        }
    }
    $version4 = "$($parts[0]).$($parts[1]).$($parts[2]).0"
    $setupPath = Join-Path $distDir "Shisui-Setup-$version.exe"
    $tempSetupName = "Shisui-Setup-$version.building.exe"
    $tempSetupPath = Join-Path $distDir $tempSetupName

    Write-Output "== Shisui release build =="
    Write-Output "Cargo version: $version"
    Write-Output "VIProductVersion: $version4"

    & (Join-Path $installerDir "check_versions.ps1")

    if (-not (Test-Path -LiteralPath $updatePubKey -PathType Leaf)) {
        throw "缺少更新签名公钥：$updatePubKey。请先运行 installer/init_update_signing.ps1 生成密钥。"
    }
    $updatePubKeyText = (Get-Content -LiteralPath $updatePubKey -Raw -Encoding UTF8).Trim()
    if ($updatePubKeyText -notmatch '^[0-9a-f]{64}$') {
        throw "更新签名公钥格式无效（应为 64 位小写十六进制）：$updatePubKey。请先运行 installer/init_update_signing.ps1。"
    }
    Write-Output "Update signing public key: OK"

    Write-Output "== cargo build --release --offline =="
    Push-Location $srcTauri
    try {
        & cargo build --release --offline
        $cargoExit = $LASTEXITCODE
    } finally {
        Pop-Location
    }
    if ($cargoExit -ne 0) {
        throw "cargo build --release --offline 失败（exit $cargoExit）"
    }
    if (-not (Test-Path -LiteralPath $targetExe -PathType Leaf)) {
        throw "未找到 release 产物：$targetExe"
    }

    $readmeSource = Join-Path $installerDir "payload\README.txt"
    $dailySource = Join-Path $installerDir "payload\daily_report.cmd"
    foreach ($path in @($readmeSource, $dailySource, $noticesSource, $makensis)) {
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
            throw "缺少发布所需文件：$path"
        }
    }
    if (-not (Test-Path -LiteralPath $ocrSource -PathType Container)) {
        throw "缺少 OCR 资产目录：$ocrSource"
    }

    New-Item -ItemType Directory -Force -Path $stageDir | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $stageDir "assets") | Out-Null

    Copy-Item -LiteralPath $targetExe -Destination (Join-Path $stageDir "Shisui.exe") -Force
    $targetHash = Get-Sha256 $targetExe
    $payloadHash = Get-Sha256 (Join-Path $stageDir "Shisui.exe")
    if ($targetHash -ne $payloadHash) {
        throw "dist exe 与 target/release exe 哈希不一致"
    }

    $ocrDest = Join-Path $stageDir "assets\ocr"
    Copy-Item -LiteralPath $ocrSource -Destination $ocrDest -Recurse -Force

    $requiredAssets = @(
        "onnxruntime.dll",
        "ch_PP-OCRv4_det_infer.onnx",
        "ch_PP-OCRv4_rec_infer.onnx",
        "ppocr_keys_v1.txt"
    )
    foreach ($name in $requiredAssets) {
        if (-not (Test-Path -LiteralPath (Join-Path $ocrDest $name) -PathType Leaf)) {
            throw "OCR 资产缺失：assets\ocr\$name"
        }
    }
    $sourceFiles = @(Get-ChildItem -LiteralPath $ocrSource -Recurse -File)
    if ($sourceFiles.Count -eq 0) {
        throw "assets/ocr 为空"
    }
    foreach ($file in $sourceFiles) {
        $relative = $file.FullName.Substring($ocrSource.Length + 1)
        $dest = Join-Path $ocrDest $relative
        if (-not (Test-Path -LiteralPath $dest -PathType Leaf)) {
            throw "OCR 资产未完整复制：$relative"
        }
        if ((Get-Sha256 $file.FullName) -ne (Get-Sha256 $dest)) {
            throw "OCR 资产哈希不一致：$relative"
        }
    }

    Copy-Item -LiteralPath $readmeSource -Destination (Join-Path $stageDir "README.txt") -Force
    Copy-Item -LiteralPath $dailySource -Destination (Join-Path $stageDir "daily_report.cmd") -Force
    Copy-Item -LiteralPath $noticesSource -Destination (Join-Path $stageDir "THIRD_PARTY_NOTICES.md") -Force

    if (Test-Path -LiteralPath $payloadDir) {
        Remove-Item -LiteralPath $payloadDir -Recurse -Force
    }
    Move-Item -LiteralPath $stageDir -Destination $payloadDir
    # 防止从低完整性上下文构建出的 payload/setup 无法写入正常安装目录
    & icacls.exe $payloadDir /setintegritylevel Medium /T /C | Out-Null
    & icacls.exe $distDir /setintegritylevel Medium | Out-Null

    Write-Output "== NSIS =="
    Push-Location $installerDir
    try {
        & $makensis "/DPRODUCT_VERSION=$version" "/DPRODUCT_VERSION4=$version4" "/DPRODUCT_OUTFILE=..\dist\$tempSetupName" "setup.nsi"
        $nsisExit = $LASTEXITCODE
    } finally {
        Pop-Location
    }
    if ($nsisExit -ne 0) {
        throw "makensis 失败（exit $nsisExit）"
    }

    if (-not (Test-Path -LiteralPath $tempSetupPath -PathType Leaf)) {
        throw "未生成临时安装包：$tempSetupPath"
    }
    Move-Item -LiteralPath $tempSetupPath -Destination $setupPath -Force
    if (-not (Test-Path -LiteralPath $setupPath -PathType Leaf)) {
        throw "未生成预期安装包：$setupPath"
    }
    & icacls.exe $setupPath /setintegritylevel Medium | Out-Null
    if ($LASTEXITCODE -ne 0) {
        throw "设置安装包完整性标签失败：$setupPath"
    }

    $setupHash = Get-Sha256 $setupPath
    $setupSize = (Get-Item -LiteralPath $setupPath).Length
    $payloadExeHash = Get-Sha256 (Join-Path $payloadDir "Shisui.exe")

    Write-Output ""
    Write-Output "RELEASE_OK"
    Write-Output "TARGET_EXE=$targetExe"
    Write-Output "TARGET_SHA256=$targetHash"
    Write-Output "PAYLOAD_EXE=$payloadDir\Shisui.exe"
    Write-Output "PAYLOAD_SHA256=$payloadExeHash"
    Write-Output "OCR_FILES=$($sourceFiles.Count)"
    Write-Output "SETUP_FILE=$setupPath"
    Write-Output "SETUP_SIZE=$setupSize"
    Write-Output "SETUP_SHA256=$setupHash"
}
catch {
    Write-Output "RELEASE_FAILED: $($_.Exception.Message)"
    Remove-SetupArtifacts
    if (Test-Path -LiteralPath $stageDir) {
        Remove-Item -LiteralPath $stageDir -Recurse -Force -ErrorAction SilentlyContinue
    }
    exit 1
}
