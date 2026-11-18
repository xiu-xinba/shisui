# 拾穗安装器 · 计划任务迁移脚本（C3/C2）
#
# 用途：升级且安装目录变化时，把已有「Shisui Daily Report」计划任务的程序路径
# 更新为新安装位置，同时保留任务 XML 里的启用/禁用状态与用户已有的时间设置。
# 不创建重复任务：任务不存在时直接退出 0（创建由 NSIS 的 SecDaily 负责）。
#
# 由 setup.nsi 以 -File 调用：
#   powershell -NoProfile -ExecutionPolicy Bypass -File task_migrate.ps1 -TargetExe "$INSTDIR\Shisui.exe"
# 退出码：0 = 无需变更或迁移成功；2 = 参数无效；4 = 计划任务查询失败（区别于任务
# 不存在）；6 = 自检样本无需变更；其余非 0 = 迁移失败（安装继续，但会在日志中提示）。
#
# 自检模式（C2 验收用，不访问真实计划任务）：
#   powershell -NoProfile -ExecutionPolicy Bypass -File task_migrate.ps1 -SelfTest `
#     -TargetExe "D:\New Path With Spaces\Shisui.exe" -SampleXml fixture.xml
#   处理给定的任务 XML 样本，把结果写到 <SampleXml>.migrated.xml 并打印变更摘要。
param(
    [string]$TargetExe,
    # 自检模式：不访问计划任务，直接处理给定的任务 XML 样本。
    [switch]$SelfTest,
    [string]$SampleXml = ""
)

$ErrorActionPreference = "Stop"

if ([string]::IsNullOrWhiteSpace($TargetExe)) {
    Write-Error "TargetExe 为空"
    exit 2
}

$taskName = "Shisui Daily Report"

# 对已加载的任务 XML 执行迁移：把指向旧位置（Shisui.exe / CangMou.exe）的
# Exec 动作改为 TargetExe；只改程序路径与参数，Enabled/调度时间原样保留。
# 返回是否发生了变更。
function Invoke-TaskMigrate([System.Xml.XmlDocument]$Doc, [string]$NewTarget) {
    $changed = $false
    $execs = @()
    if ($Doc.Task.Actions -and $Doc.Task.Actions.Exec) {
        $execs = @($Doc.Task.Actions.Exec)
    }
    foreach ($exec in $execs) {
        $cmd = [string]$exec.Command
        if ([string]::IsNullOrWhiteSpace($cmd)) { continue }
        if ([IO.Path]::GetFileName($cmd) -ieq "Shisui.exe" -or [IO.Path]::GetFileName($cmd) -ieq "CangMou.exe") {
            if ($cmd -ieq $NewTarget -and ([string]$exec.Arguments) -eq "--report") {
                continue
            }
            # 只改程序路径与参数；Schedule / Enabled / 其他设置原样保留。
            # C2：老版本任务 XML 可能缺 <Arguments> 子元素——先补元素再赋值，
            # 否则 PS XML 适配器会因属性不存在而抛错（自检模式捕获的反例）。
            $exec.Command = $NewTarget
            if ($null -eq $exec["Arguments"]) {
                [void]$exec.AppendChild($exec.OwnerDocument.CreateElement("Arguments", $exec.NamespaceURI))
            }
            $exec.Arguments = "--report"
            $changed = $true
        }
    }
    return $changed
}

if ($SelfTest) {
    # ---- 自检模式：只处理样本文件，不读/写真实计划任务 ----
    if ([string]::IsNullOrWhiteSpace($SampleXml)) {
        Write-Error "自检模式需要 -SampleXml"
        exit 2
    }
    if (-not (Test-Path -LiteralPath $SampleXml -PathType Leaf)) {
        Write-Error "样本不存在：$SampleXml"
        exit 2
    }
    $doc = New-Object System.Xml.XmlDocument
    $doc.Load((Resolve-Path -LiteralPath $SampleXml).Path)
    $changed = Invoke-TaskMigrate $doc $TargetExe
    $outPath = "$SampleXml.migrated.xml"
    $doc.Save($outPath)
    $exec = @($doc.Task.Actions.Exec)[0]
    Write-Output ("SELFTEST_CHANGED={0}" -f ($(if ($changed) { "1" } else { "0" })))
    Write-Output ("SELFTEST_COMMAND={0}" -f ([string]$exec.Command))
    Write-Output ("SELFTEST_ARGUMENTS={0}" -f ([string]$exec.Arguments))
    Write-Output ("SELFTEST_ENABLED={0}" -f ([string]$doc.Task.Settings.Enabled))
    Write-Output ("SELFTEST_OUTPUT={0}" -f $outPath)
    if ($changed) { exit 0 } else { exit 6 }
}

# ---- 正式模式 ----

# 1) 查询任务；区分「任务不存在」与「查询失败」：
#    找不到 → exit 0（无事可做，创建由 SecDaily 负责）；
#    其他非零（权限/服务问题等）→ exit 4，安装日志会显示「查询失败」。
$output = & schtasks.exe /Query /TN $taskName /XML 2>&1
$code = $LASTEXITCODE
if ($code -ne 0) {
    $diag = ($output | Out-String)
    if ($diag -match "cannot find|系统找不到|找不到|does not exist|不存在") {
        exit 0
    }
    Write-Error "计划任务查询失败（exit $code）：$diag"
    exit 4
}
$xmlText = ($output | Out-String)

# 2) 解析任务 XML 并执行迁移。
$doc = New-Object System.Xml.XmlDocument
$doc.LoadXml($xmlText)
$changed = Invoke-TaskMigrate $doc $TargetExe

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
