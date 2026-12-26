[CmdletBinding()]
param(
    [string]$DistDir = "",
    [ValidateSet("", "prereq", "cargo", "nsis", "tag", "manifest", "switch")]
    [string]$FailStage = "",
    [ValidateSet("", "setup", "manifest", "payload")]
    [string]$RestoreFail = "",
    [switch]$AllowDirty
)

$ErrorActionPreference = "Stop"
$installerDir = $PSScriptRoot
$root = Split-Path -Parent $installerDir
. (Join-Path $installerDir "release_common.ps1")
$distDir = Resolve-ReleaseDist $(if ([string]::IsNullOrWhiteSpace($DistDir)) { Join-Path $root "dist" } else { $DistDir })
$stageDir = Join-Path $distDir "Shisui.staging"
$payloadDir = Join-Path $distDir "Shisui"
$archiveCheckDir = Join-Path $distDir ".archive-check"
$srcTauri = Join-Path $root "src-tauri"
$updatePubKey = Join-Path $srcTauri "update_signing_pub.hex"
$targetExe = Join-Path $srcTauri "target\release\shisui.exe"
$targetHelper = Join-Path $srcTauri "target\release\shisui-setup-helper.exe"
$targetCli = Join-Path $srcTauri "target\release\shisui-cli.exe"
$agentSource = Join-Path $root "shisui-agent"
$ocrSource = Join-Path $root "assets\ocr"
$noticesSource = Join-Path $root "THIRD_PARTY_NOTICES.md"
$licensesSource = Join-Path $root "licenses"
$targetTriple = "x86_64-pc-windows-msvc"
$tempSetupPath = $null
$tempManifestPath = $null
$makensis = Find-ReleaseTool "makensis.exe" @("C:\Program Files (x86)\NSIS\makensis.exe", "C:\Program Files\NSIS\makensis.exe")
$sevenZip = Find-ReleaseTool "7z.exe" @("C:\Program Files\7-Zip\7z.exe", "C:\Program Files (x86)\7-Zip\7z.exe")

function Get-Sha256([string]$Path) {
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}
function Remove-InsideDist([string]$Path, [string]$What) {
    Assert-PathInside $distDir $Path $What
    if (Test-Path -LiteralPath $Path) { Remove-Item -LiteralPath $Path -Recurse -Force }
}
function Write-Utf8NoBom([string]$Path, [string]$Text) {
    [IO.File]::WriteAllText($Path, $Text, (New-Object System.Text.UTF8Encoding($false)))
}

try {
    if (-not (Test-Path -LiteralPath $distDir)) { New-Item -ItemType Directory -Force -Path $distDir | Out-Null }
    $source = Get-ReleaseSourceCommit $root -AllowDirty:$AllowDirty
    $sourceCommit = $source.commit
    $sourceClean = [bool]$source.clean

    $cargoToml = Join-Path $srcTauri "Cargo.toml"
    if (-not (Test-Path -LiteralPath $cargoToml)) { throw "找不到 Cargo.toml：$cargoToml" }
    $cargoText = Get-Content -LiteralPath $cargoToml -Raw -Encoding UTF8
    $cargoMatch = [regex]::Match($cargoText, '(?m)^\s*version\s*=\s*"([^"]+)"\s*$')
    if (-not $cargoMatch.Success) { throw "无法从 src-tauri/Cargo.toml 读取 [package] version" }
    $version = $cargoMatch.Groups[1].Value
    $partsMatch = [regex]::Match($version, '^(\d+)\.(\d+)\.(\d+)$')
    if (-not $partsMatch.Success) { throw "Cargo 版本 '$version' 必须是三段数字" }
    $parts = @([int]$partsMatch.Groups[1].Value, [int]$partsMatch.Groups[2].Value, [int]$partsMatch.Groups[3].Value)
    foreach ($p in $parts) { if ($p -lt 0 -or $p -gt 65535) { throw "Cargo 版本数字段超出 NSIS 范围 0-65535" } }

    # 1.3.10.1 式第四段：installer/version.4th（0 = 普通三段版；N = 同 patch 内
    # 的小步更新序号）。三段版本只随功能轮递增，微内容更新只动第四段。
    $fourth = "0"
    $fourthFile = Join-Path $installerDir "version.4th"
    if (Test-Path -LiteralPath $fourthFile -PathType Leaf) {
        $fourthRaw = (Get-Content -LiteralPath $fourthFile -Raw).Trim()
        if ($fourthRaw -notmatch '^(0|[1-9][0-9]*)$') { throw "installer/version.4th 必须是 0 或无前导零的正整数（当前 '$fourthRaw'）" }
        if ([int]$fourthRaw -gt 65535) { throw "installer/version.4th 超出 NSIS 范围 0-65535" }
        $fourth = $fourthRaw
    }
    $version4 = "$($parts[0]).$($parts[1]).$($parts[2]).$fourth"
    $versionFull = if ($fourth -eq "0") { $version } else { "$version.$fourth" }

    $setupPath = Join-Path $distDir "Shisui-Setup-$versionFull.exe"
    $tempSetupPath = Join-Path $distDir "Shisui-Setup-$versionFull.building.exe"
    $manifestPath = Join-Path $distDir "build-manifest-$versionFull.json"
    $tempManifestPath = Join-Path $distDir "build-manifest-$versionFull.json.staging"

    Write-Output "== Shisui release build =="
    Write-Output "Cargo version: $version"
    Write-Output "Package version: $versionFull"
    Write-Output "VIProductVersion: $version4"
    Write-Output "dist: $distDir"
    Write-Output "source_commit: $sourceCommit"
    Write-Output "source_clean: $sourceClean"
    & (Join-Path $installerDir "check_versions.ps1")

    if (-not (Test-Path -LiteralPath $updatePubKey -PathType Leaf)) { throw "缺少更新签名公钥：$updatePubKey" }
    $updatePubKeyText = (Get-Content -LiteralPath $updatePubKey -Raw -Encoding UTF8).Trim()
    if ($updatePubKeyText -notmatch '^[0-9a-f]{64}$') { throw "更新签名公钥格式无效：$updatePubKey" }
    if (-not $makensis) { throw "未找到 makensis.exe（NSIS）" }
    if (-not $sevenZip) { throw "未找到 7z.exe（7-Zip）；构建后必须解包核验归档" }
    Write-Output "Update signing public key: OK"

    if ($FailStage -eq "prereq") { throw "（测试钩子）FailStage=prereq：模拟预检失败，旧安装包与旧清单必须保留。" }

    Write-Output "== cargo build --release --offline --locked =="
    Push-Location $srcTauri
    try { & cargo build --release --offline --locked; $cargoExit = $LASTEXITCODE } finally { Pop-Location }
    if ($cargoExit -ne 0) { throw "cargo build --release --offline --locked 失败（exit $cargoExit）" }
    if ($FailStage -eq "cargo") { throw "（测试钩子）FailStage=cargo：模拟 cargo 成功后构建失败，旧包与旧清单必须保留。" }
    if (-not (Test-Path -LiteralPath $targetExe -PathType Leaf)) { throw "未找到 release 产物：$targetExe" }

    $readmeSource = Join-Path $installerDir "payload\README.txt"
    $dailySource = Join-Path $installerDir "payload\daily_report.cmd"
    foreach ($path in @($readmeSource, $dailySource, $noticesSource, $licensesSource, $targetHelper, $targetCli, $makensis)) {
        if (-not (Test-Path -LiteralPath $path)) { throw "缺少发布所需文件：$path" }
    }
    if (-not (Test-Path -LiteralPath $ocrSource -PathType Container)) { throw "缺少 OCR 资产目录：$ocrSource" }
    if (-not (Test-Path -LiteralPath $agentSource -PathType Container)) { throw "缺少独立 Agent 技能资产目录：$agentSource" }
    if (-not (Test-Path -LiteralPath $licensesSource -PathType Container)) { throw "缺少 licenses 目录：$licensesSource" }

    Remove-InsideDist $stageDir "staging"
    Remove-InsideDist $archiveCheckDir "archive-check"
    New-Item -ItemType Directory -Force -Path $stageDir | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $stageDir "assets") | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $stageDir "licenses") | Out-Null

    Copy-Item -LiteralPath $targetExe -Destination (Join-Path $stageDir "Shisui.exe") -Force
    Copy-Item -LiteralPath $targetHelper -Destination (Join-Path $stageDir "shisui-setup-helper.exe") -Force
    Copy-Item -LiteralPath $targetCli -Destination (Join-Path $stageDir "shisui-cli.exe") -Force
    Copy-Item -LiteralPath $agentSource -Destination (Join-Path $stageDir "agent") -Recurse -Force
    $requiredAgentFiles = @(
        "README.md",
        "skills\daily-report\SKILL.md",
        "skills\blindspot-audit\SKILL.md",
        "skills\advisor-chat\SKILL.md",
        "styles\lidaxiao-value.md",
        "styles\beginner-mentor.md",
        "styles\balanced-defense.md",
        "styles\macro-cycle.md"
    )
    foreach ($relAgent in $requiredAgentFiles) {
        $agentFile = Join-Path $stageDir ("agent\" + $relAgent)
        if (-not (Test-Path -LiteralPath $agentFile -PathType Leaf)) { throw "独立 Agent 技能资产缺失：agent\$relAgent" }
    }
    $targetHash = Get-Sha256 $targetExe
    $helperHash = Get-Sha256 $targetHelper
    $cliHash = Get-Sha256 $targetCli
    $payloadHash = Get-Sha256 (Join-Path $stageDir "Shisui.exe")
    if ($targetHash -ne $payloadHash) { throw "dist exe 与 target/release exe 哈希不一致" }
    if ($helperHash -ne (Get-Sha256 (Join-Path $stageDir "shisui-setup-helper.exe"))) { throw "原生 helper 与 target/release helper 哈希不一致" }
    if ($cliHash -ne (Get-Sha256 (Join-Path $stageDir "shisui-cli.exe"))) { throw "独立 CLI/MCP 与 target/release shisui-cli.exe 哈希不一致" }

    $ocrDest = Join-Path $stageDir "assets\ocr"
    Copy-Item -LiteralPath $ocrSource -Destination $ocrDest -Recurse -Force
    $requiredAssets = @("onnxruntime.dll", "ch_PP-OCRv4_det_infer.onnx", "ch_PP-OCRv4_rec_infer.onnx", "ppocr_keys_v1.txt")
    foreach ($name in $requiredAssets) {
        if (-not (Test-Path -LiteralPath (Join-Path $ocrDest $name) -PathType Leaf)) { throw "OCR 资产缺失：assets\ocr\$name" }
    }
    $sourceFiles = @(Get-ChildItem -LiteralPath $ocrSource -Recurse -File)
    if ($sourceFiles.Count -eq 0) { throw "assets/ocr 为空" }
    foreach ($file in $sourceFiles) {
        $relative = $file.FullName.Substring($ocrSource.Length + 1)
        $dest = Join-Path $ocrDest $relative
        if (-not (Test-Path -LiteralPath $dest -PathType Leaf)) { throw "OCR 资产未完整复制：$relative" }
        if ((Get-Sha256 $file.FullName) -ne (Get-Sha256 $dest)) { throw "OCR 资产哈希不一致：$relative" }
    }

    $echartsPath = Join-Path $root "src\vendor\echarts.min.js"
    if (-not (Test-Path -LiteralPath $echartsPath -PathType Leaf)) { throw "缺少随包图表库：$echartsPath" }
    $echartsText = Get-Content -LiteralPath $echartsPath -Raw -Encoding UTF8
    $echartsMatches = [regex]::Matches($echartsText, '\.version\s*=\s*"(\d+\.\d+\.\d+)"')
    if ($echartsMatches.Count -eq 0) { throw '无法提取 ECharts 导出主版本（.version="x.y.z"）' }
    $echartsVersion = $echartsMatches[$echartsMatches.Count - 1].Groups[1].Value
    $zrenderMatch = [regex]::Match($echartsText, 'dependencies\s*=\s*\{[^}]*zrender\s*:\s*"(\d+\.\d+\.\d+)"')
    if (-not $zrenderMatch.Success) { $zrenderMatch = [regex]::Match($echartsText, 'zrender\s*:\s*"(\d+\.\d+\.\d+)"') }
    if (-not $zrenderMatch.Success) { throw '无法提取内嵌 zrender 版本' }
    $zrenderVersion = $zrenderMatch.Groups[1].Value
    $echartsSha = Get-Sha256 $echartsPath
    $noticesText = Get-Content -LiteralPath $noticesSource -Raw -Encoding UTF8
    foreach ($needle in @("ECharts $echartsVersion", "zrender $zrenderVersion", "ECharts-LICENSE-$echartsVersion.txt", "zrender-LICENSE-$zrenderVersion.txt")) {
        if (-not $noticesText.Contains($needle)) { throw "THIRD_PARTY_NOTICES.md 未标注：$needle（实际 ECharts=$echartsVersion zrender=$zrenderVersion）" }
    }
    Write-Output "ECHARTS_VERSION=$echartsVersion"
    Write-Output "ZRENDER_VERSION=$zrenderVersion"
    Write-Output "ECHARTS_SHA256=$echartsSha"

    Copy-Item -Path (Join-Path $licensesSource "*") -Destination (Join-Path $stageDir "licenses") -Recurse -Force
    $requiredLicenses = @("APACHE-2.0.txt", "MIT.txt", "BSD-3-Clause.txt", "MPL-2.0.txt", "Zlib.txt", "ONNX-Runtime-LICENSE.txt", "ONNX-Runtime-ThirdPartyNotices.txt", "ECharts-LICENSE-$echartsVersion.txt", "ECharts-NOTICE.txt", "ECharts-LICENSE-d3.txt", "zrender-LICENSE-$zrenderVersion.txt")
    foreach ($requiredLicense in $requiredLicenses) {
        if (-not (Test-Path -LiteralPath (Join-Path $stageDir "licenses\$requiredLicense") -PathType Leaf)) { throw "缺少随包许可证正文：licenses\$requiredLicense" }
    }
    $licenseChecks = @{
        "licenses\ECharts-LICENSE-$echartsVersion.txt" = @("Apache License", "Version 2.0")
        "licenses\ECharts-NOTICE.txt" = @("Apache ECharts", "Copyright 2017-2024")
        "licenses\ECharts-LICENSE-d3.txt" = @("Mike Bostock", "Redistribution and use in source and binary forms")
        "licenses\zrender-LICENSE-$zrenderVersion.txt" = @("BSD 3-Clause", "Baidu Inc.")
    }
    foreach ($entry in $licenseChecks.GetEnumerator()) {
        $text = Get-Content -LiteralPath (Join-Path $stageDir $entry.Key) -Raw -Encoding UTF8
        foreach ($needle in $entry.Value) {
            if (-not $text.Contains($needle)) { throw "许可证正文缺少关键行：$($entry.Key) 需要 '$needle'" }
        }
    }

    Write-Output "== collect crate licenses (target $targetTriple) =="
    Push-Location $srcTauri
    try {
        & cargo metadata --format-version 1 --filter-platform $targetTriple --locked | Out-File -LiteralPath (Join-Path $stageDir "cargo-metadata.json") -Encoding UTF8
        if ($LASTEXITCODE -ne 0) { throw "cargo metadata 失败（exit $LASTEXITCODE）" }
    } finally { Pop-Location }
    $metaText = (Get-Content -LiteralPath (Join-Path $stageDir "cargo-metadata.json") -Raw -Encoding UTF8) -replace '^\xEF\xBB\xBF', ''
    $meta = $metaText | ConvertFrom-Json
    $nodes = @{}
    foreach ($node in $meta.resolve.nodes) { $nodes[$node.id] = $node }
    $rootId = $meta.resolve.root
    $shippedIds = New-Object 'System.Collections.Generic.HashSet[string]'
    [void]$shippedIds.Add($rootId)
    $queue = New-Object 'System.Collections.Generic.Queue[string]'
    [void]$queue.Enqueue($rootId)
    while ($queue.Count -gt 0) {
        $cur = $queue.Dequeue()
        $node = $nodes[$cur]
        if (-not $node) { continue }
        foreach ($dep in $node.deps) {
            foreach ($dk in $dep.dep_kinds) {
                if (-not $dk.kind) {
                    if (-not $shippedIds.Contains($dep.pkg)) { [void]$shippedIds.Add($dep.pkg); [void]$queue.Enqueue($dep.pkg) }
                    break
                }
            }
        }
    }

    $cratesDir = Join-Path $stageDir "licenses\crates"
    New-Item -ItemType Directory -Force -Path $cratesDir | Out-Null
    $indexLines = New-Object System.Collections.Generic.List[string]
    $indexLines.Add("拾穗随包分发的 Rust crate 许可证清单")
    $indexLines.Add("生成时间：$(Get-Date -Format o)；目标平台：$targetTriple；来源：cargo metadata（Cargo.lock / registry checkout）。")
    $indexLines.Add("随包 = 从 shisui 出发沿 normal 依赖边可达的 crate（许可证原文位于 licenses\crates\<crate>-<version>\）；")
    $indexLines.Add("仅构建 = 只出现在 dev/build 依赖边的 crate（单独列出，不随包分发）。")
    $indexLines.Add("优先复制上游 license_file 指向的文件，并识别 LICENCE / COPYING / COPYRIGHT / NOTICE / UNLICENSE 等文件名。")
    $indexLines.Add("")
    $indexLines.Add("[shipped]")
    $indexLines.Add(("name" + "	" + "version" + "	" + "license" + "	" + "license_files"))
    $copied = 0
    $declaredOnly = 0
    $buildOnly = 0
    $declaredOnlyLines = New-Object System.Collections.Generic.List[string]
    $buildOnlyLines = New-Object System.Collections.Generic.List[string]
    $licensePattern = '^(LICEN[CS]E|COPYING|COPYRIGHT|NOTICE|UNLICENSE)([.\-_].*)?$'
    foreach ($pkg in $meta.packages) {
        if ($pkg.name -eq "shisui") { continue }
        if (-not $nodes.ContainsKey($pkg.id)) { continue }
        $isShipped = $shippedIds.Contains($pkg.id) -and ($pkg.id -ne $rootId)
        $licenseText = if ($pkg.license) { $pkg.license } else { "" }
        if (-not $isShipped) {
            $buildOnly++
            $buildOnlyLines.Add(($pkg.name + "	" + $pkg.version + "	" + $licenseText))
            continue
        }
        $crateDirName = "$($pkg.name)-$($pkg.version)"
        $crateDest = Join-Path $cratesDir $crateDirName
        New-Item -ItemType Directory -Force -Path $crateDest | Out-Null
        $srcDir = Split-Path -Parent $pkg.manifest_path
        $copiedFiles = New-Object System.Collections.Generic.List[string]
        $seenSources = New-Object 'System.Collections.Generic.HashSet[string]'
        if (-not (Test-Path -LiteralPath $srcDir -PathType Container)) { throw "随包 crate $($pkg.name)-$($pkg.version) 的 registry checkout 缺失，构建阻断" }
        if (-not [string]::IsNullOrWhiteSpace([string]$pkg.license_file)) {
            $lf = Join-Path $srcDir ([string]$pkg.license_file)
            if (Test-Path -LiteralPath $lf -PathType Leaf) {
                [void]$seenSources.Add((Resolve-Path -LiteralPath $lf).Path)
                Copy-Item -LiteralPath $lf -Destination (Join-Path $crateDest (Split-Path -Leaf $lf)) -Force
                $copiedFiles.Add((Split-Path -Leaf $lf))
            }
        }
        foreach ($f in @(Get-ChildItem -LiteralPath $srcDir -File)) {
            if ($f.Name -match $licensePattern) {
                if ($seenSources.Add($f.FullName)) {
                    Copy-Item -LiteralPath $f.FullName -Destination (Join-Path $crateDest $f.Name) -Force
                    $copiedFiles.Add($f.Name)
                }
            }
        }
        $licensesSub = Join-Path $srcDir "LICENSES"
        if (Test-Path -LiteralPath $licensesSub -PathType Container) {
            foreach ($f in @(Get-ChildItem -LiteralPath $licensesSub -File -Recurse)) {
                if ($f.Name -match $licensePattern -or $f.Directory.Name -eq "LICENSES") {
                    if ($seenSources.Add($f.FullName)) {
                        $rel = $f.FullName.Substring($licensesSub.Length + 1).Replace('\', '-')
                        Copy-Item -LiteralPath $f.FullName -Destination (Join-Path $crateDest $rel) -Force
                        $copiedFiles.Add($rel)
                    }
                }
            }
        }
        if ($copiedFiles.Count -eq 0 -and [string]::IsNullOrWhiteSpace($licenseText)) { throw "随包 crate $($pkg.name)-$($pkg.version) 无许可证正文且无 license 声明，构建阻断" }
        if ($copiedFiles.Count -gt 0) { $copied++ } else {
            $declaredOnly++
            $declaredOnlyLines.Add(($pkg.name + "	" + $pkg.version + "	" + $licenseText + "	registry checkout 无许可证正文；仅 SPDX 声明，正文未随包（按 crates.io 对应版本许可证页核对）"))
        }
        $indexLines.Add(($pkg.name + "	" + $pkg.version + "	" + $licenseText + "	" + (($copiedFiles | Sort-Object) -join '; ')))
    }
    $indexLines.Add("")
    $indexLines.Add("[declared-only]")
    $indexLines.Add(("name" + "	" + "version" + "	" + "license" + "	" + "note"))
    foreach ($line in $declaredOnlyLines) { $indexLines.Add($line) }
    $indexLines.Add("")
    $indexLines.Add("[build-only]")
    $indexLines.Add(("name" + "	" + "version" + "	" + "license"))
    foreach ($line in $buildOnlyLines) { $indexLines.Add($line) }
    $indexLines.Add("")
    $indexLines.Add("总计：随包 $($copied + $declaredOnly) 个（$copied 个附许可证正文副本，$declaredOnly 个仅有 SPDX 声明、正文未随包）；仅构建 $buildOnly 个（不随包分发）。")
    Write-Utf8NoBom (Join-Path $cratesDir "CARGO-DEPENDENCIES.txt") ($indexLines -join [Environment]::NewLine)
    Write-Output "crate licenses: shipped=$($copied + $declaredOnly) copied=$copied declared_only=$declaredOnly build_only=$buildOnly"
    Remove-Item -LiteralPath (Join-Path $stageDir "cargo-metadata.json") -Force

    Copy-Item -LiteralPath $readmeSource -Destination (Join-Path $stageDir "README.txt") -Force
    Copy-Item -LiteralPath $dailySource -Destination (Join-Path $stageDir "daily_report.cmd") -Force
    Copy-Item -LiteralPath $noticesSource -Destination (Join-Path $stageDir "THIRD_PARTY_NOTICES.md") -Force

    $installedFiles = New-Object System.Collections.Generic.List[string]
    foreach ($f in @(Get-ChildItem -LiteralPath $stageDir -Recurse -File)) {
        $rel = $f.FullName.Substring($stageDir.Length + 1)
        if ($rel -in @("install-files.txt", "install-dirs.txt")) { continue }
        $installedFiles.Add($rel)
    }
    $installedFiles.Sort([System.StringComparer]::OrdinalIgnoreCase)
    if ($installedFiles.Count -eq 0) { throw "安装文件清单为空" }
    Write-Utf8NoBom (Join-Path $stageDir "install-files.txt") ($installedFiles -join [Environment]::NewLine)
    $installedDirs = New-Object System.Collections.Generic.List[string]
    foreach ($d in @(Get-ChildItem -LiteralPath $stageDir -Recurse -Directory)) {
        $installedDirs.Add($d.FullName.Substring($stageDir.Length + 1))
    }
    $sortedDirs = $installedDirs | Sort-Object @{ Expression = { ($_.Split('\')).Count } } -Descending
    Write-Utf8NoBom (Join-Path $stageDir "install-dirs.txt") (($sortedDirs | ForEach-Object { $_ }) -join [Environment]::NewLine)

    # 正式 payload 在整组校验完成前不动；NSIS 直接使用隔离暂存目录。
    Assert-PathInside $distDir $stageDir "payload(staging)"
    & icacls.exe $stageDir /setintegritylevel Medium /T /C | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "设置 staging 完整性标签失败：$stageDir" }
    & icacls.exe $distDir /setintegritylevel Medium | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "设置 dist 完整性标签失败：$distDir" }

    Write-Output "== NSIS =="
    $nsisArgs = @("/DPRODUCT_VERSION=$version", "/DPRODUCT_VERSION4=$version4", "/DPRODUCT_VERSION_FULL=$versionFull", "/DPRODUCT_OUTFILE=$tempSetupPath", "/DPRODUCT_PAYLOAD_DIR=$stageDir", "setup.nsi")
    Push-Location $installerDir
    try { & $makensis @nsisArgs; $nsisExit = $LASTEXITCODE } finally { Pop-Location }
    if ($nsisExit -ne 0) { throw "makensis 失败（exit $nsisExit）" }
    if ($FailStage -eq "nsis") { throw "（测试钩子）FailStage=nsis：模拟 NSIS 成功后构建失败，旧包与旧清单必须保留。" }
    if (-not (Test-Path -LiteralPath $tempSetupPath -PathType Leaf)) { throw "未生成临时安装包：$tempSetupPath" }

    $tempSetupHash = Get-Sha256 $tempSetupPath
    $tempSetupSize = (Get-Item -LiteralPath $tempSetupPath).Length
    $installerVersion = (Get-Item -LiteralPath $tempSetupPath).VersionInfo.FileVersion
    $payloadVersion = (Get-Item -LiteralPath (Join-Path $stageDir "Shisui.exe")).VersionInfo.FileVersion
    # 安装器 FileVersion = 恒四段（PRODUCT_VERSION4：1.3.11.0 / 1.3.10.1）；
    # payload 主程序 = Cargo 三段（tauri semver，1.3.10.1 包内的主程序就是 1.3.10）。
    if ($installerVersion -ne $version4) { throw "安装器版本元数据不一致：installer=$installerVersion expected=$version4" }
    if ($payloadVersion -ne $version) { throw "payload 主程序版本元数据不一致：payload=$payloadVersion expected=$version" }

    New-Item -ItemType Directory -Force -Path $archiveCheckDir | Out-Null
    & $sevenZip x -y "-o$archiveCheckDir" $tempSetupPath | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "安装包解包失败（7z exit $LASTEXITCODE）" }
    $archiveExe = Get-ChildItem -LiteralPath $archiveCheckDir -Recurse -File -Filter "Shisui.exe" | Select-Object -First 1
    if (-not $archiveExe) { throw "安装包归档内未找到 Shisui.exe" }
    $embeddedHash = Get-Sha256 $archiveExe.FullName
    $embeddedVersion = (Get-Item -LiteralPath $archiveExe.FullName).VersionInfo.FileVersion
    if ($embeddedHash -ne $payloadHash -or $embeddedVersion -ne $version) { throw "安装包内嵌主程序与 payload 不一致：hash=$embeddedHash version=$embeddedVersion" }
    & icacls.exe $archiveCheckDir /setintegritylevel Medium /T /C | Out-Null
    $verInfoTmp = Join-Path $archiveCheckDir "version-info.txt"
    try {
        $verProc = Start-Process -FilePath $archiveExe.FullName -ArgumentList @("--version-info", "`"$verInfoTmp`"") -Wait -PassThru -WindowStyle Hidden
        if ($verProc.ExitCode -ne 0 -or -not (Test-Path -LiteralPath $verInfoTmp -PathType Leaf)) {
            throw "安装包内嵌 Shisui.exe --version-info 失败（exit $($verProc.ExitCode)）"
        }
        $runtimeVerRaw = [IO.File]::ReadAllText($verInfoTmp, [Text.Encoding]::UTF8).Trim()
        $runtimeVer = if ($runtimeVerRaw.StartsWith("{")) { [string](($runtimeVerRaw | ConvertFrom-Json).version) } else { $runtimeVerRaw }
        if ($runtimeVer -ne $versionFull) {
            throw "安装包内嵌 Shisui.exe 运行版本与目标不一致：runtime=$runtimeVer expected=$versionFull"
        }
    } finally {
        Remove-Item -LiteralPath $verInfoTmp -Force -ErrorAction SilentlyContinue
    }
    $archiveHelper = Get-ChildItem -LiteralPath $archiveCheckDir -Recurse -File -Filter "shisui-setup-helper.exe" | Select-Object -First 1
    if (-not $archiveHelper) { throw "安装包归档内未找到 shisui-setup-helper.exe" }
    if ((Get-Sha256 $archiveHelper.FullName) -ne $helperHash) { throw "安装包内嵌原生 helper 与 payload 不一致" }
    $archiveCli = Get-ChildItem -LiteralPath $archiveCheckDir -Recurse -File -Filter "shisui-cli.exe" | Select-Object -First 1
    if (-not $archiveCli) { throw "安装包归档内未找到 shisui-cli.exe" }
    if ((Get-Sha256 $archiveCli.FullName) -ne $cliHash) { throw "安装包内嵌 shisui-cli.exe 与 payload 不一致" }
    foreach ($rel in $installedFiles) {
        $src = Join-Path $stageDir $rel
        $found = Join-Path $archiveCheckDir $rel
        if (-not (Test-Path -LiteralPath $found -PathType Leaf)) { throw "安装包归档缺少实际文件：$rel" }
        if ((Get-Sha256 $src) -ne (Get-Sha256 $found)) { throw "安装包归档内文件与 payload 正文不一致：$rel" }
    }
    $archiveLicenseCount = @(Get-ChildItem -LiteralPath $archiveCheckDir -Recurse -File | Where-Object { $_.FullName -match '\\licenses\\' }).Count
    # C2.4：直接从归档读取两份清单，确认 EOF 无换行时最后一项仍完整。
    $archiveFilesManifest = Join-Path $archiveCheckDir ".shisui-files"
    $archiveDirsManifest = Join-Path $archiveCheckDir ".shisui-dirs"
    if (-not (Test-Path -LiteralPath $archiveFilesManifest -PathType Leaf)) { throw "归档缺少 .shisui-files" }
    if (-not (Test-Path -LiteralPath $archiveDirsManifest -PathType Leaf)) { throw "归档缺少 .shisui-dirs" }
    $filesRaw = [IO.File]::ReadAllText($archiveFilesManifest, [Text.Encoding]::UTF8)
    $dirsRaw = [IO.File]::ReadAllText($archiveDirsManifest, [Text.Encoding]::UTF8)
    $archiveFiles = @($filesRaw.TrimEnd([char]13, [char]10) -split "`r?`n" | Where-Object { $_ -ne "" })
    $archiveDirs = @($dirsRaw.TrimEnd([char]13, [char]10) -split "`r?`n" | Where-Object { $_ -ne "" })
    if ($archiveFiles.Count -eq 0) { throw "归档 .shisui-files 为空" }
    if ($archiveDirs.Count -eq 0) { throw "归档 .shisui-dirs 为空" }
    $archiveFileSet = New-Object 'System.Collections.Generic.HashSet[string]' ([System.StringComparer]::OrdinalIgnoreCase)
    foreach ($item in $archiveFiles) { [void]$archiveFileSet.Add($item) }
    $archiveDirSet = New-Object 'System.Collections.Generic.HashSet[string]' ([System.StringComparer]::OrdinalIgnoreCase)
    foreach ($item in $archiveDirs) { [void]$archiveDirSet.Add($item) }
    if ($archiveFiles.Count -ne $installedFiles.Count -or -not $archiveFileSet.SetEquals($installedFiles)) {
        throw "归档 .shisui-files 与 payload install-files.txt 集合不一致（archive=$($archiveFiles.Count) expected=$($installedFiles.Count)）"
    }
    if ($archiveDirs.Count -ne $sortedDirs.Count -or -not $archiveDirSet.SetEquals([string[]]$sortedDirs)) {
        throw "归档 .shisui-dirs 与 payload install-dirs.txt 集合不一致（archive=$($archiveDirs.Count) expected=$($sortedDirs.Count)）"
    }
    foreach ($reqFile in @("Shisui.exe", "shisui-setup-helper.exe", "shisui-cli.exe", "THIRD_PARTY_NOTICES.md")) {
        if (-not $archiveFileSet.Contains($reqFile)) { throw "归档 .shisui-files 缺少必需项：$reqFile" }
    }
    foreach ($reqDir in @("agent", "assets", "licenses")) {
        if (-not $archiveDirSet.Contains($reqDir)) { throw "归档 .shisui-dirs 缺少必需项：$reqDir" }
    }
    $lastFile = $archiveFiles[-1]
    $lastDir = $archiveDirs[-1]
    Write-Output "ARCHIVE_MANIFEST_LAST=$lastFile|$lastDir"
    if ($filesRaw.EndsWith([char]10) -or $dirsRaw.EndsWith([char]10)) { Write-Output "ARCHIVE_MANIFEST_EOF=TRAILING_NEWLINE" } else { Write-Output "ARCHIVE_MANIFEST_EOF=NO_TRAILING_NEWLINE" }
    Write-Output "ARCHIVE_CHECK=OK"
    Write-Output "ARCHIVE_LICENSE_FILES=$archiveLicenseCount"
    Assert-PathInside $distDir $archiveCheckDir "archive-check(cleanup)"
    Remove-Item -LiteralPath $archiveCheckDir -Recurse -Force -ErrorAction SilentlyContinue

    if ($FailStage -eq "tag") { throw "（测试钩子）FailStage=tag：模拟安装包打标失败，旧包与旧清单必须保留。" }
    & icacls.exe $tempSetupPath /setintegritylevel Medium | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "设置安装包完整性标签失败：$tempSetupPath" }

    Push-Location $root
    try {
        $endCommit = (& git rev-parse HEAD 2>$null | Out-String).Trim()
        $endDirty = (& git status --porcelain 2>$null | Out-String).Trim()
    } finally { Pop-Location }
    if ($endCommit -ne $sourceCommit) { throw "构建期间源码提交发生漂移：start=$sourceCommit end=$endCommit" }
    if ($sourceClean -and -not [string]::IsNullOrWhiteSpace($endDirty)) { throw "构建期间工作树出现未提交修改：$endDirty" }

    $buildManifest = [ordered]@{
        version = $versionFull
        version_short = $version
        build_source_commit = $sourceCommit
        source_clean = $sourceClean
        built_at = (Get-Date -Format o)
        target_triple = $targetTriple
        target_exe_sha256 = $targetHash
        payload_exe_sha256 = $payloadHash
        helper_exe_sha256 = $helperHash
        cli_exe_sha256 = $cliHash
        setup_name = (Split-Path -Leaf $setupPath)
        sha256 = $tempSetupHash
        setup_size = $tempSetupSize
        echarts_version = $echartsVersion
        echarts_sha256 = $echartsSha
        zrender_version = $zrenderVersion
        license_shipped_crates = ($copied + $declaredOnly)
        license_copied = $copied
        license_declared_only = $declaredOnly
        license_build_only = $buildOnly
        archive_check = "OK"
    }
    Write-Utf8NoBom $tempManifestPath ($buildManifest | ConvertTo-Json)
    if ($FailStage -eq "manifest") { throw "（测试钩子）FailStage=manifest：模拟写清单失败，旧包与旧清单必须保留。" }

    Publish-BuildPair -TempSetup $tempSetupPath -FinalSetup $setupPath -TempManifest $tempManifestPath -FinalManifest $manifestPath -ExpectedSha256 $tempSetupHash -TempPayload $stageDir -FinalPayload $payloadDir -FailStage $FailStage -RestoreFail $RestoreFail

    $finalHash = Get-Sha256 $setupPath
    $finalManifest = Get-Content -LiteralPath $manifestPath -Raw -Encoding UTF8 | ConvertFrom-Json
    if ($finalHash -ne [string]$finalManifest.sha256 -or $finalHash -ne $tempSetupHash) { throw "最终安装包与清单哈希不匹配" }
    if ((Get-Item -LiteralPath $setupPath).Length -ne [int64]$finalManifest.setup_size) { throw "最终安装包字节数与清单不一致" }

    Write-Output ""
    Write-Output "RELEASE_OK"
    Write-Output "BUILD_VERSION=$versionFull"
    Write-Output "TARGET_EXE=$targetExe"
    Write-Output "TARGET_SHA256=$targetHash"
    Write-Output "PAYLOAD_EXE=$payloadDir\Shisui.exe"
    Write-Output "PAYLOAD_SHA256=$payloadHash"
    Write-Output "HELPER_SHA256=$helperHash"
    Write-Output "CLI_SHA256=$cliHash"
    Write-Output "PAYLOAD_VERSION=$payloadVersion"
    Write-Output "INSTALLER_VERSION=$installerVersion"
    Write-Output "OCR_FILES=$($sourceFiles.Count)"
    Write-Output "ECHARTS_VERSION=$echartsVersion"
    Write-Output "ZRENDER_VERSION=$zrenderVersion"
    Write-Output "LICENSE_SHIPPED_CRATES=$($copied + $declaredOnly)"
    Write-Output "LICENSE_COPIED=$copied"
    Write-Output "LICENSE_DECLARED_ONLY=$declaredOnly"
    Write-Output "LICENSE_BUILD_ONLY=$buildOnly"
    Write-Output "INSTALL_FILES=$($installedFiles.Count)"
    Write-Output "SETUP_FILE=$setupPath"
    Write-Output "SETUP_SIZE=$tempSetupSize"
    Write-Output "SETUP_SHA256=$tempSetupHash"
    Write-Output "BUILD_MANIFEST=build-manifest-$versionFull.json"
    Write-Output "BUILD_SOURCE_COMMIT=$sourceCommit"
    Write-Output "SOURCE_CLEAN=$sourceClean"
} catch {
    Write-Output "RELEASE_FAILED: $($_.Exception.Message)"
    foreach ($p in @($tempSetupPath, $tempManifestPath)) {
        if ($p -and (Test-Path -LiteralPath $p)) { Remove-Item -LiteralPath $p -Force -ErrorAction SilentlyContinue }
    }
    foreach ($p in @($stageDir, $archiveCheckDir)) {
        if (Test-Path -LiteralPath $p) {
            try { Assert-PathInside $distDir $p "cleanup"; Remove-Item -LiteralPath $p -Recurse -Force -ErrorAction SilentlyContinue } catch {}
        }
    }
    exit 1
}
