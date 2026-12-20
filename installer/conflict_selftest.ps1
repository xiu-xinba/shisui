# C2.1 生产冲突助手：逐路径归属，不因注册/标记放行整目录。
param(
    # 1.2.16 真实载荷目录；缺省沿用本机路径，可用参数或环境变量覆盖。
    [string]$Payload1216 = ""
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $root "target\test-tmp\c2-conflict"
if (Test-Path -LiteralPath $dir) { Remove-Item -LiteralPath $dir -Recurse -Force }
New-Item -ItemType Directory -Force -Path $dir | Out-Null
try {
$failed = 0
function Fail([string]$m) { Write-Output "C2_CONFLICT_FAIL: $m"; $script:failed++ }
$helper = if ($env:SHISUI_HELPER_EXE) { $env:SHISUI_HELPER_EXE } else { Join-Path $root "src-tauri\target\debug\shisui-setup-helper.exe" }
if (-not (Test-Path -LiteralPath $helper -PathType Leaf)) { throw "未找到原生 helper：$helper；请先构建 shisui-setup-helper" }
function Run([string]$r, [int]$owned, [int]$legacy = 0) {
    return Run-WithLegacySelfTest $r $owned $legacy
}
function HashOf([string]$p) { if (Test-Path -LiteralPath $p -PathType Leaf) { return (Get-FileHash $p -Algorithm SHA256).Hash.ToLowerInvariant() } return "" }
function WriteLines([string]$p, [string[]]$lines) { [IO.File]::WriteAllText($p, ($lines -join [Environment]::NewLine), (New-Object Text.UTF8Encoding($false))) }
function New-SyntheticExe([string]$path, [string]$version) {
    $parent = Split-Path -Parent $path
    if (-not (Test-Path -LiteralPath $parent)) { New-Item -ItemType Directory -Force -Path $parent | Out-Null }
    Add-Type -TypeDefinition @"
using System.Reflection;
[assembly: AssemblyFileVersion("$version")]
public class ShisuiSyntheticStub { public static void Main() {} }
"@ -OutputAssembly $path -OutputType ConsoleApplication
}
function Run-WithLegacySelfTest([string]$r, [int]$owned, [int]$legacy = 0, [string]$payloadList = "", [string]$pendingVer = "", [string]$h1216 = "", [string]$h1215 = "") {
    $argsList = @("check-install-conflict", "-Root", $r, "-Owned", $owned, "-LegacyOwned", $legacy)
    if ($payloadList -ne "") { $argsList += @("-PayloadList", $payloadList) }
    if ($pendingVer -ne "") { $argsList += @("-PendingVersion", $pendingVer) }
    if ($h1216 -ne "" -or $h1215 -ne "") {
        $argsList += "-SelfTest"
        if ($h1216 -ne "") { $argsList += @("-SelfTest1216Hash", $h1216) }
        if ($h1215 -ne "") { $argsList += @("-SelfTest1215Hash", $h1215) }
    }
    $oldPref = $ErrorActionPreference
    try {
        $ErrorActionPreference = "Continue"
        $out = & $helper @argsList 2>&1
        $code = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $oldPref
    }
    return @{ Code = $code; Out = ($out -join [Environment]::NewLine) }
}

$empty = Join-Path $dir "empty"
New-Item -ItemType Directory -Force -Path $empty | Out-Null
$r = Run $empty 0
if ($r.Code -ne 0) { Fail "空目录应允许，实际 $($r.Code)：$($r.Out)" }

$plain = Join-Path $dir "plain-user"
New-Item -ItemType Directory -Force -Path $plain | Out-Null
[IO.File]::WriteAllText((Join-Path $plain "Shisui.exe"), "USER-FILE", (New-Object Text.UTF8Encoding($false)))
$before = HashOf (Join-Path $plain "Shisui.exe")
$r = Run $plain 0
if ($r.Code -ne 2) { Fail "普通用户文件应冲突，实际 $($r.Code)" }
if ((HashOf (Join-Path $plain "Shisui.exe")) -ne $before) { Fail "冲突预检改写了用户文件" }

$stale = Join-Path $dir "stale-registry"
New-Item -ItemType Directory -Force -Path $stale | Out-Null
[IO.File]::WriteAllText((Join-Path $stale "foreign.txt"), "KEEP", (New-Object Text.UTF8Encoding($false)))
$before = HashOf (Join-Path $stale "foreign.txt")
$r = Run $stale 1
if ($r.Code -ne 2) { Fail "陈旧注册路径的外来文件应冲突，实际 $($r.Code)" }
if ((HashOf (Join-Path $stale "foreign.txt")) -ne $before) { Fail "陈旧注册路径冲突改写了外来文件" }

$modern = Join-Path $dir "modern"
New-Item -ItemType Directory -Force -Path (Join-Path $modern "assets") | Out-Null
[IO.File]::WriteAllText((Join-Path $modern "Shisui.exe"), "OLD", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $modern "README.txt"), "OLD", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $modern "assets\a.txt"), "OLD", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $modern ".shisui-owned"), "owned", (New-Object Text.UTF8Encoding($false)))
WriteLines (Join-Path $modern ".shisui-files") @("Shisui.exe", "README.txt", "assets\a.txt")
WriteLines (Join-Path $modern ".shisui-dirs") @("assets")
$r = Run $modern 1
if ($r.Code -ne 0) { Fail "有效现代安装应允许，实际 $($r.Code)：$($r.Out)" }

[IO.File]::WriteAllText((Join-Path $modern "CangMou.exe"), "USER-CANGMOU", (New-Object Text.UTF8Encoding($false)))
$before = HashOf (Join-Path $modern "CangMou.exe")
$r = Run $modern 1
if ($r.Code -ne 2) { Fail "现代目录中的 CangMou.exe 应冲突，实际 $($r.Code)" }
if ((HashOf (Join-Path $modern "CangMou.exe")) -ne $before) { Fail "CangMou.exe 冲突时被改写" }
# 生产旧逻辑会把 PreviousShisuiDir==INSTDIR 传成 LegacyOwned=1；现代收据仍不得放行。
$r = Run $modern 1 1
if ($r.Code -ne 2) { Fail "现代收据 + LegacyOwned=1 仍应冲突，实际 $($r.Code)" }
if ((HashOf (Join-Path $modern "CangMou.exe")) -ne $before) { Fail "LegacyOwned=1 时 CangMou.exe 被改写" }
Remove-Item -LiteralPath (Join-Path $modern "CangMou.exe") -Force
# 1.2.30 真实目录遗留的旧 OCR 模型：允许存在且保持原样。
New-Item -ItemType Directory -Force -Path (Join-Path $modern "assets\ocr") | Out-Null
$oldAsset = Join-Path $modern "assets\ocr\ch_ppocr_mobile_v2.0_cls_infer.onnx"
[IO.File]::WriteAllText($oldAsset, "OLD-OCR", (New-Object Text.UTF8Encoding($false)))
$oldAssetHash = HashOf $oldAsset
$r = Run $modern 1
if ($r.Code -ne 0) { Fail "现代目录遗留旧 OCR 模型应允许，实际 $($r.Code)：$($r.Out)" }
if ((HashOf $oldAsset) -ne $oldAssetHash) { Fail "旧 OCR 模型被改写" }

$single = Join-Path $dir "single-marker"
New-Item -ItemType Directory -Force -Path $single | Out-Null
[IO.File]::WriteAllText((Join-Path $single ".shisui-owned"), "owned", (New-Object Text.UTF8Encoding($false)))
$r = Run $single 1
if ($r.Code -ne 2) { Fail "只有单一标记应拒绝，实际 $($r.Code)" }

$broken = Join-Path $dir "broken-manifest"
New-Item -ItemType Directory -Force -Path $broken | Out-Null
[IO.File]::WriteAllText((Join-Path $broken "Shisui.exe"), "KEEP", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $broken ".shisui-owned"), "owned", (New-Object Text.UTF8Encoding($false)))
WriteLines (Join-Path $broken ".shisui-files") @("Shisui.exe", "..\outside")
$r = Run $broken 1
if ($r.Code -ne 2) { Fail "损坏清单应拒绝，实际 $($r.Code)" }
if (-not (Test-Path -LiteralPath (Join-Path $broken "Shisui.exe"))) { Fail "损坏清单预检删除了文件" }

$old = Join-Path $dir "old-inplace"
New-Item -ItemType Directory -Force -Path $old | Out-Null
foreach ($n in @("Shisui.exe", "CangMou.exe", "README.txt")) { [IO.File]::WriteAllText((Join-Path $old $n), "OLD", (New-Object Text.UTF8Encoding($false))) }
$r = Run $old 1 1
if ($r.Code -ne 2) { Fail "无标记/非可信旧版应拒绝，实际 $($r.Code)" }
if (-not (Test-Path -LiteralPath (Join-Path $old "Shisui.exe"))) { Fail "非可信旧版预检删除了文件" }

# 9) 可信 1.2.16：标记 + 实际二进制哈希 + 归档清单 → 原位升级允许（无外部路径时使用合成夹具）。
$useReal1216 = $false
$oldSrc = ""
if ($Payload1216 -and (Test-Path -LiteralPath (Join-Path $Payload1216 "Shisui.exe") -PathType Leaf)) {
    $oldSrc = $Payload1216
    $useReal1216 = $true
} elseif ($env:SHISUI_SELFTEST_1216_PAYLOAD -and (Test-Path -LiteralPath (Join-Path $env:SHISUI_SELFTEST_1216_PAYLOAD "Shisui.exe") -PathType Leaf)) {
    $oldSrc = $env:SHISUI_SELFTEST_1216_PAYLOAD
    $useReal1216 = $true
} else {
    $oldSrc = Join-Path $dir "synth-1216-payload"
    New-Item -ItemType Directory -Force -Path (Join-Path $oldSrc "assets\ocr") | Out-Null
    New-SyntheticExe (Join-Path $oldSrc "Shisui.exe") "1.2.16"
    [IO.File]::WriteAllText((Join-Path $oldSrc "README.txt"), "README-1.2.16", (New-Object Text.UTF8Encoding($false)))
    [IO.File]::WriteAllText((Join-Path $oldSrc "Uninstall.exe"), "UNINST-1.2.16", (New-Object Text.UTF8Encoding($false)))
    [IO.File]::WriteAllText((Join-Path $oldSrc "assets\ocr\ppocr_keys_v1.txt"), "KEYS-1.2.16", (New-Object Text.UTF8Encoding($false)))
}
$hash1216 = if ($useReal1216) { "" } else { HashOf (Join-Path $oldSrc "Shisui.exe") }

$synth1215 = Join-Path $dir "synth-1215-payload"
New-Item -ItemType Directory -Force -Path $synth1215 | Out-Null
New-SyntheticExe (Join-Path $synth1215 "Shisui.exe") "1.2.15"
[IO.File]::WriteAllText((Join-Path $synth1215 "README.txt"), "README-1.2.15", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $synth1215 "Uninstall.exe"), "UNINST-1.2.15", (New-Object Text.UTF8Encoding($false)))
$hash1215 = HashOf (Join-Path $synth1215 "Shisui.exe")

$old1216 = Join-Path $dir "old-1216"
New-Item -ItemType Directory -Force -Path (Join-Path $old1216 "assets\ocr") | Out-Null
Copy-Item (Join-Path $oldSrc "Shisui.exe") (Join-Path $old1216 "Shisui.exe") -Force
Copy-Item (Join-Path $oldSrc "README.txt") (Join-Path $old1216 "README.txt") -Force
Copy-Item (Join-Path $oldSrc "Uninstall.exe") (Join-Path $old1216 "Uninstall.exe") -Force
Copy-Item (Join-Path $oldSrc "assets\ocr\ppocr_keys_v1.txt") (Join-Path $old1216 "assets\ocr\ppocr_keys_v1.txt") -Force
[IO.File]::WriteAllText((Join-Path $old1216 ".shisui-owned"), "installed by 拾穗 Setup 1.2.16", (New-Object Text.UTF8Encoding($false)))
$r = Run-WithLegacySelfTest $old1216 1 1 "" "" $hash1216 $hash1215
if ($r.Code -ne 0) { Fail "可信 1.2.16 原位升级应允许，实际 $($r.Code)：$($r.Out)" }
# 同名 CangMou.exe 不在 1.2.16 清单内：必须冲突且保留。
[IO.File]::WriteAllText((Join-Path $old1216 "CangMou.exe"), "USER-CANGMOU", (New-Object Text.UTF8Encoding($false)))
$before = HashOf (Join-Path $old1216 "CangMou.exe")
$r = Run-WithLegacySelfTest $old1216 1 1 "" "" $hash1216 $hash1215
if ($r.Code -ne 2) { Fail "1.2.16 目录中的同名 CangMou.exe 应冲突，实际 $($r.Code)" }
if ((HashOf (Join-Path $old1216 "CangMou.exe")) -ne $before) { Fail "CangMou.exe 冲突时被改写" }

# 10) 只有标记、伪装成 1.2.16 的未知目录：拒绝。
$fake = Join-Path $dir "fake-1216"
New-Item -ItemType Directory -Force -Path $fake | Out-Null
[IO.File]::WriteAllText((Join-Path $fake ".shisui-owned"), "installed by 拾穗 Setup 1.2.16", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $fake "Shisui.exe"), "FAKE", (New-Object Text.UTF8Encoding($false)))
$r = Run-WithLegacySelfTest $fake 1 1 "" "" $hash1216 $hash1215
if ($r.Code -ne 2) { Fail "伪造 1.2.16 应拒绝，实际 $($r.Code)" }

# 11) 现代注册目录 + LegacyOwned=1，但 assets 清单外文件：拒绝。
$regModern = Join-Path $dir "registered-modern-extra"
New-Item -ItemType Directory -Force -Path (Join-Path $regModern "assets") | Out-Null
[IO.File]::WriteAllText((Join-Path $regModern "Shisui.exe"), "MODERN", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $regModern ".shisui-owned"), "owned", (New-Object Text.UTF8Encoding($false)))
WriteLines (Join-Path $regModern ".shisui-files") @("Shisui.exe")
WriteLines (Join-Path $regModern ".shisui-dirs") @("assets")
[IO.File]::WriteAllText((Join-Path $regModern "assets\extra.txt"), "USER", (New-Object Text.UTF8Encoding($false)))
$before = HashOf (Join-Path $regModern "assets\extra.txt")
$r = Run $regModern 1 1
if ($r.Code -ne 2) { Fail "现代注册目录清单外 assets 文件应拒绝，实际 $($r.Code)" }
if ((HashOf (Join-Path $regModern "assets\extra.txt")) -ne $before) { Fail "清单外 assets 文件被改写" }

# 12) 待完成状态：只允许当前载荷清单，未知用户文件仍拒绝。
$payloadList = Join-Path $dir "current-payload-install-files.txt"
WriteLines $payloadList @("Shisui.exe")
$pendingDir = Join-Path $dir "pending-retry"
New-Item -ItemType Directory -Force -Path $pendingDir | Out-Null
& $helper write-pending -Root $pendingDir -Version "1.4.0.10" -Stage pre_payload | Out-Null
if ($LASTEXITCODE -ne 0) { Fail "写 pending-retry 失败" }
[IO.File]::WriteAllText((Join-Path $pendingDir "Shisui.exe"), "PARTIAL", (New-Object Text.UTF8Encoding($false)))
$out = & $helper check-install-conflict -Root $pendingDir -Owned 0 -PayloadList $payloadList -PendingVersion "1.4.0.10" 2>&1
if ($LASTEXITCODE -ne 0) { Fail "待完成状态载荷清单应允许重试，实际 $LASTEXITCODE：$out" }
[IO.File]::WriteAllText((Join-Path $pendingDir "user-extra.txt"), "USER", (New-Object Text.UTF8Encoding($false)))
$before = HashOf (Join-Path $pendingDir "user-extra.txt")
$out = & $helper check-install-conflict -Root $pendingDir -Owned 0 -PayloadList $payloadList -PendingVersion "1.4.0.10" 2>&1
if ($LASTEXITCODE -ne 2) { Fail "待完成状态中的未知用户文件应拒绝，实际 $LASTEXITCODE" }
if ((HashOf (Join-Path $pendingDir "user-extra.txt")) -ne $before) { Fail "待完成状态冲突改写了用户文件" }

# 13) 空目录占用文件目标 / 文件占用目录目标：修改前拒绝。
$typeDir = Join-Path $dir "type-conflict"
New-Item -ItemType Directory -Force -Path $typeDir | Out-Null
[IO.File]::WriteAllText((Join-Path $typeDir ".shisui-owned"), "owned", (New-Object Text.UTF8Encoding($false)))
WriteLines (Join-Path $typeDir ".shisui-files") @("README.txt")
WriteLines (Join-Path $typeDir ".shisui-dirs") @("assets")
New-Item -ItemType Directory -Force -Path (Join-Path $typeDir "README.txt") | Out-Null
$r = Run $typeDir 1
if ($r.Code -ne 2) { Fail "空目录占用文件目标应拒绝，实际 $($r.Code)" }
Remove-Item (Join-Path $typeDir "README.txt") -Recurse -Force
[IO.File]::WriteAllText((Join-Path $typeDir "assets"), "FILE", (New-Object Text.UTF8Encoding($false)))
$r = Run $typeDir 1
if ($r.Code -ne 2) { Fail "文件占用目录目标应拒绝，实际 $($r.Code)" }

# 14) 陈旧注册路径只有同名 Uninstall.exe：拒绝，不能凭文件名放行。
$staleUn = Join-Path $dir "stale-uninstall"
New-Item -ItemType Directory -Force -Path $staleUn | Out-Null
[IO.File]::WriteAllText((Join-Path $staleUn "Uninstall.exe"), "FOREIGN", (New-Object Text.UTF8Encoding($false)))
$before = HashOf (Join-Path $staleUn "Uninstall.exe")
$r = Run $staleUn 1
if ($r.Code -ne 2) { Fail "陈旧注册路径同名 Uninstall.exe 应拒绝，实际 $($r.Code)" }
if ((HashOf (Join-Path $staleUn "Uninstall.exe")) -ne $before) { Fail "同名 Uninstall.exe 被改写" }

# 15) 1.2.16 原位中断：记录 pending 后主程序已替换，原址重试仍允许。
$interrupt = Join-Path $dir "interrupted-1216"
New-Item -ItemType Directory -Force -Path $interrupt | Out-Null
Copy-Item (Join-Path $oldSrc "Shisui.exe") (Join-Path $interrupt "Shisui.exe") -Force
[IO.File]::WriteAllText((Join-Path $interrupt ".shisui-owned"), "installed by 拾穗 Setup 1.2.16", (New-Object Text.UTF8Encoding($false)))
& $helper write-pending -Root $interrupt -Version "1.4.0.10" -Stage pre_payload | Out-Null
if ($LASTEXITCODE -ne 0) { Fail "写 pending 失败" }
[IO.File]::WriteAllText((Join-Path $interrupt "Shisui.exe"), "NEW-PARTIAL", (New-Object Text.UTF8Encoding($false)))
New-Item -ItemType Directory -Force -Path (Join-Path $interrupt "assets\ocr") | Out-Null
[IO.File]::WriteAllText((Join-Path $interrupt "assets\ocr\ch_ppocr_mobile_v2.0_cls_infer.onnx"), "OLD", (New-Object Text.UTF8Encoding($false)))
$r = Run-WithLegacySelfTest $interrupt 1 0 $payloadList "1.4.0.10" $hash1216 $hash1215
if ($r.Code -ne 0) { Fail "1.2.16 原位中断重试应允许，实际 $($r.Code)：$($r.Out)" }
[IO.File]::WriteAllText((Join-Path $interrupt "user-extra.txt"), "USER", (New-Object Text.UTF8Encoding($false)))
$r = Run-WithLegacySelfTest $interrupt 1 0 $payloadList "1.4.0.10" $hash1216 $hash1215
if ($r.Code -ne 2) { Fail "中断后新增用户文件应拒绝，实际 $($r.Code)" }

# 16) 1.2.15（无标记/清单）：注册路径 + 唯一二进制身份允许，未知文件仍拒绝（合成夹具）。
$v1215 = Join-Path $dir "installed-1215"
New-Item -ItemType Directory -Force -Path $v1215 | Out-Null
Copy-Item (Join-Path $synth1215 "Shisui.exe") (Join-Path $v1215 "Shisui.exe") -Force
Copy-Item (Join-Path $synth1215 "README.txt") (Join-Path $v1215 "README.txt") -Force
Copy-Item (Join-Path $synth1215 "Uninstall.exe") (Join-Path $v1215 "Uninstall.exe") -Force
$r = Run-WithLegacySelfTest $v1215 1 0 "" "" $hash1216 $hash1215
if ($r.Code -ne 0) { Fail "1.2.15 注册安装应允许，实际 $($r.Code)：$($r.Out)" }
[IO.File]::WriteAllText((Join-Path $v1215 "user-extra.txt"), "USER", (New-Object Text.UTF8Encoding($false)))
$r = Run-WithLegacySelfTest $v1215 1 0 "" "" $hash1216 $hash1215
if ($r.Code -ne 2) { Fail "1.2.15 目录新增用户文件应拒绝，实际 $($r.Code)" }

# 17) 重试不得用新主程序覆盖首次前代身份；跨目录从实际前代目录取哈希。
$identity = Join-Path $dir "pending-identity"
New-Item -ItemType Directory -Force -Path $identity | Out-Null
Copy-Item (Join-Path $oldSrc "Shisui.exe") (Join-Path $identity "Shisui.exe") -Force
$oldHash = HashOf (Join-Path $identity "Shisui.exe")
& $helper write-pending -Root $identity -Version "1.4.0.10" -Stage pre_payload | Out-Null
[IO.File]::WriteAllText((Join-Path $identity "Shisui.exe"), "NEW", (New-Object Text.UTF8Encoding($false)))
& $helper write-pending -Root $identity -Version "1.4.0.10" -Stage payload_done | Out-Null
$pendingText = Get-Content (Join-Path $identity ".shisui-pending") -Raw
if ($pendingText -notmatch ("previous_exe_sha256=" + [regex]::Escape($oldHash))) { Fail "重试覆盖了首次前代哈希" }
$cross = Join-Path $dir "pending-cross"
New-Item -ItemType Directory -Force -Path $cross | Out-Null
& $helper write-pending -Root $cross -Version "1.4.0.10" -PreviousDir $identity -Stage pre_payload | Out-Null
$crossText = Get-Content (Join-Path $cross ".shisui-pending") -Raw
if ($crossText -notmatch ("previous_dir=" + [regex]::Escape($identity))) { Fail "跨目录 pending 未记录前代目录" }

$nsi = Get-Content -LiteralPath (Join-Path $PSScriptRoot "setup.nsi") -Raw -Encoding UTF8
if (-not $nsi.Contains("check-install-conflict")) { Fail "setup.nsi 未调用生产冲突助手" }
$fn = $nsi.Substring($nsi.IndexOf("Function CheckInstallDirConflict"))
$fn = $fn.Substring(0, $fn.IndexOf("FunctionEnd"))
if ($fn.Contains("Goto conflict_done")) { Fail "CheckInstallDirConflict 仍凭归属直接跳过整目录" }
if (-not $fn.Contains("STRIP_TRAILING_SLASH")) { Fail "CheckInstallDirConflict 未剥离 INSTDIR 尾斜杠" }
if (-not $fn.Contains('-PendingVersion "${PRODUCT_VERSION_FULL}"')) { Fail "CheckInstallDirConflict 未使用 PRODUCT_VERSION_FULL" }

# 18) 多跳升级（vA -> vB -> vC）：旧 crate 许可文件被 prune-obsolete 清理后后续升级不冲突；
#     legacy -> modern vA -> modern vB 保留的 使用说明.txt / task_setup.log 亦不冲突。
$hop = Join-Path $dir "multi-hop"
New-Item -ItemType Directory -Force -Path (Join-Path $hop "licenses\crates\foo-1.0.0") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $hop "licenses\crates\foo-1.0.1") | Out-Null
[IO.File]::WriteAllText((Join-Path $hop "Shisui.exe"), "VB", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $hop ".shisui-owned"), "owned", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $hop "licenses\crates\foo-1.0.0\LICENSE"), "OLD-LIC", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $hop "licenses\crates\foo-1.0.1\LICENSE"), "NEW-LIC", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $hop "使用说明.txt"), "LEGACY-DOC", (New-Object Text.UTF8Encoding($false)))
[IO.File]::WriteAllText((Join-Path $hop "task_setup.log"), "LEGACY-LOG", (New-Object Text.UTF8Encoding($false)))
$oldF = Join-Path $dir "hop-old-files.txt"
$oldD = Join-Path $dir "hop-old-dirs.txt"
$newF = Join-Path $hop ".shisui-files"
$newD = Join-Path $hop ".shisui-dirs"
WriteLines $oldF @("Shisui.exe", "licenses\crates\foo-1.0.0\LICENSE")
WriteLines $oldD @("licenses\crates\foo-1.0.0", "licenses\crates", "licenses")
WriteLines $newF @("Shisui.exe", "licenses\crates\foo-1.0.1\LICENSE")
WriteLines $newD @("licenses\crates\foo-1.0.1", "licenses\crates", "licenses")
& $helper prune-obsolete -Root $hop -OldFiles $oldF -NewFiles $newF -OldDirs $oldD -NewDirs $newD | Out-Null
if ($LASTEXITCODE -ne 0) { Fail "prune-obsolete 失败（exit $LASTEXITCODE）" }
if (Test-Path -LiteralPath (Join-Path $hop "licenses\crates\foo-1.0.0\LICENSE")) { Fail "prune-obsolete 未删除旧版文件" }
$r = Run $hop 1
if ($r.Code -ne 0) { Fail "多跳升级及旧版保留文档在现代升级中应允许，实际 $($r.Code)：$($r.Out)" }

if ($failed -gt 0) { Write-Output "C2_CONFLICT_SELFTEST_FAILED"; exit 1 }
Write-Output "C2_CONFLICT_SELFTEST_OK"
} finally {
    if (Test-Path -LiteralPath $dir) { Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction SilentlyContinue }
}
