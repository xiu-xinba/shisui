#requires -Version 5.1
<#
.SYNOPSIS
    发布前运行入口冒烟：验证当前提交产物（默认 debug exe）的版本回读、
    serve 隔离拒绝、令牌 API 与罗盘 walk-forward 三态。
.DESCRIPTION
    只使用隔离 target/smoke-* 数据目录与 127.0.0.1 回环，不访问外网，
    不写真实用户数据（真实 APPDATA 仅在存在性检查时创建空目录）。
#>
[CmdletBinding()]
param(
    [string]$ExePath = "",
    [string]$RepoRoot = "",
    [switch]$SkipRealAppData
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

if (-not $RepoRoot) {
    $RepoRoot = Split-Path -Parent $PSScriptRoot
}

function Fail([string]$Message) {
    Write-Output "SMOKE_FAIL: $Message"
    exit 1
}

function Quote-Arg([string]$Value) {
    return '"' + $Value + '"'
}

if (-not $ExePath) {
    $ExePath = Join-Path $RepoRoot "src-tauri\target\debug\shisui.exe"
}
if (-not (Test-Path -LiteralPath $ExePath -PathType Leaf)) {
    Fail "找不到可执行文件：$ExePath"
}
$webDir = Join-Path $RepoRoot "src"
if (-not (Test-Path -LiteralPath $webDir -PathType Container)) {
    Fail "找不到 web 目录：$webDir"
}

$tempRoot = Join-Path $RepoRoot ("target\smoke-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $tempRoot -Force | Out-Null
$serve = $null

try {
    # 1) 版本回读：与 Cargo 三段 + installer/version.4th 一致。
    $cargoText = Get-Content -LiteralPath (Join-Path $RepoRoot "src-tauri\Cargo.toml") -Raw -Encoding UTF8
    if ($cargoText -notmatch '(?m)^version\s*=\s*"([^"]+)"') {
        Fail "无法读取 Cargo.toml 版本"
    }
    $baseVersion = $Matches[1]
    $fourth = (Get-Content -LiteralPath (Join-Path $RepoRoot "installer\version.4th") -Raw -Encoding UTF8).Trim()
    if ($fourth -notmatch '^(0|[1-9][0-9]*)$') {
        Fail "installer/version.4th 非法：$fourth"
    }
    $expectedVersion = if ($fourth -eq "0") { $baseVersion } else { "$baseVersion.$fourth" }
    $versionFile = Join-Path $tempRoot "version.txt"
    $vp = Start-Process -FilePath $ExePath -ArgumentList @("--version-info", "`"$versionFile`"") -Wait -PassThru -NoNewWindow
    if ($vp.ExitCode -ne 0) {
        Fail "version-info 退出码 $($vp.ExitCode)"
    }
    $actualVersion = (Get-Content -LiteralPath $versionFile -Raw -Encoding UTF8).Trim()
    if ($actualVersion -ne $expectedVersion) {
        Fail "运行版本 $actualVersion 与期望 $expectedVersion 不一致"
    }
    Write-Output "VERSION_INFO_OK $actualVersion"

    # 2) serve 拒绝路径：无 --data-dir 必须非 0。
    $err1 = Join-Path $tempRoot "serve-no-dir.err"
    $p = Start-Process -FilePath $ExePath -ArgumentList @("--serve", "--web-dir", (Quote-Arg $webDir)) -Wait -PassThru -RedirectStandardError $err1 -NoNewWindow
    if ($p.ExitCode -eq 0) {
        Fail "serve 缺少 --data-dir 仍然成功"
    }
    $errText = if (Test-Path -LiteralPath $err1) { Get-Content -LiteralPath $err1 -Raw -Encoding UTF8 } else { "" }
    if ($errText -notmatch "--data-dir") {
        Fail "serve 缺少 --data-dir 的错误未说明原因：$errText"
    }
    Write-Output "SERVE_NO_DATA_DIR_REJECTED"

    # 3) serve 拒绝真实 APPDATA（CI 可跳过；本地默认执行）。
    if (-not $SkipRealAppData) {
        $realDir = Join-Path $env:APPDATA "ashare-quant"
        New-Item -ItemType Directory -Path $realDir -Force | Out-Null
        $err2 = Join-Path $tempRoot "serve-real-dir.err"
        $p = Start-Process -FilePath $ExePath -ArgumentList @("--serve", "--web-dir", (Quote-Arg $webDir), "--data-dir", (Quote-Arg $realDir)) -Wait -PassThru -RedirectStandardError $err2 -NoNewWindow
        if ($p.ExitCode -eq 0) {
            Fail "serve 指向真实 APPDATA 仍然成功"
        }
        $errText = if (Test-Path -LiteralPath $err2) { Get-Content -LiteralPath $err2 -Raw -Encoding UTF8 } else { "" }
        if ($errText -notmatch "SERVE_DATA_DIR_IS_REAL_APPDATA") {
            Fail "serve 真实 APPDATA 拒绝原因不符合预期：$errText"
        }
        Write-Output "SERVE_REAL_APPDATA_REJECTED"
    }

    # 4) 启动隔离 serve，调用页面令牌 API；覆盖罗盘报告 not_run/invalid/valid 三态。
    $dataDir = Join-Path $tempRoot "data"
    New-Item -ItemType Directory -Path $dataDir -Force | Out-Null
    $outFile = Join-Path $tempRoot "serve.out"
    $errFile = Join-Path $tempRoot "serve.err"
    $serve = Start-Process -FilePath $ExePath -ArgumentList @("--serve", "--data-dir", (Quote-Arg $dataDir), "--web-dir", (Quote-Arg $webDir), "--port", "0") -PassThru -RedirectStandardOutput $outFile -RedirectStandardError $errFile -NoNewWindow
    $deadline = (Get-Date).AddSeconds(15)
    $baseUrl = $null
    while ((Get-Date) -lt $deadline) {
        if (Test-Path -LiteralPath $outFile) {
            $ready = Get-Content -LiteralPath $outFile -Raw -Encoding UTF8 -ErrorAction SilentlyContinue
            if ($ready -match "SHISUI_SERVE_READY (http://127\.0\.0\.1:\d+/)") {
                $baseUrl = $Matches[1]
                break
            }
        }
        if ($serve.HasExited) { break }
        Start-Sleep -Milliseconds 100
    }
    if (-not $baseUrl) {
        $stderr = if (Test-Path -LiteralPath $errFile) { Get-Content -LiteralPath $errFile -Raw -Encoding UTF8 } else { "" }
        Fail "serve 未就绪：$stderr"
    }

    $index = (Invoke-WebRequest -UseBasicParsing -Uri $baseUrl -TimeoutSec 10).Content
    if ($index -notmatch 'name="shisui-serve-token" content="([0-9a-f]+)"') {
        Fail "页面未注入 serve token"
    }
    $token = $Matches[1]
    $origin = $baseUrl.TrimEnd('/')

    function Invoke-CompassApi {
        param([string]$Command)
        $headers = @{ "x-shisui-token" = $token; "Origin" = $origin }
        $body = @{ cmd = $Command; args = @{} } | ConvertTo-Json -Compress -Depth 5
        $resp = Invoke-RestMethod -Uri ($origin + "/api/invoke") -Method Post -ContentType "application/json" -Headers $headers -Body $body -TimeoutSec 15
        if (-not $resp.ok) {
            Fail "API $Command 失败：$($resp.error)"
        }
        return $resp.data
    }

    $state = (Invoke-CompassApi "get_compass_walkforward_report").status
    if ($state -ne "not_run") { Fail "罗盘报告初始态应为 not_run，实际 $state" }
    Write-Output "COMPASS_NOT_RUN_OK"

    $reportPath = Join-Path $dataDir "compass_walkforward_report.json"
    [IO.File]::WriteAllText($reportPath, '{"rule_version":"bad","price_basis":"bad","indices":[]}', (New-Object Text.UTF8Encoding($false)))
    $state = (Invoke-CompassApi "get_compass_walkforward_report").status
    if ($state -ne "invalid") { Fail "罗盘报告错误态应为 invalid，实际 $state" }
    Write-Output "COMPASS_INVALID_OK"

    [IO.File]::WriteAllText($reportPath, '{"rule_version":"shisui-compass-analysis/1","price_basis":"unadjusted_price_only_no_dividends","indices":[]}', (New-Object Text.UTF8Encoding($false)))
    $state = (Invoke-CompassApi "get_compass_walkforward_report").status
    if ($state -ne "valid") { Fail "罗盘报告有效态应为 valid，实际 $state" }
    Write-Output "COMPASS_VALID_OK"

    Write-Output "SMOKE_OK"
} finally {
    if ($serve -and -not $serve.HasExited) {
        Stop-Process -Id $serve.Id -Force -ErrorAction SilentlyContinue
        $null = $serve.WaitForExit(5000)
    }
    Start-Sleep -Milliseconds 200
    Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction SilentlyContinue
}
