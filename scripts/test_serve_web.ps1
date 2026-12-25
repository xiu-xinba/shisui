param(
    [Parameter(Mandatory = $true)][string]$ExePath,
    [switch]$TestDesktopConflict
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$exe = if ([IO.Path]::IsPathRooted($ExePath)) { $ExePath } else { Join-Path $root $ExePath }
if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw "找不到测试 exe：$exe" }

$run = Join-Path $root ("target\serve-web-test-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $run | Out-Null
$ap = Join-Path $run "appdata"
New-Item -ItemType Directory -Force -Path $ap | Out-Null
$oldAppData = $env:APPDATA
$oldNoDialog = $env:SHISUI_SERVE_WEB_NO_DIALOG
$oldDesktopNoDialog = $env:SHISUI_DESKTOP_NO_DIALOG
$env:APPDATA = $ap
$env:SHISUI_SERVE_WEB_NO_DIALOG = "1"
$env:SHISUI_DESKTOP_NO_DIALOG = "1"

function Start-ProcessStartInfo([string]$arguments) {
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $exe
    $psi.Arguments = $arguments
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    return [System.Diagnostics.Process]::Start($psi)
}

function Start-WebServe {
    $p = Start-ProcessStartInfo "--serve-web --no-open --port 0"
    $readTask = $p.StandardOutput.ReadLineAsync()
    if (-not $readTask.Wait(20000)) {
        try { $p.Kill() } catch {}
        throw "serve-web 启动超时"
    }
    $line = $readTask.Result
    if ($line -match "SHISUI_SERVE_READY (http://127\.0\.0\.1:\d+/)") {
        return @{ Process = $p; Url = $Matches[1] }
    }
    $errText = ""
    if ($p.WaitForExit(5000)) { $errText = $p.StandardError.ReadToEnd(); $code = $p.ExitCode } else { try { $p.Kill() } catch {}; $code = "running" }
    throw "serve-web 未就绪：line=[$line] code=$code err=[$errText]"
}

function Send-PresenceRequest([string]$url, [string]$token, [switch]$BadToken, [switch]$RstOnClose) {
    $uri = [Uri]$url
    $crlf = [string][char]13 + [string][char]10
    $tc = [System.Net.Sockets.TcpClient]::new()
    if ($RstOnClose) {
        $tc.LingerState = New-Object System.Net.Sockets.LingerOption($true, 0)
    }
    $tc.Connect("127.0.0.1", $uri.Port)
    $ns = $tc.GetStream()
    $useToken = if ($BadToken) { "wrong-token" } else { $token }
    $reqText = "GET /api/serve-presence HTTP/1.1" + $crlf + "Host: 127.0.0.1:" + $uri.Port + $crlf + "x-shisui-token: " + $useToken + $crlf + "Connection: keep-alive" + $crlf + $crlf
    $bytes = [Text.Encoding]::ASCII.GetBytes($reqText)
    $ns.Write($bytes, 0, $bytes.Length)
    $ns.ReadTimeout = 5000
    $buf = New-Object byte[] 4096
    $sb = New-Object Text.StringBuilder
    $sep = [string][char]13 + [string][char]10 + [string][char]13 + [string][char]10
    while (-not $sb.ToString().Contains($sep)) {
        $n = $ns.Read($buf, 0, $buf.Length)
        if ($n -le 0) { break }
        [void]$sb.Append([Text.Encoding]::ASCII.GetString($buf, 0, $n))
    }
    return @{ Client = $tc; Stream = $ns; Headers = $sb.ToString(); RstOnClose = [bool]$RstOnClose }
}

function Close-Presence($conn) {
    if ($conn.RstOnClose) {
        try { $conn.Client.LingerState = New-Object System.Net.Sockets.LingerOption($true, 0) } catch {}
    }
    try { $conn.Stream.Dispose() } catch {}
    try { $conn.Client.Close() } catch {}
}

function Invoke-ConflictWebProcess {
    $p = Start-ProcessStartInfo "--serve-web --no-open --port 0"
    if (-not $p.WaitForExit(15000)) {
        try { $p.Kill() } catch {}
        throw "锁冲突进程未在 15s 内退出"
    }
    $p.WaitForExit()
    $stdout = $p.StandardOutput.ReadToEnd()
    $stderr = $p.StandardError.ReadToEnd()
    return @{ Code = $p.ExitCode; Stdout = $stdout; Stderr = $stderr }
}

$owned = New-Object System.Collections.ArrayList
$startedWeb = $null
try {
    $startedWeb = Start-WebServe
    [void]$owned.Add($startedWeb.Process)
    $url = $startedWeb.Url
    $proc = $startedWeb.Process
    Write-Output "SERVE_WEB_READY=$url PID=$($proc.Id)"
    Write-Output "ISOLATED_APPDATA=$ap"

    $page = Invoke-WebRequest -UseBasicParsing -Uri $url -TimeoutSec 10
    $tokenMatch = [regex]::Match($page.Content, 'name="shisui-serve-token" content="([^"]+)"')
    $token = $tokenMatch.Groups[1].Value
    if ($page.StatusCode -ne 200 -or $token.Length -lt 32) { throw "index/token 注入失败" }
    if ($page.Content -notmatch "shisui-serve-presence" -or $page.Content -notmatch "serve-presence.js") { throw "网页模式缺少 presence 注入" }
    $js = Invoke-WebRequest -UseBasicParsing -Uri ($url + "serve-presence.js") -TimeoutSec 10
    if ($js.StatusCode -ne 200 -or $js.Content -notmatch "/api/serve-presence") { throw "presence 脚本资源失败" }
    if ($js.Headers["Content-Security-Policy"] -notmatch "default-src 'self'") { throw "缺少 CSP" }
    Write-Output "EMBEDDED_ASSETS_OK PAGE=200 TOKEN_LEN=$($token.Length) PRESENCE_SCRIPT=200 CSP=OK"

    $bad = Send-PresenceRequest $url $token -BadToken
    $badStatus = if ($bad.Headers -match "^HTTP/1\.1 (\d+)") { [int]$Matches[1] } else { 0 }
    Close-Presence $bad
    if ($badStatus -ne 401) { throw "无效 token 的 presence 请求应 401，实际 $badStatus" }
    Write-Output "PRESENCE_AUTH_401_OK"

    $c1 = Send-PresenceRequest $url $token
    $c2 = Send-PresenceRequest $url $token
    if ($c1.Headers -notmatch "^HTTP/1\.1 200" -or $c2.Headers -notmatch "^HTTP/1\.1 200") { throw "presence 连接未返回 200" }
    Write-Output "TWO_PRESENCE_CONNECTIONS=OK"

    $conflict = Invoke-ConflictWebProcess
    if ($conflict.Code -ne 1 -or $conflict.Stderr -notmatch "桌面版拾穗正在运行，请先退出后再打开网页版") {
        throw "同数据目录第二个网页版必须明确锁冲突退出：code=$($conflict.Code) stderr=$($conflict.Stderr)"
    }
    Write-Output "LOCK_CONFLICT_WEB_EXIT1_OK"

    Close-Presence $c1
    Start-Sleep -Milliseconds 3200
    if ($proc.HasExited) { throw "关闭一个标签页后服务错误退出" }
    Write-Output "MULTI_TAB_STILL_ALIVE_AFTER_ONE_CLOSED=OK"

    Close-Presence $c2
    Start-Sleep -Milliseconds 700
    $c3 = Send-PresenceRequest $url $token
    if ($c3.Headers -notmatch "^HTTP/1\.1 200") { throw "宽限期内重连失败" }
    Start-Sleep -Milliseconds 3200
    if ($proc.HasExited) { throw "宽限期内重连后服务错误退出" }
    Write-Output "RECONNECT_WITHIN_GRACE_CANCELS_EXIT=OK"

    $sw = [Diagnostics.Stopwatch]::StartNew()
    Close-Presence $c3
    if (-not $proc.WaitForExit(5000)) { throw "最后一个连接关闭后 5s 内未退出" }
    $proc.WaitForExit()
    $exitCode = $proc.ExitCode
    $elapsed = $sw.ElapsedMilliseconds
    if ($exitCode -ne 0) { throw "自动退出码应为 0，实际 $exitCode" }
    if ($elapsed -gt 5000) { throw "自动退出超过 5000ms：$elapsed" }
    $startedWeb = $null
    Write-Output "LAST_TAB_CLOSE_EXIT_CODE=0 ELAPSED_MS=$elapsed"

    # 锁释放后可再次启动；用 RST 模拟崩溃/静默断开且无 pagehide。
    $startedWeb = Start-WebServe
    [void]$owned.Add($startedWeb.Process)
    $url2 = $startedWeb.Url
    $proc2 = $startedWeb.Process
    $page2 = Invoke-WebRequest -UseBasicParsing -Uri $url2 -TimeoutSec 10
    $token2 = [regex]::Match($page2.Content, 'name="shisui-serve-token" content="([^"]+)"').Groups[1].Value
    $crashConn = Send-PresenceRequest $url2 $token2 -RstOnClose
    if ($crashConn.Headers -notmatch "^HTTP/1\.1 200") { throw "重启后的 presence 连接失败" }
    $sw2 = [Diagnostics.Stopwatch]::StartNew()
    Close-Presence $crashConn
    if (-not $proc2.WaitForExit(5000)) { throw "模拟崩溃断开后 5s 内未退出" }
    $proc2.WaitForExit()
    $exit2 = $proc2.ExitCode
    $elapsed2 = $sw2.ElapsedMilliseconds
    if ($exit2 -ne 0) { throw "崩溃断开后的退出码应为 0，实际 $exit2" }
    $startedWeb = $null
    Write-Output "LOCK_RELEASE_RESTART_AND_RST_DISCONNECT_EXIT_CODE=0 ELAPSED_MS=$elapsed2"

    if ($TestDesktopConflict) {
        # 网页版占用期间直接启动桌面版入口，必须锁冲突提示并 exit 2（先于 WebView2 与 .setup() 执行）。
        $web3 = Start-WebServe
        [void]$owned.Add($web3.Process)
        $url3 = $web3.Url
        # 放入 4 个假预览文件：若桌面壳误在加锁前执行 .setup() 的 cleanup_old_previews(保留2个)，文件会被删。
        $previewProbe = Join-Path $ap "ashare-quant\ocr_preview"
        New-Item -ItemType Directory -Force -Path $previewProbe | Out-Null
        foreach ($idx in 1..4) {
            [IO.File]::WriteAllText((Join-Path $previewProbe "probe-$idx.png"), "probe-$idx")
        }
        $deskPsi = New-Object System.Diagnostics.ProcessStartInfo
        $deskPsi.FileName = $exe
        $deskPsi.Arguments = ""
        $deskPsi.UseShellExecute = $false
        $deskPsi.CreateNoWindow = $true
        $deskPsi.RedirectStandardOutput = $true
        $deskPsi.RedirectStandardError = $true
        $desk = [System.Diagnostics.Process]::Start($deskPsi)
        [void]$owned.Add($desk)
        if (-not $desk.WaitForExit(20000)) { throw "网页版占用时桌面版入口未退出" }
        $desk.WaitForExit()
        $deskErr = $desk.StandardError.ReadToEnd()
        if ($desk.ExitCode -ne 2 -or $deskErr -notmatch "网页版拾穗正在运行，请先关闭浏览器中的网页版页面后再打开桌面版") {
            throw "桌面版锁冲突行为不符：code=$($desk.ExitCode) stderr=$deskErr"
        }
        $probeCount = @(Get-ChildItem -LiteralPath $previewProbe -File).Count
        if ($probeCount -ne 4) {
            throw "桌面版锁冲突退出前不应运行 .setup()（ocr_preview 探针数从 4 变为 $probeCount）"
        }
        Write-Output "LOCK_CONFLICT_DESKTOP_EXIT2_OK PRE_SETUP_ISOLATED=OK"
        # 结束本轮网页版占位，正常退出以清理锁。
        $page3 = Invoke-WebRequest -UseBasicParsing -Uri $url3 -TimeoutSec 10
        $token3 = [regex]::Match($page3.Content, 'name="shisui-serve-token" content="([^"]+)"').Groups[1].Value
        $c4 = Send-PresenceRequest $url3 $token3
        Close-Presence $c4
        if (-not $web3.Process.WaitForExit(5000)) { throw "桌面冲突测试后的网页版未退出" }
        $web3.Process.WaitForExit()
        if ($web3.Process.ExitCode -ne 0) { throw "桌面冲突测试后的网页版退出码非 0" }
        Write-Output "DESKTOP_CONFLICT_CLEANUP_OK"
    }

    Write-Output "SERVE_WEB_PROCESS_TEST_OK"
} finally {
    foreach ($p in $owned) {
        try {
            if ($p -and -not $p.HasExited) { $p.Kill() }
        } catch {}
    }
    $env:APPDATA = $oldAppData
    $env:SHISUI_SERVE_WEB_NO_DIALOG = $oldNoDialog
    $env:SHISUI_DESKTOP_NO_DIALOG = $oldDesktopNoDialog
    Start-Sleep -Milliseconds 150
    try {
        if (Test-Path -LiteralPath $run) {
            Remove-Item -LiteralPath $run -Recurse -Force -ErrorAction SilentlyContinue
        }
    } catch {}
}
