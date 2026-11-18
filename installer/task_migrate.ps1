# 拾穗安装器 · 计划任务迁移脚本（C3）
#
# 用途：升级且安装目录变化时，把已有「Shisui Daily Report」计划任务的程序路径
# 更新为新安装位置，同时保留任务 XML 里的启用/禁用状态与用户已有的时间设置。
# 不创建重复任务：任务不存在时直接退出 0（创建由 NSIS 的 SecDaily 负责）。
#
# 由 setup.nsi 以 -File 调用：
#   powershell -NoProfile -ExecutionPolicy Bypass -File task_migrate.ps1 -TargetExe "$INSTDIR\Shisui.exe"
# 退出码：0 = 无需变更或迁移成功；非 0 = 迁移失败（安装继续，但会在日志中提示）。
param(
    [Parameter(Mandatory = $true)]
    [string]$TargetExe
)

$ErrorActionPreference = "Stop"

if ([string]::IsNullOrWhiteSpace($TargetExe)) {
    Write-Error "TargetExe 为空"
    exit 2
}

$taskName = "Shisui Daily Report"

# 1) 任务不存在：无事可做（避免与 SecDaily 的创建逻辑重复）。
$query = & schtasks.exe /Query /TN $taskName /XML 2>$null
if ($LASTEXITCODE -ne 0 -or -not $query) {
    exit 0
}

# 2) 解析任务 XML，定位指向旧位置（Shisui.exe / CangMou.exe）的 Exec 动作。
$doc = New-Object System.Xml.XmlDocument
$xmlText = ($query -join "`r`n")
$doc.LoadXml($xmlText)

$changed = $false
$execs = @()
if ($doc.Task.Actions -and $doc.Task.Actions.Exec) {
    $execs = @($doc.Task.Actions.Exec)
}
foreach ($exec in $execs) {
    $cmd = [string]$exec.Command
    if ([string]::IsNullOrWhiteSpace($cmd)) { continue }
    if ([IO.Path]::GetFileName($cmd) -ieq "Shisui.exe" -or [IO.Path]::GetFileName($cmd) -ieq "CangMou.exe") {
        if ($cmd -ieq $TargetExe -and ([string]$exec.Arguments) -eq "--report") {
            continue
        }
        # 只改程序路径与参数；Schedule / Enabled / 其他设置原样保留。
        $exec.Command = $TargetExe
        $exec.Arguments = "--report"
        $changed = $true
    }
}

if (-not $changed) {
    # 路径已正确（或不是本程序的任务）：不改动，保留用户设置。
    exit 0
}

# 3) 用修改后的 XML 重新注册同一个任务（/F 覆盖，不产生重复任务；
#    Enabled 与时间设置都来自原 XML，不会把用户禁用的任务重新启用）。
$tmp = Join-Path ([IO.Path]::GetTempPath()) ("shisui-task-" + [guid]::NewGuid().ToString("N") + ".xml")
try {
    $doc.Save($tmp)
    & schtasks.exe /Create /F /TN $taskName /XML $tmp | Out-Null
    $code = $LASTEXITCODE
    if ($code -ne 0) {
        Write-Error "schtasks /Create /XML 失败（exit $code）"
        exit $code
    }
    exit 0
}
finally {
    Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
}
