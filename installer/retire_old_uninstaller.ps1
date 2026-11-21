param(
    [Parameter(Mandatory = $true)][string]$NewDir,
    [string]$PreviousDir = "",
    [string]$RegistryInstallDir = "",
    [string]$Version = "1.2.23",
    [switch]$Apply,
    [switch]$Undo
)
$ErrorActionPreference = "Stop"
function Normalize-Dir([string]$p) {
    if ([string]::IsNullOrWhiteSpace($p)) { return "" }
    return [IO.Path]::GetFullPath($p).TrimEnd([IO.Path]::DirectorySeparatorChar, [IO.Path]::AltDirectorySeparatorChar)
}
$new = Normalize-Dir $NewDir
$prev = Normalize-Dir $PreviousDir
if ($Undo) {
    if ($prev -eq "") { Write-Output "RETIRE_UNDO_SKIP=NO_PREVIOUS"; exit 10 }
    $retired = Join-Path $prev "Uninstall.exe.retired-$Version"
    $original = Join-Path $prev "Uninstall.exe"
    if (-not (Test-Path -LiteralPath $retired -PathType Leaf)) { Write-Output "RETIRE_UNDO_SKIP=NO_RETIRED"; exit 13 }
    if (Test-Path -LiteralPath $original) { Write-Output "RETIRE_UNDO_SKIP=ORIGINAL_EXISTS"; exit 14 }
    try {
        Rename-Item -LiteralPath $retired -NewName "Uninstall.exe" -ErrorAction Stop
        Write-Output "RETIRE_UNDO_OK=$original"
        exit 0
    } catch {
        Write-Output ("RETIRE_UNDO_FAIL=" + $_.Exception.Message)
        exit 2
    }
}
if ($Undo) {
    if ($prev -eq "") { Write-Output "RETIRE_UNDO_SKIP=NO_PREVIOUS"; exit 10 }
    $retired = Join-Path $prev "Uninstall.exe.retired-$Version"
    $original = Join-Path $prev "Uninstall.exe"
    if (-not (Test-Path -LiteralPath $retired -PathType Leaf)) { Write-Output "RETIRE_UNDO_SKIP=NO_RETIRED"; exit 13 }
    if (Test-Path -LiteralPath $original) { Write-Output "RETIRE_UNDO_SKIP=ORIGINAL_EXISTS"; exit 14 }
    try {
        Rename-Item -LiteralPath $retired -NewName "Uninstall.exe" -ErrorAction Stop
        Write-Output "RETIRE_UNDO_OK=$original"
        exit 0
    } catch {
        Write-Output ("RETIRE_UNDO_FAIL=" + $_.Exception.Message)
        exit 2
    }
}
if ($prev -eq "" -and -not [string]::IsNullOrWhiteSpace($RegistryInstallDir)) {
    $candidate = Normalize-Dir $RegistryInstallDir
    if (Test-Path -LiteralPath (Join-Path $candidate "Shisui.exe") -PathType Leaf) { $prev = $candidate }
}
if ($prev -eq "") { Write-Output "RETIRE_SKIP=NO_PREVIOUS"; exit 10 }
if ($new -eq "") { Write-Output "RETIRE_FAIL=NO_NEW_DIR"; exit 12 }
if ($prev.Equals($new, [System.StringComparison]::OrdinalIgnoreCase)) { Write-Output "RETIRE_SKIP=SAME_DIR"; exit 11 }
if (-not (Test-Path -LiteralPath (Join-Path $new "Shisui.exe") -PathType Leaf)) { Write-Output "RETIRE_FAIL=NEW_EXE_MISSING"; exit 12 }
$oldUninstall = Join-Path $prev "Uninstall.exe"
if (-not (Test-Path -LiteralPath $oldUninstall -PathType Leaf)) { Write-Output "RETIRE_SKIP=NO_OLD_UNINSTALLER"; exit 13 }
$retired = Join-Path $prev "Uninstall.exe.retired-$Version"
if (-not $Apply) { Write-Output "RETIRE_WOULD_RENAME=$oldUninstall"; exit 0 }
try {
    Rename-Item -LiteralPath $oldUninstall -NewName "Uninstall.exe.retired-$Version" -ErrorAction Stop
    Write-Output "RETIRE_OK=$retired"
    exit 0
} catch {
    Write-Output ("RETIRE_FAIL=" + $_.Exception.Message)
    exit 2
}
