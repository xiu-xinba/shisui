#requires -Version 5.1
<#
.SYNOPSIS
    本地完整测试：版本一致性 + Rust 单测 + 前端语法 + 持仓模型测试。

.DESCRIPTION
    不启动 GUI、不读取真实持仓/AI Key/报告、不写 dist、不调用打包或发布脚本。
    任一步失败立即 exit 1，全部通过后输出 TEST_OK。

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts/test.ps1

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts/test.ps1 -NodePath "C:\Users\you\.dsh\tools\node-shim\node.cmd"
#>
[CmdletBinding()]
param(
    [string]$NodePath = ""
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
$cargoDir = Join-Path $repoRoot "src-tauri"
$nodeTestFiles = @(
    (Join-Path $repoRoot "tests\holdings-model.test.js"),
    (Join-Path $repoRoot "tests\research-model.test.js"),
    (Join-Path $repoRoot "tests\view-guard.test.js"),
    (Join-Path $repoRoot "tests\ai-providers-model.test.js"),
    (Join-Path $repoRoot "tests\web-import-model.test.js"),
    (Join-Path $repoRoot "tests\layout-model.test.js")
)

function Stop-WithError([string]$Message) {
    Write-Host ""
    Write-Host "TEST_FAILED: $Message" -ForegroundColor Red
    exit 1
}

function Write-Step([string]$Message) {
    Write-Host ""
    Write-Host "==> $Message" -ForegroundColor Cyan
}

function Assert-LastExit([string]$StepName, [string]$Hint = "") {
    $code = $LASTEXITCODE
    if ($code -ne 0) {
        $text = "$StepName 失败（exit $code）"
        if ($Hint) { $text = "$text。$Hint" }
        Stop-WithError $text
    }
}

function Resolve-NodeExe {
    if ($NodePath) {
        if (-not (Test-Path -LiteralPath $NodePath -PathType Leaf)) {
            Stop-WithError "指定的 -NodePath 不存在：$NodePath"
        }
        return (Resolve-Path -LiteralPath $NodePath).Path
    }

    $cmd = Get-Command node -ErrorAction SilentlyContinue
    if ($cmd -and $cmd.Source) { return $cmd.Source }

    $candidates = @()
    $localAppData = [Environment]::GetEnvironmentVariable("LOCALAPPDATA")
    if ($localAppData) {
        $candidates += (Join-Path $localAppData "Programs\nodejs\node.exe")
    }
    $candidates += "C:\Program Files\nodejs\node.exe"

    foreach ($candidate in $candidates) {
        if (Test-Path -LiteralPath $candidate -PathType Leaf) { return $candidate }
    }

    Stop-WithError "未找到 node。请安装 Node.js，或用 -NodePath 指定可执行文件（例如 -NodePath `"C:\Program Files\nodejs\node.exe`"）。"
}

if (-not (Test-Path -LiteralPath $cargoDir -PathType Container)) {
    Stop-WithError "找不到 src-tauri 目录：$cargoDir（脚本应位于 scripts\ 下）"
}
foreach ($testFile in $nodeTestFiles) {
    if (-not (Test-Path -LiteralPath $testFile -PathType Leaf)) {
        Stop-WithError "找不到前端测试文件：$testFile"
    }
}

$nodeExe = Resolve-NodeExe
$cargoCmd = Get-Command cargo -ErrorAction SilentlyContinue
if (-not $cargoCmd -or -not $cargoCmd.Source) {
    Stop-WithError "未找到 cargo。请先安装 Rust 工具链（https://rustup.rs/）。"
}

# 与打包脚本一致：关闭开发/测试 profile 的调试信息，避免部分 MSVC 环境的 D8050。
$env:CARGO_PROFILE_DEV_DEBUG = "0"
$env:CARGO_PROFILE_TEST_DEBUG = "0"

Write-Host "仓库根目录：$repoRoot"
Write-Host "node       ：$nodeExe"
Write-Host "cargo      ：$($cargoCmd.Source)"

Push-Location $repoRoot
try {
    Write-Step "版本一致性检查（installer/check_versions.ps1）"
    # 该脚本失败时直接 throw，由 $ErrorActionPreference = "Stop" 终止。
    & (Join-Path $repoRoot "installer\check_versions.ps1")

    Write-Step "安装器任务迁移自检（合成 XML，不访问真实计划任务）"
    & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $repoRoot "installer\task_migrate_selftest.ps1")
    Assert-LastExit "task_migrate_selftest.ps1"

    Write-Step "安装器 /UPDATEVIEW 任务策略自检（合成 XML，不访问真实计划任务）"
    & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $repoRoot "installer\updateview_task_selftest.ps1")
    Assert-LastExit "updateview_task_selftest.ps1"

    Write-Step "卸载清单/归属无副作用检查（合成目录）"
    & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $repoRoot "installer\uninstall_manifest_selftest.ps1")
    Assert-LastExit "uninstall_manifest_selftest.ps1"

    Write-Step "跨目录升级旧卸载入口退役模拟（合成目录 + 1.2.16 包哈希）"
    & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $repoRoot "installer\retire_old_selftest.ps1")
    Assert-LastExit "retire_old_selftest.ps1"

    Write-Step "安装目录逐路径冲突/归属自检"
    & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $repoRoot "installer\conflict_selftest.ps1")
    Assert-LastExit "conflict_selftest.ps1"

    Write-Step "安装器阶段/exit 5 防误报自检"
    & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $repoRoot "installer\setup_flow_selftest.ps1")
    Assert-LastExit "setup_flow_selftest.ps1"

    Write-Step "整组发布回滚/备份失败/路径边界自检"
    & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $repoRoot "installer\release_chain_selftest.ps1")
    Assert-LastExit "release_chain_selftest.ps1"

    Write-Step "发布路径边界自检（含空格/相对/同前缀兄弟路径）"
    & powershell -NoProfile -ExecutionPolicy Bypass -Command ". '$((Join-Path $repoRoot 'installer\release_common.ps1') -replace "'", "''")'; Test-ReleasePathGuard"
    Assert-LastExit "Test-ReleasePathGuard"

    Write-Step "Rust lint（cargo clippy --offline --all-targets -- -D warnings）"
    Push-Location $cargoDir
    try {
        & $cargoCmd.Source clippy --offline --all-targets -- -D warnings
        Assert-LastExit "cargo clippy" "如果错误与 MSVC/link.exe 相关，请在 Developer PowerShell 中运行，或先执行 vcvars64.bat。"
    } finally {
        Pop-Location
    }

    Write-Step "Rust 单测（cargo test --offline）"
    Push-Location $cargoDir
    try {
        & $cargoCmd.Source test --offline
        Assert-LastExit "cargo test" "如果错误与 MSVC/link.exe 相关，请在 Developer PowerShell 中运行，或先执行 vcvars64.bat。"
    } finally {
        Pop-Location
    }

    Write-Step "前端语法检查（node --check src/app.js）"
    & $nodeExe --check (Join-Path $repoRoot "src\app.js")
    Assert-LastExit "node --check src/app.js"

    Write-Step "前端语法检查（node --check src/holdings-model.js）"
    & $nodeExe --check (Join-Path $repoRoot "src\holdings-model.js")
    Assert-LastExit "node --check src/holdings-model.js"

    Write-Step "前端语法检查（node --check src/research-model.js）"
    & $nodeExe --check (Join-Path $repoRoot "src\research-model.js")
    Assert-LastExit "node --check src/research-model.js"

    Write-Step "前端语法检查（node --check src/view-guard.js）"
    & $nodeExe --check (Join-Path $repoRoot "src\view-guard.js")
    Assert-LastExit "node --check src/view-guard.js"

    Write-Step "前端语法检查（node --check src/ai-providers-model.js）"
    & $nodeExe --check (Join-Path $repoRoot "src\ai-providers-model.js")
    Assert-LastExit "node --check src/ai-providers-model.js"

    Write-Step "前端语法检查（node --check src/bridge.js）"
    & $nodeExe --check (Join-Path $repoRoot "src\bridge.js")
    Assert-LastExit "node --check src/bridge.js"

    Write-Step "前端语法检查（node --check src/web-adapter.js）"
    & $nodeExe --check (Join-Path $repoRoot "src\web-adapter.js")
    Assert-LastExit "node --check src/web-adapter.js"

    Write-Step "前端语法检查（node --check src/web-fixtures.js）"
    & $nodeExe --check (Join-Path $repoRoot "src\web-fixtures.js")
    Assert-LastExit "node --check src/web-fixtures.js"

    Write-Step "前端语法检查（node --check src/web-import-model.js）"
    & $nodeExe --check (Join-Path $repoRoot "src\web-import-model.js")
    Assert-LastExit "node --check src/web-import-model.js"

    Write-Step "前端语法检查（node --check src/update-ui.js）"
    & $nodeExe --check (Join-Path $repoRoot "src\update-ui.js")
    Assert-LastExit "node --check src/update-ui.js"

    Write-Step "前端语法检查（node --check src/layout-model.js）"
    & $nodeExe --check (Join-Path $repoRoot "src\layout-model.js")
    Assert-LastExit "node --check src/layout-model.js"

    foreach ($testFile in $nodeTestFiles) {
        Write-Step "前端模型测试（node --test $($testFile | Split-Path -Leaf))"
        & $nodeExe --test $testFile
        Assert-LastExit "node --test $($testFile | Split-Path -Leaf)"
    }

    Write-Host ""
    Write-Host "TEST_OK" -ForegroundColor Green
} finally {
    Pop-Location
}
