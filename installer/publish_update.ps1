param(
    [Parameter(Mandatory = $true)]
    [string]$ExpectedCommit,
    [string]$Notes = "",
    [string]$KeyPath = (Join-Path $env:USERPROFILE ".shisui\update-signing-key.pem"),
    [string]$DistDir = "",
    [string]$UpdatesDir = "",
    [ValidateSet("", "latest-switch")]
    [string]$FailStage = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
. (Join-Path $PSScriptRoot "release_common.ps1")

$dist = Resolve-ReleaseDist $(if ([string]::IsNullOrWhiteSpace($DistDir)) { Join-Path $root "dist" } else { $DistDir })
$updates = if ([string]::IsNullOrWhiteSpace($UpdatesDir)) { Join-Path $env:APPDATA "ashare-quant\updates" } else {
    $p = $UpdatesDir
    if (-not [IO.Path]::IsPathRooted($p)) { $p = Join-Path (Get-Location).ProviderPath $p }
    [IO.Path]::GetFullPath($p)
}
# C3.2：末尾分隔符/大小写/相对写法必须落到同一互斥身份与同一目录。
$updates = $updates.TrimEnd([IO.Path]::DirectorySeparatorChar, [IO.Path]::AltDirectorySeparatorChar)

# 版本规范化：三段补 ".0"，四段原样保留（1.3.10.1 式小步更新序号）。
function Get-NormalizedVersion([string]$Value) {
    $m = [regex]::Match($Value.Trim(), '^(\d+)\.(\d+)\.(\d+)(?:\.(0|[1-9][0-9]*))?$')
    if (-not $m.Success) { return $null }
    $fourth = if ($m.Groups[4].Success) { $m.Groups[4].Value } else { "0" }
    return "$($m.Groups[1].Value).$($m.Groups[2].Value).$($m.Groups[3].Value).$fourth"
}
function Get-Sha256([string]$Path) {
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

if ($ExpectedCommit -notmatch '^[0-9a-f]{40}$') {
    throw "必须显式传入经审核的 40 位源码提交（-ExpectedCommit），拒绝未绑定提交的发布"
}
if (-not (Test-Path -LiteralPath $KeyPath -PathType Leaf)) { throw "找不到更新签名私钥：$KeyPath" }
$openssl = Find-ReleaseTool "openssl.exe" @(
    "C:\Program Files\Git\usr\bin\openssl.exe",
    "C:\Program Files\Git\ucrt64\bin\openssl.exe",
    "C:\Program Files\OpenSSL-Win64\bin\openssl.exe"
)
if (-not $openssl) { throw "未找到 openssl.exe。请安装 OpenSSL，或把 Git for Windows 的 usr\bin 加入 PATH。" }
if (-not (Test-Path -LiteralPath $dist -PathType Container)) { throw "发布目录不存在：$dist" }

$cargoToml = Join-Path $root "src-tauri\Cargo.toml"
if (-not (Test-Path -LiteralPath $cargoToml -PathType Leaf)) { throw "找不到 Cargo.toml：$cargoToml" }
$cargoText = Get-Content -LiteralPath $cargoToml -Raw -Encoding UTF8
$cargoMatch = [regex]::Match($cargoText, '(?m)^\s*version\s*=\s*"([^"]+)"\s*$')
if (-not $cargoMatch.Success) { throw "无法从 src-tauri/Cargo.toml 读取 [package] version" }
# Cargo 是三段基线；四段 1.3.10.N 属同基线小步更新（installer/version.4th），同样可发布。
$cargoBase = $cargoMatch.Groups[1].Value
if ($cargoBase -notmatch '^\d+\.\d+\.\d+$') { throw "Cargo.toml 版本 '$cargoBase' 不是三段数字" }

$candidates = @(Get-ChildItem -LiteralPath $dist -Filter "Shisui-Setup-*.exe" -File)
if ($candidates.Count -gt 1) {
    $listed = $candidates | Sort-Object Name | ForEach-Object { "  $($_.Name)（修改时间 $($_.LastWriteTime.ToString('yyyy-MM-dd HH:mm:ss'))）" }
    throw (@("dist 下存在多个 Shisui-Setup-*.exe，拒绝静默选择：", $listed, "请先清理旧版本安装包，或用 -DistDir 指向只包含目标安装包的目录。") -join [Environment]::NewLine)
}
if ($candidates.Count -eq 0) { throw "dist 下没有 Shisui-Setup-*.exe（先运行 installer/build_release.ps1）" }
$setup = $candidates[0]
# 版本段保留原始写法（1.3.10 / 1.3.10.1）；规范化形式只用于 FileVersion 相等比较。
$version = $setup.BaseName -replace "^Shisui-Setup-", ""
$versionNorm = Get-NormalizedVersion $version
if (-not $versionNorm) { throw "安装包名 '$($setup.Name)' 的版本段不是 x.y.z / x.y.z.K 格式，拒绝发布" }
# 同一条版本线：去掉第四段后的前三段必须等于 Cargo 基线。
$baseOfVersion = $versionNorm.Substring(0, $versionNorm.LastIndexOf('.'))
if ($baseOfVersion -ne $cargoBase) {
    throw "安装包版本 $version 与 Cargo 基线 $cargoBase 不在同一条版本线上（第四段修订除外），拒绝发布"
}
if ($setup.Name -ne "Shisui-Setup-$version.exe") { throw "安装包名与版本段不一致：$($setup.Name)" }

$installerVersion = $setup.VersionInfo.FileVersion
$installerVersionNorm = Get-NormalizedVersion ([string]$installerVersion)
if (-not $installerVersionNorm -or $installerVersionNorm -ne $versionNorm) {
    throw "安装包 FileVersion '$installerVersion' 与安装包名版本（$version）不一致"
}
$payloadExe = Join-Path $dist "Shisui\Shisui.exe"
if (-not (Test-Path -LiteralPath $payloadExe -PathType Leaf)) { throw "找不到 payload 主程序：$payloadExe" }
$payloadVersion = (Get-Item -LiteralPath $payloadExe).VersionInfo.FileVersion
$payloadVersionNorm = Get-NormalizedVersion ([string]$payloadVersion)
# payload 主程序 = Cargo 三段（tauri semver 语义）；其规范化四段必须等于 Cargo 基线。
if (-not $payloadVersionNorm -or $payloadVersionNorm -ne (Get-NormalizedVersion $cargoBase)) {
    throw "payload 主程序 FileVersion '$payloadVersion' 与 Cargo 基线（$cargoBase）不一致"
}
$payloadExeHash = Get-Sha256 $payloadExe
$payloadCli = Join-Path $dist "Shisui\shisui-cli.exe"
if (-not (Test-Path -LiteralPath $payloadCli -PathType Leaf)) { throw "找不到 payload 独立 CLI/MCP：$payloadCli" }
$payloadCliHash = Get-Sha256 $payloadCli
Write-Output "version check: installer=$installerVersionNorm payload=$payloadVersionNorm expected=$version (Cargo base $cargoBase)"

# ---------- C3：构建溯源清单与发布绑定 ----------
$manifestPath = Join-Path $dist "build-manifest-$version.json"
if (-not (Test-Path -LiteralPath $manifestPath -PathType Leaf)) { throw "缺少构建溯源清单：$manifestPath" }
$buildManifest = Get-Content -LiteralPath $manifestPath -Raw -Encoding UTF8 | ConvertFrom-Json
foreach ($field in @("version", "build_source_commit", "setup_name", "sha256", "setup_size", "payload_exe_sha256", "helper_exe_sha256", "cli_exe_sha256", "archive_check")) {
    if ($null -eq $buildManifest.$field -or [string]::IsNullOrWhiteSpace([string]$buildManifest.$field)) {
        throw "构建溯源清单缺少字段：$field"
    }
}
if ([string]$buildManifest.version -ne $version) { throw "清单版本与安装包名不一致：清单=$($buildManifest.version)，安装包=$version" }
if ([string]$buildManifest.setup_name -ne $setup.Name) { throw "清单安装包名称与当前文件不一致：清单=$($buildManifest.setup_name)，实际=$($setup.Name)" }
if ($buildManifest.source_clean -isnot [bool] -or $buildManifest.source_clean -ne $true) { throw "构建输入不干净或 source_clean 类型无效，拒绝发布" }
if ($buildManifest.setup_size -isnot [int64] -and $buildManifest.setup_size -isnot [int] -and $buildManifest.setup_size -isnot [long]) { throw "setup_size 必须是整型，拒绝字符串/布尔伪装" }
if (([string]$buildManifest.sha256) -notmatch '^[0-9a-fA-F]{64}$') { throw "构建清单 sha256 格式无效" }
if (([string]$buildManifest.payload_exe_sha256) -notmatch '^[0-9a-fA-F]{64}$') { throw "构建清单 payload_exe_sha256 格式无效" }
if (([string]$buildManifest.helper_exe_sha256) -notmatch '^[0-9a-fA-F]{64}$') { throw "构建清单 helper_exe_sha256 格式无效" }
if (([string]$buildManifest.cli_exe_sha256) -notmatch '^[0-9a-fA-F]{64}$') { throw "构建清单 cli_exe_sha256 格式无效" }
if ([string]$buildManifest.archive_check -ne "OK") { throw "构建归档核验未通过，拒绝发布" }
if ([string]$buildManifest.build_source_commit -ne $ExpectedCommit) {
    throw "构建提交与经审核的预期提交不一致：清单=$($buildManifest.build_source_commit)，预期=$ExpectedCommit"
}
$setupHash = Get-Sha256 $setup.FullName
if ($setupHash -ne ([string]$buildManifest.sha256).ToLowerInvariant()) {
    throw "安装包哈希与构建溯源清单不一致：清单=$($buildManifest.sha256)，实际=$setupHash（拒绝发布）"
}
if ([int64]$buildManifest.setup_size -ne [int64]$setup.Length) {
    throw "安装包字节数与构建溯源清单不一致：清单=$($buildManifest.setup_size)，实际=$($setup.Length)"
}
if ($payloadExeHash -ne ([string]$buildManifest.payload_exe_sha256).ToLowerInvariant()) {
    throw "payload 主程序哈希与构建溯源清单不一致"
}
if ($payloadCliHash -ne ([string]$buildManifest.cli_exe_sha256).ToLowerInvariant()) {
    throw "payload shisui-cli.exe 哈希与构建溯源清单不一致"
}
Write-Output "build manifest: commit=$($buildManifest.build_source_commit) sha256=$($buildManifest.sha256) size=$($buildManifest.setup_size)"

# ---------- C3：解包验证归档内嵌主程序 ----------
$sevenZip = Find-ReleaseTool "7z.exe" @("C:\Program Files\7-Zip\7z.exe", "C:\Program Files (x86)\7-Zip\7z.exe")
if (-not $sevenZip) { throw "未找到 7z.exe（7-Zip）。发布前必须解包验证安装包内嵌的 Shisui.exe。" }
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
    $extractDir = Join-Path $tempRoot "nsis-extract"
    & $sevenZip e -y "-o$extractDir" $setup.FullName "Shisui.exe" "shisui-setup-helper.exe" "shisui-cli.exe" | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "安装包解包失败（7z exit $LASTEXITCODE）" }
    $embeddedExe = Join-Path $extractDir "Shisui.exe"
    if (-not (Test-Path -LiteralPath $embeddedExe -PathType Leaf)) { throw "安装包内未找到 Shisui.exe" }
    $embeddedVersionNorm = Get-NormalizedVersion ([string](Get-Item -LiteralPath $embeddedExe).VersionInfo.FileVersion)
    if (-not $embeddedVersionNorm -or $embeddedVersionNorm -ne (Get-NormalizedVersion $cargoBase)) { throw "安装包内嵌 Shisui.exe 版本与 payload/Cargo 基线不一致" }
    $embeddedHash = Get-Sha256 $embeddedExe
    if ($embeddedHash -ne $payloadExeHash -or $embeddedHash -ne ([string]$buildManifest.payload_exe_sha256).ToLowerInvariant()) {
        throw "安装包内嵌 Shisui.exe 与 payload/清单哈希不一致：内嵌=$embeddedHash，payload=$payloadExeHash"
    }
    & icacls.exe $extractDir /setintegritylevel Medium /T /C | Out-Null
    $verInfoTmp = Join-Path $tempRoot "version-info.txt"
    try {
        $verProc = Start-Process -FilePath $embeddedExe -ArgumentList @("--version-info", "`"$verInfoTmp`"") -Wait -PassThru -WindowStyle Hidden
        if ($verProc.ExitCode -ne 0 -or -not (Test-Path -LiteralPath $verInfoTmp -PathType Leaf)) {
            throw "安装包内嵌 Shisui.exe --version-info 失败（exit $($verProc.ExitCode)）"
        }
        $runtimeVerRaw = [IO.File]::ReadAllText($verInfoTmp, [Text.Encoding]::UTF8).Trim()
        $runtimeVer = if ($runtimeVerRaw.StartsWith("{")) { [string](($runtimeVerRaw | ConvertFrom-Json).version) } else { $runtimeVerRaw }
        if ($runtimeVer -ne $version) {
            throw "安装包内嵌 Shisui.exe 运行版本与安装包名不一致：runtime=$runtimeVer expected=$version"
        }
    } finally {
        Remove-Item -LiteralPath $verInfoTmp -Force -ErrorAction SilentlyContinue
    }
    if ($buildManifest.PSObject.Properties["helper_exe_sha256"] -and -not [string]::IsNullOrWhiteSpace([string]$buildManifest.helper_exe_sha256)) {
        $embeddedHelper = Join-Path $extractDir "shisui-setup-helper.exe"
        if (-not (Test-Path -LiteralPath $embeddedHelper -PathType Leaf)) { throw "安装包内未找到 shisui-setup-helper.exe" }
        $embeddedHelperHash = Get-Sha256 $embeddedHelper
        $expectedHelperHash = ([string]$buildManifest.helper_exe_sha256).ToLowerInvariant()
        if ($embeddedHelperHash -ne $expectedHelperHash) {
            throw "安装包内嵌 shisui-setup-helper.exe 哈希与构建清单不一致：内嵌=$embeddedHelperHash，清单=$expectedHelperHash"
        }
    }
    $embeddedCli = Join-Path $extractDir "shisui-cli.exe"
    if (-not (Test-Path -LiteralPath $embeddedCli -PathType Leaf)) { throw "安装包内未找到 shisui-cli.exe" }
    $embeddedCliHash = Get-Sha256 $embeddedCli
    $expectedCliHash = ([string]$buildManifest.cli_exe_sha256).ToLowerInvariant()
    if ($embeddedCliHash -ne $payloadCliHash -or $embeddedCliHash -ne $expectedCliHash) {
        throw "安装包内嵌 shisui-cli.exe 与 payload/构建清单哈希不一致：内嵌=$embeddedCliHash，清单=$expectedCliHash"
    }
    Write-Output "embedded exe check: sha256=$embeddedHash cli_sha256=$embeddedCliHash version=$embeddedVersionNorm"

    $hash = $setupHash
    $nl = [char]10
    $payload = "shisui-update-v1" + $nl + $version + $nl + $setup.Name + $nl + $hash + $nl + $Notes
    $utf8 = New-Object System.Text.UTF8Encoding($false)
    [IO.File]::WriteAllText($payloadPath, $payload, $utf8)

    & $openssl pkeyutl -sign -inkey $KeyPath -rawin -in $payloadPath -out $signaturePath 2>$null
    if ($LASTEXITCODE -ne 0) { throw "生成更新清单签名失败（openssl exit $LASTEXITCODE）" }
    & $openssl pkey -in $KeyPath -pubout -outform DER -out $pubDerPath 2>$null
    if ($LASTEXITCODE -ne 0) { throw "导出签名公钥失败（openssl exit $LASTEXITCODE）" }
    & $openssl pkey -in $KeyPath -pubout -out $pubPemPath 2>$null
    if ($LASTEXITCODE -ne 0) { throw "导出签名公钥 PEM 失败（openssl exit $LASTEXITCODE）" }
    $der = [IO.File]::ReadAllBytes($pubDerPath)
    if ($der.Length -eq 32) { $raw = $der } elseif ($der.Length -eq 44) { $raw = $der[($der.Length - 32)..($der.Length - 1)] } else { throw "签名公钥 DER 长度异常：$($der.Length)" }
    $pubHex = -join ($raw | ForEach-Object { $_.ToString("x2") })
    if ($pubHex -notmatch '^[0-9a-f]{64}$') { throw "签名公钥不是 64 位小写十六进制" }
    $builtinPath = Join-Path $root "src-tauri\update_signing_pub.hex"
    if (-not (Test-Path -LiteralPath $builtinPath -PathType Leaf)) { throw "找不到内置更新公钥：$builtinPath" }
    $builtin = (Get-Content -LiteralPath $builtinPath -Raw).Trim()
    if ($builtin -notmatch '^[0-9a-f]{64}$') { throw "内置更新公钥格式无效" }
    if ($pubHex -ne $builtin) { throw "签名私钥与内置公钥不匹配，拒绝发布" }
    & $openssl pkeyutl -verify -pubin -inkey $pubPemPath -rawin -in $payloadPath -sigfile $signaturePath 2>$null | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "发布前签名自检失败" }
    $signatureBytes = [IO.File]::ReadAllBytes($signaturePath)
    if ($signatureBytes.Length -ne 64) { throw "签名长度异常：$($signatureBytes.Length) 字节" }
    $signatureHex = -join ($signatureBytes | ForEach-Object { $_.ToString("x2") })
    if ($signatureHex -notmatch '^[0-9a-f]{128}$') { throw "签名不是 128 位小写十六进制" }

    # ---------- C3：同版本不可变 + 原子切换（互斥覆盖检查与提交） ----------
    New-Item -ItemType Directory -Force -Path $updates | Out-Null
    $lockName = "Global\ShisuiPublish-" + ([BitConverter]::ToString([Security.Cryptography.SHA256]::Create().ComputeHash([Text.Encoding]::UTF8.GetBytes($updates.ToLowerInvariant()))).Replace("-", "").Substring(0, 24))
    $publishMutex = New-Object System.Threading.Mutex($false, $lockName)
    $lockTaken = $false
    try {
        try {
            $lockTaken = $publishMutex.WaitOne([TimeSpan]::FromMinutes(2))
        } catch [System.Threading.AbandonedMutexException] {
            $lockTaken = $true
        }
        if (-not $lockTaken) { throw "等待发布互斥锁超时：$updates" }
    $updatesSetup = Join-Path $updates $setup.Name
    if (Test-Path -LiteralPath $updatesSetup) {
        if (-not (Test-Path -LiteralPath $updatesSetup -PathType Leaf)) { throw "安装包最终路径实际是目录，拒绝发布：$updatesSetup" }
    }
    $setupExistedBefore = Test-Path -LiteralPath $updatesSetup -PathType Leaf
    if ($setupExistedBefore) {
        $existingHash = Get-Sha256 $updatesSetup
        if ($existingHash -ne $hash) {
            throw "更新目录已有同版本但不同哈希的安装包，拒绝覆盖（不可变包名）：existing=$existingHash new=$hash"
        }
        Write-Output "same-version package already present with identical hash; keeping immutable copy"
    } else {
        $stagedPackage = Join-Path $updates (".{0}.staging-{1}" -f $setup.Name, [guid]::NewGuid().ToString("N"))
        try {
            Copy-Item -LiteralPath $setup.FullName -Destination $stagedPackage -Force
            & icacls.exe $stagedPackage /setintegritylevel Medium | Out-Null
            if ($LASTEXITCODE -ne 0) { throw "设置更新包完整性标签失败：$stagedPackage" }
            if ((Get-Sha256 $stagedPackage) -ne $hash) { throw "更新包副本哈希校验失败" }
            Move-Item -LiteralPath $stagedPackage -Destination $updatesSetup -Force
        } catch {
            Remove-Item -LiteralPath $stagedPackage -Force -ErrorAction SilentlyContinue
            throw
        }
    }

    if (-not (Test-Path -LiteralPath $updatesSetup -PathType Leaf)) { throw "安装包最终路径不是普通文件：$updatesSetup" }
    $finalSetup = Get-Item -LiteralPath $updatesSetup
    if ($finalSetup.Length -ne $setup.Length) { throw "安装包最终大小不一致：$($finalSetup.Length) != $($setup.Length)" }
    if ((Get-Sha256 $updatesSetup) -ne $hash) { throw "安装包最终 SHA256 不一致，拒绝切换 latest.json" }

    $stagedLatest = Join-Path $updates ("latest.json.staging-" + [guid]::NewGuid().ToString("N"))
    try {
        $manifest = [ordered]@{
            version = $version
            file = $setup.Name
            sha256 = $hash
            notes = $Notes
            signature = $signatureHex
            build_source_commit = [string]$buildManifest.build_source_commit
            setup_size = [int64]$setup.Length
            published_at = (Get-Date -Format o)
        }
        [IO.File]::WriteAllText($stagedLatest, ($manifest | ConvertTo-Json), (New-Object System.Text.UTF8Encoding($false)))
        if ($FailStage -eq "latest-switch") { throw "（测试钩子）latest-switch：模拟清单替换失败，旧 latest.json 必须保留。" }
        $latestPath = Join-Path $updates "latest.json"
        if (Test-Path -LiteralPath $latestPath) {
            if (-not (Test-Path -LiteralPath $latestPath -PathType Leaf)) { throw "latest.json 目标实际是目录，拒绝替换" }
        }
        if (Test-Path -LiteralPath $latestPath -PathType Leaf) {
            # 同卷原子替换：旧清单保留到替换成功；失败时旧文件仍可读。
            # Windows PowerShell 5.1 会把字面 $null 绑定成空路径；必须传真正的 null 字符串。
            [IO.File]::Replace($stagedLatest, $latestPath, [NullString]::Value)
        } else {
            Move-Item -LiteralPath $stagedLatest -Destination $latestPath
        }
    } catch {
        Remove-Item -LiteralPath $stagedLatest -Force -ErrorAction SilentlyContinue
        if (-not $setupExistedBefore) { Remove-Item -LiteralPath $updatesSetup -Force -ErrorAction SilentlyContinue }
        throw
    }
    Write-Output "published v$version -> $updates"
    Write-Output "PUBLISHED_COMMIT=$($buildManifest.build_source_commit)"
    } finally {
        if ($lockTaken) { $publishMutex.ReleaseMutex() }
        $publishMutex.Dispose()
    }
} finally {
    if ($tempRoot -and (Test-Path -LiteralPath $tempRoot)) { Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction SilentlyContinue }
}
