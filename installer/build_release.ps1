[CmdletBinding()]
param(
    # 测试/发布可指定其他 dist 目录（隔离验证用）；默认仍为仓库 dist。
    [string]$DistDir = "",
    # 测试钩子：在指定阶段成功完成后人为抛错，用于验证失败不删除旧安装包。
    # prereq = 预检之后；cargo = cargo build 之后；nsis = makensis 之后。
    [ValidateSet("", "prereq", "cargo", "nsis")]
    [string]$FailStage = ""
)

$ErrorActionPreference = "Stop"

$installerDir = $PSScriptRoot
$root = Split-Path -Parent $installerDir
$distDir = if ([string]::IsNullOrWhiteSpace($DistDir)) { Join-Path $root "dist" } else { $DistDir }
$stageDir = Join-Path $distDir "Shisui.staging"
$payloadDir = Join-Path $distDir "Shisui"
$srcTauri = Join-Path $root "src-tauri"
$updatePubKey = Join-Path $srcTauri "update_signing_pub.hex"
$targetExe = Join-Path $srcTauri "target\release\shisui.exe"
$ocrSource = Join-Path $root "assets\ocr"
$noticesSource = Join-Path $root "THIRD_PARTY_NOTICES.md"
$licensesSource = Join-Path $root "licenses"
$makensis = "C:\Program Files (x86)\NSIS\makensis.exe"

function Get-Sha256([string]$Path) {
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

# C4：递归/清理只允许作用于预期目录内。传入的路径必须解析后位于 $distDir 之下，
# 否则立即抛错，防止误删用户目录。
function Assert-InsideDist([string]$Path, [string]$What) {
    if ([string]::IsNullOrWhiteSpace($Path)) {
        throw "$What 路径为空"
    }
    if (-not (Test-Path -LiteralPath $Path)) {
        return
    }
    $resolved = (Resolve-Path -LiteralPath $Path).Path
    $distResolved = if (Test-Path -LiteralPath $distDir) {
        (Resolve-Path -LiteralPath $distDir).Path
    } else {
        $distDir
    }
    if (-not $resolved.StartsWith($distResolved, [System.StringComparison]::OrdinalIgnoreCase)) {
        throw "$What 路径不在 dist 目录内，拒绝递归操作：$resolved（dist=$distResolved）"
    }
}

function Remove-SetupArtifacts {
    # C4：只清理本次构建的临时产物（*.building.exe）；此前有效安装包一律保留。
    if (Test-Path -LiteralPath $distDir) {
        Get-ChildItem -LiteralPath $distDir -Filter "*.building.exe" -File -ErrorAction SilentlyContinue |
            Remove-Item -Force -ErrorAction SilentlyContinue
    }
}

try {
    if (-not (Test-Path -LiteralPath $distDir)) {
        New-Item -ItemType Directory -Force -Path $distDir | Out-Null
    }
    Remove-SetupArtifacts
    Assert-InsideDist $stageDir "staging"
    Assert-InsideDist $payloadDir "payload"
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
    Write-Output "dist: $distDir"

    & (Join-Path $installerDir "check_versions.ps1")

    if (-not (Test-Path -LiteralPath $updatePubKey -PathType Leaf)) {
        throw "缺少更新签名公钥：$updatePubKey。请先运行 installer/init_update_signing.ps1 生成密钥。"
    }
    $updatePubKeyText = (Get-Content -LiteralPath $updatePubKey -Raw -Encoding UTF8).Trim()
    if ($updatePubKeyText -notmatch '^[0-9a-f]{64}$') {
        throw "更新签名公钥格式无效（应为 64 位小写十六进制）：$updatePubKey。请先运行 installer/init_update_signing.ps1。"
    }
    Write-Output "Update signing public key: OK"

    if ($FailStage -eq "prereq") {
        throw "（测试钩子）FailStage=prereq：模拟预检失败，旧安装包必须保留。"
    }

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
    if ($FailStage -eq "cargo") {
        throw "（测试钩子）FailStage=cargo：模拟 cargo 成功后构建失败，旧安装包必须保留。"
    }
    if (-not (Test-Path -LiteralPath $targetExe -PathType Leaf)) {
        throw "未找到 release 产物：$targetExe"
    }

    $readmeSource = Join-Path $installerDir "payload\README.txt"
    $dailySource = Join-Path $installerDir "payload\daily_report.cmd"
    $taskMigrateSource = Join-Path $installerDir "task_migrate.ps1"
    foreach ($path in @($readmeSource, $dailySource, $noticesSource, $licensesSource, $taskMigrateSource, $makensis)) {
        if (-not (Test-Path -LiteralPath $path -PathType Leaf) -and -not (Test-Path -LiteralPath $path -PathType Container)) {
            throw "缺少发布所需文件：$path"
        }
    }
    if (-not (Test-Path -LiteralPath $ocrSource -PathType Container)) {
        throw "缺少 OCR 资产目录：$ocrSource"
    }
    if (-not (Test-Path -LiteralPath $licensesSource -PathType Container)) {
        throw "缺少 licenses 目录：$licensesSource"
    }

    New-Item -ItemType Directory -Force -Path $stageDir | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $stageDir "assets") | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $stageDir "licenses") | Out-Null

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

    # ---------- C1：第三方许可证资料入包 ----------
    Copy-Item -Path (Join-Path $licensesSource "*") -Destination (Join-Path $stageDir "licenses") -Recurse -Force
    foreach ($requiredLicense in @("APACHE-2.0.txt", "MIT.txt", "ONNX-Runtime-LICENSE.txt", "ECharts-NOTICE.txt")) {
        if (-not (Test-Path -LiteralPath (Join-Path $stageDir "licenses\$requiredLicense") -PathType Leaf)) {
            throw "缺少随包许可证正文：licenses\$requiredLicense"
        }
    }

    # 枚举进入产物的 crate，逐个复制 registry checkout 里的 LICENSE/COPYRIGHT/NOTICE 原文。
    Write-Output "== collect crate licenses =="
    Push-Location $srcTauri
    try {
        & cargo metadata --format-version 1 | Out-File -LiteralPath (Join-Path $stageDir "cargo-metadata.json") -Encoding UTF8
        if ($LASTEXITCODE -ne 0) {
            throw "cargo metadata 失败（exit $LASTEXITCODE）"
        }
    } finally {
        Pop-Location
    }
    $metaText = (Get-Content -LiteralPath (Join-Path $stageDir "cargo-metadata.json") -Raw -Encoding UTF8) -replace '^\xEF\xBB\xBF', ''
    $meta = $metaText | ConvertFrom-Json
    $nodeIds = @{}
    foreach ($node in $meta.resolve.nodes) {
        $nodeIds[$node.id] = $true
    }
    $cratesDir = Join-Path $stageDir "licenses\crates"
    New-Item -ItemType Directory -Force -Path $cratesDir | Out-Null
    $indexLines = New-Object System.Collections.Generic.List[string]
    $indexLines.Add("拾穗随包分发的 Rust crate 许可证清单")
    $indexLines.Add("生成时间：$(Get-Date -Format o)；来源：cargo metadata（本机 Cargo.lock / registry checkout）。")
    $indexLines.Add("每个 crate 的许可证原文位于 licenses\crates\<crate>-<version>\；")
    $indexLines.Add("registry checkout 缺少 LICENSE 文件的 crate 在此列出，请以 crates.io 对应版本页的许可证为准。")
    $indexLines.Add("")
    $indexLines.Add("name`tversion`tlicense`tlicense_files")
    $copied = 0
    $noLicense = 0
    foreach ($pkg in $meta.packages) {
        if ($pkg.name -eq "shisui") { continue }
        if (-not $nodeIds.ContainsKey($pkg.id)) { continue }
        $crateDirName = "$($pkg.name)-$($pkg.version)"
        $crateDest = Join-Path $cratesDir $crateDirName
        New-Item -ItemType Directory -Force -Path $crateDest | Out-Null
        $srcDir = Split-Path -Parent $pkg.manifest_path
        $copiedFiles = New-Object System.Collections.Generic.List[string]
        if (Test-Path -LiteralPath $srcDir -PathType Container) {
            foreach ($f in @(Get-ChildItem -LiteralPath $srcDir -File)) {
                $upper = $f.Name.ToUpperInvariant()
                if ($upper.StartsWith("LICENSE") -or $upper.StartsWith("COPYRIGHT") -or $upper.StartsWith("NOTICE") -or $upper.StartsWith("UNLICENSE")) {
                    Copy-Item -LiteralPath $f.FullName -Destination (Join-Path $crateDest $f.Name) -Force
                    $copiedFiles.Add($f.Name)
                }
            }
        }
        if ($copiedFiles.Count -gt 0) {
            $copied++
        } else {
            $noLicense++
        }
        $licenseText = if ($pkg.license) { $pkg.license } else { "未知（请查 crates.io）" }
        $indexLines.Add("$($pkg.name)`t$($pkg.version)`t$licenseText`t$((($copiedFiles | Sort-Object) -join '; '))")
    }
    $indexLines.Add("")
    $indexLines.Add("总计：$($copied + $noLicense) 个 crate；$copied 个随包附有许可证原文副本；$noLicense 个 checkout 内无 LICENSE 文件（见上，按 crates.io 许可证页）。")
    [IO.File]::WriteAllLines((Join-Path $cratesDir "CARGO-DEPENDENCIES.txt"), $indexLines)
    Write-Output "crate licenses: copied=$copied no_license_file=$noLicense"
    Remove-Item -LiteralPath (Join-Path $stageDir "cargo-metadata.json") -Force

    Copy-Item -LiteralPath $readmeSource -Destination (Join-Path $stageDir "README.txt") -Force
    Copy-Item -LiteralPath $dailySource -Destination (Join-Path $stageDir "daily_report.cmd") -Force
    Copy-Item -LiteralPath $noticesSource -Destination (Join-Path $stageDir "THIRD_PARTY_NOTICES.md") -Force
    Copy-Item -LiteralPath $taskMigrateSource -Destination (Join-Path $stageDir "task_migrate.ps1") -Force

    # payload 是每次构建重新生成的当前版本 staging（NSIS 从这里读取文件）；
    # 受保护的“历史有效安装包”是 dist 下的 Shisui-Setup-*.exe，失败路径不会删除它们。
    Assert-InsideDist $payloadDir "payload(replace)"
    if (Test-Path -LiteralPath $payloadDir) {
        Remove-Item -LiteralPath $payloadDir -Recurse -Force
    }
    Move-Item -LiteralPath $stageDir -Destination $payloadDir -Force
    # 防止从低完整性上下文构建出的 payload/setup 无法写入正常安装目录
    Assert-InsideDist $payloadDir "payload(icacls)"
    Assert-InsideDist $distDir "dist(icacls)"
    & icacls.exe $payloadDir /setintegritylevel Medium /T /C | Out-Null
    & icacls.exe $distDir /setintegritylevel Medium | Out-Null

    Write-Output "== NSIS =="
    Push-Location $installerDir
    try {
        # OUTFILE 与 payload 目录都用绝对路径传入：支持 -DistDir 隔离构建时，
        # NSIS 仍读取本次构建的 payload（而不是仓库默认 dist）。
        & $makensis "/DPRODUCT_VERSION=$version" "/DPRODUCT_VERSION4=$version4" `
            "/DPRODUCT_OUTFILE=$tempSetupPath" `
            "/DPRODUCT_PAYLOAD_DIR=$payloadDir" `
            "setup.nsi"
        $nsisExit = $LASTEXITCODE
    } finally {
        Pop-Location
    }
    if ($nsisExit -ne 0) {
        throw "makensis 失败（exit $nsisExit）"
    }
    if ($FailStage -eq "nsis") {
        throw "（测试钩子）FailStage=nsis：模拟 NSIS 成功后构建失败，旧安装包必须保留。"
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
    $installerVersion = (Get-Item -LiteralPath $setupPath).VersionInfo.FileVersion
    $payloadVersion = (Get-Item -LiteralPath (Join-Path $payloadDir "Shisui.exe")).VersionInfo.FileVersion
    Write-Output ""
    Write-Output "RELEASE_OK"
    Write-Output "BUILD_VERSION=$version"
    Write-Output "TARGET_EXE=$targetExe"
    Write-Output "TARGET_SHA256=$targetHash"
    Write-Output "PAYLOAD_EXE=$payloadDir\Shisui.exe"
    Write-Output "PAYLOAD_SHA256=$payloadExeHash"
    Write-Output "PAYLOAD_VERSION=$payloadVersion"
    Write-Output "INSTALLER_VERSION=$installerVersion"
    Write-Output "OCR_FILES=$($sourceFiles.Count)"
    Write-Output "LICENSE_CRATES=$copied"
    Write-Output "LICENSE_NO_FILE=$noLicense"
    Write-Output "SETUP_FILE=$setupPath"
    Write-Output "SETUP_SIZE=$setupSize"
    Write-Output "SETUP_SHA256=$setupHash"
}
catch {
    Write-Output "RELEASE_FAILED: $($_.Exception.Message)"
    # C4：失败只清理本次临时产物（*.building.exe / staging）。
    # 旧安装包（其他版本/已验证版本）一律保留。
    Remove-SetupArtifacts
    Assert-InsideDist $stageDir "staging(cleanup)"
    if (Test-Path -LiteralPath $stageDir) {
        Remove-Item -LiteralPath $stageDir -Recurse -Force -ErrorAction SilentlyContinue
    }
    exit 1
}
