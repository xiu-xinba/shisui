#requires -Version 5.1
<#
.SYNOPSIS
    本地完整测试：版本一致性 + 安装器自检 + Rust 单测 + 前端语法 + 模型/桥接/更新单测。

.DESCRIPTION
    默认不启动 GUI、不读取真实持仓/AI Key/报告、不写 dist、不调用打包或发布脚本。
    传入 -Smoke 时会构建当前提交的 debug 产物并运行 scripts/smoke_release.ps1。
    任一步失败立即 exit 1，全部通过后输出 TEST_OK。

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts/test.ps1

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts/test.ps1 -NodePath "C:\Users\you\.dsh\tools\node-shim\node.cmd"

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts/test.ps1 -Smoke
#>
[CmdletBinding()]
param(
    [string]$NodePath = "",
    [switch]$Smoke
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
$cargoDir = Join-Path $repoRoot "src-tauri"
$nodeCheckFiles = @(
    "src\app.js",
    "src\holdings-model.js",
    "src\research-model.js",
    "src\view-guard.js",
    "src\ai-providers-model.js",
    "src\bridge.js",
    "src\web-adapter.js",
    "src\web-fixtures.js",
    "src\web-import-model.js",
    "src\update-ui.js",
    "src\layout-model.js",
    "src\advisor-model.js",
    "src\serve-presence.js",
    "plugins\shisui-advisor\plugin.js"
)
$nodeTestFiles = @(
    (Join-Path $repoRoot "tests\holdings-model.test.js"),
    (Join-Path $repoRoot "tests\research-model.test.js"),
    (Join-Path $repoRoot "tests\view-guard.test.js"),
    (Join-Path $repoRoot "tests\render-boundary.test.js"),
    (Join-Path $repoRoot "tests\ai-providers-model.test.js"),
    (Join-Path $repoRoot "tests\web-import-model.test.js"),
    (Join-Path $repoRoot "tests\layout-model.test.js"),
    (Join-Path $repoRoot "tests\bridge.test.js"),
    (Join-Path $repoRoot "tests\update-ui.test.js"),
    (Join-Path $repoRoot "tests\contract-sync.test.js"),
    (Join-Path $repoRoot "tests\serve-presence.test.js"),
    (Join-Path $repoRoot "tests\advisor-plugin.test.js"),
    (Join-Path $repoRoot "tests\advisor-model.test.js")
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
$cargoTargetRoot = if ($env:CARGO_TARGET_DIR) {
    if ([System.IO.Path]::IsPathRooted($env:CARGO_TARGET_DIR)) { $env:CARGO_TARGET_DIR } else { Join-Path $cargoDir $env:CARGO_TARGET_DIR }
} else {
    Join-Path $cargoDir "target"
}
$env:SHISUI_HELPER_EXE = Join-Path $cargoTargetRoot "debug\shisui-setup-helper.exe"

Write-Host "仓库根目录：$repoRoot"
Write-Host "node       ：$nodeExe"
Write-Host "cargo      ：$($cargoCmd.Source)"

Push-Location $repoRoot
try {
    Write-Step "版本一致性检查（installer/check_versions.ps1）"
    # 该脚本失败时直接 throw，由 $ErrorActionPreference = "Stop" 终止。
    & (Join-Path $repoRoot "installer\check_versions.ps1")

    Write-Step "Cargo profile D8050 规避断言（scripts/check_cargo_profile_guards.ps1）"
    & powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File (Join-Path $repoRoot "scripts\check_cargo_profile_guards.ps1")
    Assert-LastExit "check_cargo_profile_guards.ps1"

    Write-Step "运行时隐藏 PowerShell 静态守卫（scripts/check_no_hidden_powershell.ps1）"
    & powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File (Join-Path $repoRoot "scripts\check_no_hidden_powershell.ps1")
    Assert-LastExit "check_no_hidden_powershell.ps1"

    Write-Step "随包许可证完整性检查（scripts/check_licenses.ps1）"
    & powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File (Join-Path $repoRoot "scripts\check_licenses.ps1")
    Assert-LastExit "check_licenses.ps1"

    Write-Step "构建原生安装/更新助手（cargo build --offline --locked --bin shisui-setup-helper）"
    Push-Location $cargoDir
    try {
        & $cargoCmd.Source build --offline --locked --bin shisui-setup-helper
        Assert-LastExit "cargo build helper" "安装器自检需要原生 helper；不生成或修改版本号。"
    } finally {
        Pop-Location
    }

    $selftests = @(
        @{ Label = "安装器任务迁移自检（合成 XML，不访问真实计划任务）"; File = "installer\task_migrate_selftest.ps1" },
        @{ Label = "安装器 /UPDATEVIEW 任务策略自检（合成 XML，不访问真实计划任务）"; File = "installer\updateview_task_selftest.ps1" },
        @{ Label = "卸载清单/归属无副作用检查（合成目录）"; File = "installer\uninstall_manifest_selftest.ps1" },
        @{ Label = "跨目录升级旧卸载入口退役模拟（合成目录 + 1.2.16 包哈希）"; File = "installer\retire_old_selftest.ps1" },
        @{ Label = "安装目录逐路径冲突/归属自检"; File = "installer\conflict_selftest.ps1" },
        @{ Label = "安装器阶段/exit 5 防误报自检"; File = "installer\setup_flow_selftest.ps1" },
        @{ Label = "整组发布回滚/备份失败/路径边界自检"; File = "installer\release_chain_selftest.ps1" }
    )
    foreach ($selftest in $selftests) {
        Write-Step $selftest.Label
        & powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File (Join-Path $repoRoot $selftest.File)
        Assert-LastExit ($selftest.File | Split-Path -Leaf)
    }

    Write-Step "发布路径边界自检（含空格/相对/同前缀兄弟路径）"
    & powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command ". '$((Join-Path $repoRoot 'installer\release_common.ps1') -replace "'", "''")'; Test-ReleasePathGuard"
    Assert-LastExit "Test-ReleasePathGuard"

    Write-Step "Rust lint（cargo clippy --offline --locked --all-targets -- -D warnings）"
    Push-Location $cargoDir
    try {
        & $cargoCmd.Source clippy --offline --locked --all-targets -- -D warnings
        Assert-LastExit "cargo clippy" "如果错误与 MSVC/link.exe 相关，请在 Developer PowerShell 中运行，或先执行 vcvars64.bat。"
    } finally {
        Pop-Location
    }

    Write-Step "Rust 单测（cargo test --offline --locked）"
    Push-Location $cargoDir
    try {
        & $cargoCmd.Source test --offline --locked
        Assert-LastExit "cargo test" "如果错误与 MSVC/link.exe 相关，请在 Developer PowerShell 中运行，或先执行 vcvars64.bat。"
    } finally {
        Pop-Location
    }

    foreach ($relPath in $nodeCheckFiles) {
        $displayPath = $relPath.Replace('\', '/')
        Write-Step "前端语法检查（node --check $displayPath）"
        & $nodeExe --check (Join-Path $repoRoot $relPath)
        Assert-LastExit "node --check $displayPath"
    }

    foreach ($testFile in $nodeTestFiles) {
        Write-Step "前端模型测试（node --test $($testFile | Split-Path -Leaf))"
        & $nodeExe --test $testFile
        Assert-LastExit "node --test $($testFile | Split-Path -Leaf)"
    }

    if ($Smoke) {
        Write-Step "构建当前提交产物（cargo build --offline --locked）"
        Push-Location $cargoDir
        try {
            & $cargoCmd.Source build --offline --locked
            Assert-LastExit "cargo build"
        } finally {
            Pop-Location
        }

        $smokeExe = Join-Path $cargoTargetRoot "debug\shisui.exe"
        Write-Step "运行入口冒烟（scripts/smoke_release.ps1）"
        & powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File (Join-Path $repoRoot "scripts\smoke_release.ps1") -ExePath $smokeExe
        Assert-LastExit "smoke_release.ps1"
        Write-Step "运行网页版入口真实进程测试（scripts/test_serve_web.ps1）"
        & powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File (Join-Path $repoRoot "scripts\test_serve_web.ps1") -ExePath $smokeExe -TestDesktopConflict
        Assert-LastExit "test_serve_web.ps1"
    }

    Write-Host ""
    Write-Host "TEST_OK" -ForegroundColor Green
} finally {
    Pop-Location
}
