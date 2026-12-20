#requires -Version 5.1
<#
.SYNOPSIS
    Guard: runtime update/install chain must not invoke Windows PowerShell or ship .ps1 scripts.
.DESCRIPTION
    Recursively scans all Rust source files under src-tauri/src, src-tauri/build.rs, and
    installer/setup.nsi (excluding #[cfg(test)] blocks and comments). It intentionally does not
    scan development/CI tooling (*_selftest.ps1, scripts/*.ps1, build_release.ps1, publish_update.ps1)
    because those are not part of the shipped install/update execution path.
#>
[CmdletBinding()]
param(
    [string]$Root = ""
)
Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
if ([string]::IsNullOrWhiteSpace($Root)) { $Root = Split-Path -Parent $PSScriptRoot }

function Strip-RustLine {
    param(
        [string]$Line,
        [ref]$InBlockComment,
        [ref]$InString,
        [ref]$RawHashes
    )
    $noComment = New-Object System.Text.StringBuilder
    $bracesOnly = New-Object System.Text.StringBuilder
    $len = $Line.Length
    $i = 0
    while ($i -lt $len) {
        $ch = $Line[$i]
        $next = if ($i + 1 -lt $len) { $Line[$i + 1] } else { [char]0 }

        if ($InBlockComment.Value -gt 0) {
            if ($ch -eq '/' -and $next -eq '*') {
                $InBlockComment.Value += 1
                $i += 2
            } elseif ($ch -eq '*' -and $next -eq '/') {
                $InBlockComment.Value -= 1
                $i += 2
            } else {
                $i += 1
            }
            continue
        }

        if ($RawHashes.Value -ge 0) {
            [void]$noComment.Append($ch)
            if ($ch -eq '"') {
                $h = 0
                while (($i + 1 + $h) -lt $len -and $Line[$i + 1 + $h] -eq '#') { $h += 1 }
                if ($h -ge $RawHashes.Value) {
                    for ($k = 0; $k -lt $RawHashes.Value; $k++) { [void]$noComment.Append('#') }
                    $i += 1 + $RawHashes.Value
                    $RawHashes.Value = -1
                    continue
                }
            }
            $i += 1
            continue
        }

        if ($InString.Value) {
            [void]$noComment.Append($ch)
            if ($ch -eq '\' -and ($i + 1) -lt $len) {
                [void]$noComment.Append($next)
                $i += 2
                continue
            }
            if ($ch -eq '"') {
                $InString.Value = $false
            }
            $i += 1
            continue
        }

        # Start of line comment
        if ($ch -eq '/' -and $next -eq '/') {
            break
        }
        # Start of block comment (Rust supports nested /* /* */ */)
        if ($ch -eq '/' -and $next -eq '*') {
            $InBlockComment.Value = 1
            $i += 2
            continue
        }
        # Start of raw string r"..." / r#"..."# / br#"..."#
        if ($ch -eq 'r' -or ($ch -eq 'b' -and $next -eq 'r')) {
            $j = if ($ch -eq 'b') { $i + 2 } else { $i + 1 }
            $prevOk = ($i -eq 0) -or -not ($Line[$i - 1] -match '[A-Za-z0-9_]')
            if ($prevOk -and $j -lt $len) {
                $hashes = 0
                while (($j + $hashes) -lt $len -and $Line[$j + $hashes] -eq '#') { $hashes += 1 }
                if (($j + $hashes) -lt $len -and $Line[$j + $hashes] -eq '"') {
                    for ($k = $i; $k -le ($j + $hashes); $k++) { [void]$noComment.Append($Line[$k]) }
                    $RawHashes.Value = $hashes
                    $i = $j + $hashes + 1
                    continue
                }
            }
        }
        # Start of regular string literal
        if ($ch -eq '"') {
            [void]$noComment.Append($ch)
            $InString.Value = $true
            $i += 1
            continue
        }
        # Char literal (avoid confusing lifetimes like 'a with '{' / '}')
        if ($ch -eq "'") {
            if (($i + 2) -lt $len -and $Line[$i + 1] -ne '\' -and $Line[$i + 2] -eq "'") {
                [void]$noComment.Append($Line.Substring($i, 3))
                $i += 3
                continue
            }
            if (($i + 3) -lt $len -and $Line[$i + 1] -eq '\' -and $Line[$i + 3] -eq "'") {
                [void]$noComment.Append($Line.Substring($i, 4))
                $i += 4
                continue
            }
            if (($i + 1) -lt $len -and $Line[$i + 1] -eq '\') {
                $end = $Line.IndexOf("'", $i + 2)
                if ($end -gt $i -and ($end - $i) -le 12) {
                    [void]$noComment.Append($Line.Substring($i, $end - $i + 1))
                    $i = $end + 1
                    continue
                }
            }
        }

        [void]$noComment.Append($ch)
        [void]$bracesOnly.Append($ch)
        $i += 1
    }

    return [pscustomobject]@{
        Code   = $noComment.ToString()
        Braces = $bracesOnly.ToString()
    }
}

$violations = New-Object System.Collections.Generic.List[string]
$runtimeFiles = New-Object System.Collections.Generic.List[string]

$srcDir = Join-Path $Root "src-tauri\src"
if (Test-Path -LiteralPath $srcDir -PathType Container) {
    foreach ($f in @(Get-ChildItem -LiteralPath $srcDir -Recurse -Filter "*.rs" -File | Sort-Object FullName)) {
        $runtimeFiles.Add($f.FullName.Substring($Root.Length + 1))
    }
} else {
    $violations.Add("missing runtime dir: src-tauri\src")
}
foreach ($rel in @("src-tauri\build.rs", "installer\setup.nsi")) {
    $runtimeFiles.Add($rel)
}

$forbiddenPattern = '(?i)\bpowershell\b|\bpwsh\b|\bwscript\b|\bcscript\b|\bmshta\b|\.ps1\b|\.psm1\b|\bcmd(\.exe)?\s+/c\b|Command::new\s*\(\s*"(powershell|pwsh|cmd|wscript|cscript|mshta)(\.exe)?"'

foreach ($rel in $runtimeFiles) {
    $path = Join-Path $Root $rel
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        $violations.Add("missing runtime file: $rel")
        continue
    }
    $isRs = $rel.EndsWith(".rs", [System.StringComparison]::OrdinalIgnoreCase)
    $isNsi = $rel.EndsWith(".nsi", [System.StringComparison]::OrdinalIgnoreCase)
    $lineNo = 0
    $pendingCfgTest = $false
    $cfgTestDepth = 0
    $inCfgTest = $false
    $inBlockComment = 0
    $inString = $false
    $rawHashes = -1

    foreach ($line in Get-Content -LiteralPath $path -Encoding UTF8) {
        $lineNo += 1
        $checkText = $line
        if ($isRs) {
            $stripped = Strip-RustLine -Line $line -InBlockComment ([ref]$inBlockComment) -InString ([ref]$inString) -RawHashes ([ref]$rawHashes)
            $code = $stripped.Code
            $braces = $stripped.Braces
            $trimmed = $braces.Trim()

            if ($inCfgTest) {
                $opens = ([regex]::Matches($braces, "\{")).Count
                $closes = ([regex]::Matches($braces, "\}")).Count
                $cfgTestDepth += ($opens - $closes)
                if ($cfgTestDepth -le 0) {
                    $inCfgTest = $false
                    $cfgTestDepth = 0
                }
                continue
            }
            if ($trimmed -match "^#\[cfg\((?:test|all\(test\b)") {
                $pendingCfgTest = $true
                continue
            }
            if ($pendingCfgTest) {
                if ($trimmed.StartsWith("#[") -or $trimmed -eq "") {
                    continue
                }
                $opens = ([regex]::Matches($braces, "\{")).Count
                $closes = ([regex]::Matches($braces, "\}")).Count
                if ($opens -gt 0) {
                    $pendingCfgTest = $false
                    $cfgTestDepth = $opens - $closes
                    if ($cfgTestDepth -gt 0) { $inCfgTest = $true }
                    continue
                }
                if ($trimmed.EndsWith(";")) {
                    $pendingCfgTest = $false
                }
                continue
            }
            $checkText = $code
            if ([string]::IsNullOrWhiteSpace($checkText)) { continue }
        } elseif ($isNsi) {
            $trimmed = $line.Trim()
            if ($trimmed.StartsWith(";") -or $trimmed.StartsWith("#")) { continue }
        }

        if ($checkText -match $forbiddenPattern) {
            $violations.Add(("runtime PowerShell/script-host reference {0}:{1}: {2}" -f $rel, $lineNo, $checkText.Trim()))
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
            $ascii = [Text.Encoding]::ASCII.GetString($bytes)
            $utf16 = [Text.Encoding]::Unicode.GetString($bytes)
            if ($ascii -match "(?i)powershell\.exe" -or $utf16 -match "(?i)powershell\.exe") {
                $violations.Add("payload command references powershell.exe: " + $f.Name)
            }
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
