# 发布链共用工具（C3）：dist 绝对路径、目录边界、工具定位、成对提交。
# 由 build_release.ps1 / publish_update.ps1 点源加载；本文件不执行任何构建或删除操作。

$ErrorActionPreference = "Stop"

function Resolve-ReleaseDist {
    param([string]$Path)
    if ([string]::IsNullOrWhiteSpace($Path)) {
        throw "dist 路径为空"
    }
    if (-not [IO.Path]::IsPathRooted($Path)) {
        $Path = Join-Path (Get-Location).ProviderPath $Path
    }
    $full = [IO.Path]::GetFullPath($Path)
    if (-not (Test-Path -LiteralPath $full)) {
        New-Item -ItemType Directory -Force -Path $full | Out-Null
    }
    return (Resolve-Path -LiteralPath $full).Path.TrimEnd([IO.Path]::DirectorySeparatorChar, [IO.Path]::AltDirectorySeparatorChar)
}

# 目录边界：必须等于根目录或位于“根目录 + 分隔符”之下。
# 不能只用 StartsWith(root)：同前缀兄弟目录（dist-evil）会绕过。
function Assert-PathInside {
    param([string]$Root, [string]$Path, [string]$What = "路径")
    if ([string]::IsNullOrWhiteSpace($Root) -or [string]::IsNullOrWhiteSpace($Path)) {
        throw "$What 路径为空"
    }
    $rootFull = [IO.Path]::GetFullPath($Root).TrimEnd([IO.Path]::DirectorySeparatorChar, [IO.Path]::AltDirectorySeparatorChar)
    $pathFull = [IO.Path]::GetFullPath($Path).TrimEnd([IO.Path]::DirectorySeparatorChar, [IO.Path]::AltDirectorySeparatorChar)
    if ($pathFull.Equals($rootFull, [System.StringComparison]::OrdinalIgnoreCase)) {
        return
    }
    $prefix = $rootFull + [IO.Path]::DirectorySeparatorChar
    if (-not $pathFull.StartsWith($prefix, [System.StringComparison]::OrdinalIgnoreCase)) {
        throw "$What 不在允许的根目录内，拒绝操作：$pathFull（root=$rootFull）"
    }
}

function Find-ReleaseTool {
    param([string]$Name, [string[]]$Candidates = @())
    $cmd = Get-Command $Name -ErrorAction SilentlyContinue
    if ($cmd -and $cmd.Source) { return $cmd.Source }
    foreach ($candidate in $Candidates) {
        if ($candidate -and (Test-Path -LiteralPath $candidate -PathType Leaf)) {
            return $candidate
        }
    }
    return $null
}

function Get-ReleaseSourceCommit {
    param([string]$Root, [switch]$AllowDirty)
    Push-Location $Root
    try {
        $commit = (& git rev-parse HEAD 2>$null | Out-String).Trim()
        if ($commit -notmatch '^[0-9a-f]{40}$') {
            throw "无法取得源码提交（git rev-parse HEAD 失败或非 40 位哈希）：'$commit'"
        }
        $dirtyText = (& git status --porcelain 2>$null | Out-String).Trim()
        $clean = [string]::IsNullOrWhiteSpace($dirtyText)
        if (-not $clean -and -not $AllowDirty) {
            throw "工作区不干净，拒绝构建（请先提交或清理；构建必须绑定干净输入）：$dirtyText"
        }
        return [ordered]@{ commit = $commit; clean = $clean; dirty = $dirtyText }
    } finally {
        Pop-Location
    }
}

# 成组提交安装包、清单与正式 payload：先复制备份，再切换；任一步失败恢复整组。
function Publish-BuildPair {
    param(
        [string]$TempSetup,
        [string]$FinalSetup,
        [string]$TempManifest,
        [string]$FinalManifest,
        [string]$ExpectedSha256,
        [string]$TempPayload = "",
        [string]$FinalPayload = "",
        [string]$FailStage = "",
        [string]$RestoreFail = ""
    )
    $parent = Split-Path -Parent $FinalSetup
    $backupDir = Join-Path $parent (".shisui-backup-" + [guid]::NewGuid().ToString("N"))
    $hadSetup = Test-Path -LiteralPath $FinalSetup -PathType Leaf
    $hadManifest = Test-Path -LiteralPath $FinalManifest -PathType Leaf
    $hasPayload = ($TempPayload -ne "" -and $FinalPayload -ne "")
    $hadPayload = $hasPayload -and (Test-Path -LiteralPath $FinalPayload -PathType Container)
    $backupSetup = Join-Path $backupDir "setup.exe"
    $backupManifest = Join-Path $backupDir "manifest.json"
    $backupPayload = Join-Path $backupDir "payload"
    $oldSetupHash = if ($hadSetup) { (Get-FileHash -LiteralPath $FinalSetup -Algorithm SHA256).Hash.ToLowerInvariant() } else { "" }
    $oldManifestHash = if ($hadManifest) { (Get-FileHash -LiteralPath $FinalManifest -Algorithm SHA256).Hash.ToLowerInvariant() } else { "" }
    $oldPayloadHash = if ($hadPayload) { (Get-FileHash -LiteralPath (Join-Path $FinalPayload "Shisui.exe") -Algorithm SHA256).Hash.ToLowerInvariant() } else { "" }
    $cleanupBackup = $false
    $commitStarted = $false
    New-Item -ItemType Directory -Force -Path $backupDir | Out-Null
    try {
        if ($FailStage -eq "backup-setup") { throw "（测试钩子）FailStage=backup-setup：第一次备份失败，正式位置不得改变。" }
        if ($hadSetup) { Copy-Item -LiteralPath $FinalSetup -Destination $backupSetup -Force }
        if ($FailStage -eq "backup-manifest") { throw "（测试钩子）FailStage=backup-manifest：第二次备份失败，正式位置不得改变。" }
        if ($hadManifest) { Copy-Item -LiteralPath $FinalManifest -Destination $backupManifest -Force }
        if ($hadPayload) { Copy-Item -LiteralPath $FinalPayload -Destination $backupPayload -Recurse -Force }
        if ($hadSetup -and -not (Test-Path -LiteralPath $backupSetup -PathType Leaf)) { throw "旧安装包备份缺失" }
        if ($hadManifest -and -not (Test-Path -LiteralPath $backupManifest -PathType Leaf)) { throw "旧清单备份缺失" }
        if ($hadPayload -and -not (Test-Path -LiteralPath $backupPayload -PathType Container)) { throw "旧 payload 备份缺失" }
        if ($FailStage -eq "payload") { throw "（测试钩子）FailStage=payload：暂存 payload 完成后失败，正式三件必须保持原样。" }

        $commitStarted = $true
        if ($hadPayload) { Move-Item -LiteralPath $FinalPayload -Destination (Join-Path $backupDir "payload.old") -Force }
        if ($hasPayload) { Move-Item -LiteralPath $TempPayload -Destination $FinalPayload -Force }
        if ($hadSetup) { Move-Item -LiteralPath $FinalSetup -Destination (Join-Path $backupDir "setup.old") -Force }
        Move-Item -LiteralPath $TempSetup -Destination $FinalSetup -Force
        if ($FailStage -eq "switch") {
            throw "（测试钩子）FailStage=switch：安装包已切换、清单尚未切换，必须回滚整组产物。"
        }
        if ($hadManifest) { Move-Item -LiteralPath $FinalManifest -Destination (Join-Path $backupDir "manifest.old") -Force }
        Move-Item -LiteralPath $TempManifest -Destination $FinalManifest -Force
        $actual = (Get-FileHash -LiteralPath $FinalSetup -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($actual -ne $ExpectedSha256.ToLowerInvariant()) {
            throw "提交后安装包哈希不一致：期望 $ExpectedSha256，实际 $actual"
        }
        $manifest = Get-Content -LiteralPath $FinalManifest -Raw -Encoding UTF8 | ConvertFrom-Json
        if ([string]$manifest.sha256 -ne $actual) {
            throw "提交后清单哈希与安装包不一致，回滚"
        }
        if ($hasPayload) {
            $payloadExe = Join-Path $FinalPayload "Shisui.exe"
            if (-not (Test-Path -LiteralPath $payloadExe -PathType Leaf)) { throw "提交后正式 payload 缺少 Shisui.exe，回滚" }
            if ([string]$manifest.payload_exe_sha256 -ne (Get-FileHash -LiteralPath $payloadExe -Algorithm SHA256).Hash.ToLowerInvariant()) { throw "提交后正式 payload 哈希与清单不一致，回滚" }
        }
        $cleanupBackup = $true
    } catch {
        $original = $_
        $restoreErrors = @()
        if ($commitStarted) {
            # 删除半成品；即使删除失败也继续尝试恢复，不因第一项异常跳过后续。
            try { if ($hasPayload -and (Test-Path -LiteralPath $FinalPayload)) { Remove-Item -LiteralPath $FinalPayload -Recurse -Force } } catch { $restoreErrors += "删除新 payload 失败：$($_.Exception.Message)" }
            try { if (Test-Path -LiteralPath $FinalSetup) { Remove-Item -LiteralPath $FinalSetup -Force } } catch { $restoreErrors += "删除新 setup 失败：$($_.Exception.Message)" }
            try { if (Test-Path -LiteralPath $FinalManifest) { Remove-Item -LiteralPath $FinalManifest -Force } } catch { $restoreErrors += "删除新 manifest 失败：$($_.Exception.Message)" }

            if ($hadSetup) {
                if ($RestoreFail -eq "setup") { $restoreErrors += "恢复 setup 失败（测试注入）" }
                elseif (Test-Path -LiteralPath $backupSetup) {
                    try { Copy-Item -LiteralPath $backupSetup -Destination $FinalSetup -Force } catch { $restoreErrors += "恢复 setup 失败：$($_.Exception.Message)" }
                } else { $restoreErrors += "恢复 setup 失败：备份缺失" }
            }
            if ($hadManifest) {
                if ($RestoreFail -eq "manifest") { $restoreErrors += "恢复 manifest 失败（测试注入）" }
                elseif (Test-Path -LiteralPath $backupManifest) {
                    try { Copy-Item -LiteralPath $backupManifest -Destination $FinalManifest -Force } catch { $restoreErrors += "恢复 manifest 失败：$($_.Exception.Message)" }
                } else { $restoreErrors += "恢复 manifest 失败：备份缺失" }
            }
            if ($hadPayload) {
                if ($RestoreFail -eq "payload") { $restoreErrors += "恢复 payload 失败（测试注入）" }
                elseif (Test-Path -LiteralPath $backupPayload) {
                    try { Copy-Item -LiteralPath $backupPayload -Destination $FinalPayload -Recurse -Force } catch { $restoreErrors += "恢复 payload 失败：$($_.Exception.Message)" }
                } else { $restoreErrors += "恢复 payload 失败：备份缺失" }
            }

            # 恢复后核验三件路径与旧哈希；不完整时保留备份供人工恢复。
            if ($hadSetup -and (( -not (Test-Path -LiteralPath $FinalSetup -PathType Leaf)) -or ((Get-FileHash -LiteralPath $FinalSetup -Algorithm SHA256).Hash.ToLowerInvariant() -ne $oldSetupHash))) { $restoreErrors += "setup 恢复后哈希/路径不一致" }
            if ($hadManifest -and (( -not (Test-Path -LiteralPath $FinalManifest -PathType Leaf)) -or ((Get-FileHash -LiteralPath $FinalManifest -Algorithm SHA256).Hash.ToLowerInvariant() -ne $oldManifestHash))) { $restoreErrors += "manifest 恢复后哈希/路径不一致" }
            if ($hadPayload -and (( -not (Test-Path -LiteralPath (Join-Path $FinalPayload "Shisui.exe") -PathType Leaf)) -or ((Get-FileHash -LiteralPath (Join-Path $FinalPayload "Shisui.exe") -Algorithm SHA256).Hash.ToLowerInvariant() -ne $oldPayloadHash))) { $restoreErrors += "payload 恢复后哈希/路径不一致" }

            if ($restoreErrors.Count -gt 0) {
                $diag = $restoreErrors -join "；"
                throw "回滚不完整，已保留完整备份：$backupDir；$diag；原始错误：$($original.Exception.Message)"
            }
        }
        $cleanupBackup = $true
        throw $original
    } finally {
        if ($cleanupBackup -and (Test-Path -LiteralPath $backupDir)) { Remove-Item -LiteralPath $backupDir -Recurse -Force -ErrorAction SilentlyContinue }
    }
}

# 无副作用自检：含空格路径、相对路径、同前缀兄弟路径。
function Test-ReleasePathGuard {
    $base = Join-Path ([IO.Path]::GetTempPath()) ("shisui path guard " + [guid]::NewGuid().ToString("N"))
    try {
        $dist = Join-Path $base "dist with spaces"
        New-Item -ItemType Directory -Force -Path (Join-Path $dist "payload") | Out-Null
        New-Item -ItemType Directory -Force -Path "$dist-evil" | Out-Null
        $root = Resolve-ReleaseDist $dist
        Assert-PathInside $root (Join-Path $root "payload") "payload"
        $relativeOk = $false
        Push-Location $base
        try {
            $rel = Resolve-ReleaseDist "dist with spaces"
            $expectedRel = [IO.Path]::GetFullPath((Join-Path $base "dist with spaces")).TrimEnd([IO.Path]::DirectorySeparatorChar)
            if ($rel -ne $expectedRel) { throw "相对路径解析不等于调用时工作目录下的绝对路径：$rel != $expectedRel" }
            Assert-PathInside $rel (Join-Path $rel "payload") "payload-relative"
            $relativeOk = $true
        } finally { Pop-Location }
        $siblingRejected = $false
        try {
            Assert-PathInside $root (Join-Path "$dist-evil" "payload") "sibling"
        } catch { $siblingRejected = $true }
        if (-not $relativeOk -or -not $siblingRejected) {
            throw "路径守卫自检失败：relative=$relativeOk siblingRejected=$siblingRejected"
        }
        Write-Output "PATH_GUARD_OK"
    } finally {
        if (Test-Path -LiteralPath $base) { Remove-Item -LiteralPath $base -Recurse -Force -ErrorAction SilentlyContinue }
    }
}
