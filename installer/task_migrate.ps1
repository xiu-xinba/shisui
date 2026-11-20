# 拾穗安装器 · 计划任务查询/迁移脚本（C2）
#
# 用途：升级且安装目录变化时，把已有「Shisui Daily Report」计划任务的程序路径
# 更新为新安装位置，同时保留任务 XML 里的启用/禁用状态与用户已有的时间设置。
# 不创建重复任务：任务不存在时直接退出 0（创建由 NSIS 的 SecDaily 负责）。
#
# 由 setup.nsi 以 -File 调用：
#   powershell -NoProfile -ExecutionPolicy Bypass -File task_migrate.ps1 -TargetExe "$INSTDIR\Shisui.exe"
#   powershell ... -File task_migrate.ps1 -QueryOnly
# 退出码：
#   0 = 任务不存在（无事可做）
#   3 = 已存在并迁移成功
#   4 = 查询失败（权限/服务/输出异常；区别于任务不存在）
#   5 = 任务 XML 解析/重注册失败
#   6 = 任务已正确或不是本程序的任务（无需变更）
#   2 = 参数无效
#
# 自检模式（C2 验收用，不访问真实计划任务）：
#   powershell -NoProfile -ExecutionPolicy Bypass -File task_migrate.ps1 -SelfTest -TargetExe "D:\New Path With Spaces\Shisui.exe" -SampleXml fixture.xml
param(
    [string]$TargetExe,
    [switch]$SelfTest,
    [switch]$QueryOnly,
    [switch]$SelfTestQuery,
    [string]$SampleXml = "",
    [string]$SchtasksPath = "schtasks.exe"
)

$ErrorActionPreference = "Stop"
$taskName = "Shisui Daily Report"

function Get-QueryClassification([int]$Code, [string]$Text) {
    if ($Code -eq 0) { return "found" }
    if ($Text -match "cannot find|找不到|不存在|does not exist|没有找到|无法找到|The system cannot find the file specified") { return "not_found" }
    if ($Text -match "拒绝访问|Access is denied|RPC server|服务|权限|ERROR:") { return "failed" }
    return "failed"
}

function Invoke-SchtasksQuery {
    $output = @()
    $code = 0
    $old = $ErrorActionPreference
    try {
        $ErrorActionPreference = "Continue"
        $output = & $SchtasksPath /Query /TN $taskName /XML 2>&1
        $code = $LASTEXITCODE
    } catch {
        return @{ Code = 4; Text = ("EXCEPTION: " + $_.Exception.Message) }
    } finally {
        $ErrorActionPreference = $old
    }
    return @{ Code = [int]$code; Text = (($output | Out-String).Trim()) }
}

if ($QueryOnly) {
    $result = Invoke-SchtasksQuery
    if ($result.Code -eq 0) { exit 3 }
    $kind = Get-QueryClassification $result.Code $result.Text
    if ($kind -eq "not_found") { exit 0 }
    Write-Output ("QUERY_FAILED: exit $($result.Code); " + $result.Text)
    exit 4
}

if (-not $SelfTestQuery -and [string]::IsNullOrWhiteSpace($TargetExe)) {
    Write-Output "ERROR: TargetExe 为空"
    exit 2
}

function Get-CommandPath([string]$Command) {
    if ($null -eq $Command) { return "" }
    $text = $Command.Trim()
    if ($text.Length -ge 2 -and $text.StartsWith('"') -and $text.EndsWith('"')) {
        $text = $text.Substring(1, $text.Length - 2)
    }
    return $text.Trim()
}

function Invoke-TaskMigrate([System.Xml.XmlDocument]$Doc, [string]$NewTarget) {
    $changed = $false
    $matched = $false
    $execs = @()
    if ($Doc.Task -and $Doc.Task.Actions -and $Doc.Task.Actions.Exec) {
        $execs = @($Doc.Task.Actions.Exec)
    }
    foreach ($exec in $execs) {
        $cmd = Get-CommandPath ([string]$exec.Command)
        if ([string]::IsNullOrWhiteSpace($cmd)) { continue }
        $leaf = [IO.Path]::GetFileName($cmd)
        if ($leaf -ine "Shisui.exe" -and $leaf -ine "CangMou.exe") { continue }
        $matched = $true
        $argsElement = $exec["Arguments"]
        $argsText = if ($null -eq $argsElement) { "" } else { [string]$exec.Arguments }
        $pathChanged = ($cmd -ine $NewTarget.Trim())
        $argsMissing = ($null -eq $argsElement -or [string]::IsNullOrWhiteSpace($argsText))
        if (-not $pathChanged -and -not $argsMissing) { continue }
        $exec.Command = $NewTarget
        if ($null -eq $argsElement) {
            [void]$exec.AppendChild($exec.OwnerDocument.CreateElement("Arguments", $exec.NamespaceURI))
        }
        if ([string]::IsNullOrWhiteSpace($argsText)) {
            $exec.Arguments = "--report"
        }
        $changed = $true
    }
    return @{ Changed = $changed; Matched = $matched }
}

function Read-TaskXml {
    $result = Invoke-SchtasksQuery
    if ($result.Code -ne 0) {
        $kind = Get-QueryClassification $result.Code $result.Text
        if ($kind -eq "not_found") { return @{ Ok = $true; Found = $false; Xml = "" } }
        return @{ Ok = $false; Reason = "exit $($result.Code); $($result.Text)" }
    }
    $xml = $result.Text
    if ($xml -notmatch "<Task") {
        return @{ Ok = $false; Reason = "查询输出不是任务 XML" }
    }
    return @{ Ok = $true; Found = $true; Xml = $xml }
}

if ($SelfTestQuery) {
    # 查询分类自检：不访问真实任务，验证「未找到 / 查询失败」不会混淆。
    $cases = @(
        @{ Code = 1; Text = "ERROR: The system cannot find the file specified."; Expect = "not_found" },
        @{ Code = 1; Text = "错误: 系统找不到指定的文件。"; Expect = "not_found" },
        @{ Code = 1; Text = "错误: 拒绝访问。"; Expect = "failed" },
        @{ Code = 5; Text = "The RPC server is unavailable."; Expect = "failed" },
        @{ Code = 0; Text = ""; Expect = "found" }
    )
    $bad = 0
    foreach ($c in $cases) {
        $actual = Get-QueryClassification $c.Code $c.Text
        if ($actual -ne $c.Expect) { $bad++; Write-Output ("QUERY_CLASSIFY_BAD: code=$($c.Code) text=$($c.Text) expect=$($c.Expect) actual=$actual") }
    }
    if ($bad -gt 0) { exit 1 }
    Write-Output "QUERY_CLASSIFY_OK"
    exit 0
}

if ($SelfTest) {
    if ([string]::IsNullOrWhiteSpace($SampleXml)) {
        Write-Output "ERROR: 自检模式需要 -SampleXml"
        exit 2
    }
    if (-not (Test-Path -LiteralPath $SampleXml -PathType Leaf)) {
        Write-Output "ERROR: 样本不存在：$SampleXml"
        exit 2
    }
    $doc = New-Object System.Xml.XmlDocument
    $doc.Load((Resolve-Path -LiteralPath $SampleXml).Path)
    $result = Invoke-TaskMigrate $doc $TargetExe
    $outPath = "$SampleXml.migrated.xml"
    $doc.Save($outPath)
    $exec = @($doc.Task.Actions.Exec)[0]
    Write-Output ("SELFTEST_CHANGED={0}" -f ($(if ($result.Changed) { "1" } else { "0" })))
    Write-Output ("SELFTEST_MATCHED={0}" -f ($(if ($result.Matched) { "1" } else { "0" })))
    Write-Output ("SELFTEST_COMMAND={0}" -f ([string]$exec.Command))
    Write-Output ("SELFTEST_ARGUMENTS={0}" -f ([string]$exec.Arguments))
    Write-Output ("SELFTEST_ENABLED={0}" -f ([string]$doc.Task.Settings.Enabled))
    Write-Output ("SELFTEST_OUTPUT={0}" -f $outPath)
    if ($result.Changed) { exit 0 } else { exit 6 }
}

$query = Read-TaskXml
if (-not $query.Ok) {
    Write-Output ("QUERY_FAILED: " + $query.Reason)
    exit 4
}
if (-not $query.Found) { exit 0 }

$doc = New-Object System.Xml.XmlDocument
try {
    $doc.LoadXml($query.Xml)
} catch {
    Write-Output ("XML_FAILED: " + $_.Exception.Message)
    exit 5
}
$result = Invoke-TaskMigrate $doc $TargetExe
if (-not $result.Matched) {
    Write-Output "NO_CHANGE: 任务存在但不指向 Shisui.exe / CangMou.exe，保持原样"
    exit 6
}
if (-not $result.Changed) {
    Write-Output "NO_CHANGE: 程序路径与参数已正确，保持原样"
    exit 6
}

$tmp = Join-Path ([IO.Path]::GetTempPath()) ("shisui-task-" + [guid]::NewGuid().ToString("N") + ".xml")
try {
    $doc.Save($tmp)
    & schtasks.exe /Create /F /TN $taskName /XML $tmp | Out-Null
    $code = $LASTEXITCODE
    if ($code -ne 0) {
        Write-Output ("CREATE_FAILED: schtasks /Create /XML exit $code")
        exit 5
    }
    Write-Output ("MIGRATED: " + $TargetExe)
    exit 3
} catch {
    Write-Output ("CREATE_FAILED: " + $_.Exception.Message)
    exit 5
} finally {
    Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
}
