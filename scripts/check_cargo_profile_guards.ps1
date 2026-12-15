#requires -Version 5.1
<#
.SYNOPSIS
    Guard the per-package Cargo profile workarounds for the local MSVC D8050 issue.
.DESCRIPTION
    Asserts that src-tauri/Cargo.toml still has debug = false in all four required
    profile sections. A global CARGO_PROFILE_*_DEBUG=0 env can mask a deleted
    per-package entry, so this check runs in scripts/test.ps1 and CI.
.PARAMETER Path
    Optional Cargo.toml path (used by isolated mutation checks; default is repo Cargo.toml).
#>
[CmdletBinding()]
param(
    [string]$Path = ""
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

if ([string]::IsNullOrWhiteSpace($Path)) {
    $repoRoot = Split-Path -Parent $PSScriptRoot
    $Path = Join-Path $repoRoot "src-tauri\Cargo.toml"
}

if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
    Write-Output "CARGO_PROFILE_GUARDS_FAILED: Cargo.toml not found: $Path"
    exit 1
}

$requiredSections = @(
    "profile.dev.package.libsqlite3-sys",
    "profile.test.package.libsqlite3-sys",
    "profile.dev.package.ring",
    "profile.test.package.ring"
)

$lines = @(Get-Content -LiteralPath $Path -Encoding UTF8)
$currentSection = ""
$debugValues = @{}
foreach ($line in $lines) {
    $trimmed = $line.Trim()
    if ($trimmed -match '^\[([^\]]+)\]$') {
        $currentSection = $Matches[1].Trim()
        continue
    }
    if ($currentSection -ne "" -and $trimmed -match '^debug\s*=\s*(.+)$') {
        $value = ($Matches[1] -replace '#.*$', '').Trim()
        $debugValues[$currentSection] = $value
    }
}

$failed = @()
foreach ($section in $requiredSections) {
    $value = ""
    if ($debugValues.ContainsKey($section)) {
        $value = [string]$debugValues[$section]
    }
    if ($value -ne "false") {
        if ($value -eq "") { $failed += ($section + " (missing debug=false)") }
        else { $failed += ($section + " (debug=" + $value + ")") }
    }
}

if ($failed.Count -gt 0) {
    Write-Output ("CARGO_PROFILE_GUARDS_FAILED: " + ($failed -join "; "))
    exit 1
}

Write-Output "CARGO_PROFILE_GUARDS_OK"
exit 0
