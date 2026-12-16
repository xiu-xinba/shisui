#requires -Version 5.1
<#
.SYNOPSIS
    Guard: runtime update/install chain must not invoke Windows PowerShell or ship .ps1 scripts.
.DESCRIPTION
    Scans the runtime files that are executed during in-app update, installer, uninstall, and
    scheduled-task migration. It intentionally does not scan development/CI tooling (*_selftest.ps1,
    scripts/*.ps1, build_release.ps1, publish_update.ps1) because those are not part of the shipped
    install/update execution path.
#>
[CmdletBinding()]
param(
    [string]$Root = ""
)
Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
if ([string]::IsNullOrWhiteSpace($Root)) { $Root = Split-Path -Parent $PSScriptRoot }

$violations = New-Object System.Collections.Generic.List[string]
$runtimeFiles = @(
    "src-tauri\src\core\update.rs",
    "src-tauri\src\cli.rs",
    "src-tauri\src\main.rs",
    "installer\setup.nsi"
)
foreach ($rel in $runtimeFiles) {
    $path = Join-Path $Root $rel
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        $violations.Add("missing runtime file: $rel")
        continue
    }
    $lineNo = 0
    foreach ($line in Get-Content -LiteralPath $path -Encoding UTF8) {
        $lineNo += 1
        if ($line -match "(?i)powershell|\.ps1\b|\.psm1\b") {
            $violations.Add(("runtime PowerShell reference {0}:{1}: {2}" -f $rel, $lineNo, $line.Trim()))
        }
    }
}

$forbiddenNames = @("task_migrate.ps1", "check_install_conflict.ps1", "write_pending.ps1", "retire_old_uninstaller.ps1", "uninstall_manifest.ps1")
foreach ($name in $forbiddenNames) {
    foreach ($sub in @("installer", "installer\payload")) {
        $candidate = Join-Path $Root (Join-Path $sub $name)
        if (Test-Path -LiteralPath $candidate) { $violations.Add("runtime PowerShell script still present: $sub\$name") }
    }
}
$payloadRoot = Join-Path $Root "installer\payload"
if (Test-Path -LiteralPath $payloadRoot -PathType Container) {
    foreach ($f in @(Get-ChildItem -LiteralPath $payloadRoot -Recurse -File -Force)) {
        if ($f.Extension -ieq ".ps1" -or $f.Extension -ieq ".psm1") { $violations.Add("payload ships PowerShell script: " + $f.Name) }
        if ($f.Extension -ieq ".cmd" -or $f.Extension -ieq ".bat" -or $f.Extension -ieq ".exe") {
            $bytes = [IO.File]::ReadAllBytes($f.FullName)
            $text = [Text.Encoding]::ASCII.GetString($bytes)
            if ($text -match "(?i)powershell\.exe") { $violations.Add("payload command references powershell.exe: " + $f.Name) }
        }
    }
}

$nsiPath = Join-Path $Root "installer\setup.nsi"
if (Test-Path -LiteralPath $nsiPath -PathType Leaf) {
    $nsi = Get-Content -LiteralPath $nsiPath -Raw -Encoding UTF8
    if ($nsi -notmatch "shisui-setup-helper\.exe") { $violations.Add("setup.nsi does not invoke the native shisui-setup-helper.exe") }
}

if ($violations.Count -gt 0) {
    foreach ($v in $violations) { Write-Output ("NO_HIDDEN_POWERSHELL_VIOLATION: " + $v) }
    Write-Output "NO_HIDDEN_POWERSHELL_FAILED"
    exit 1
}
Write-Output "NO_HIDDEN_POWERSHELL_OK"
exit 0
