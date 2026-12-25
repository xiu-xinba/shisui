#requires -Version 5.1
<#
.SYNOPSIS
    发布前运行入口冒烟：验证当前提交产物（release 或 debug exe）的版本回读、
    serve 隔离拒绝、同目录双实例锁、安全响应头、令牌/Origin 鉴权、持仓 CAS 与罗盘 walk-forward 三态。
.DESCRIPTION
    只使用隔离 target/smoke-* 数据目录与 127.0.0.1 回环，不访问外网，
    不写真实用户数据（真实 APPDATA 仅在存在性检查时创建空目录）。
#>
[CmdletBinding()]
param(
    [string]$ExePath = "",
    [string]$RepoRoot = "",
    [switch]$SkipRealAppData
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

if (-not $RepoRoot) {
    $RepoRoot = Split-Path -Parent $PSScriptRoot
}

function Fail([string]$Message) {
    Write-Output "SMOKE_FAIL: $Message"
    exit 1
}

function Quote-Arg([string]$Value) {
    return '"' + $Value + '"'
}

function Get-HeaderValue($Headers, [string]$Name) {
    if (-not $Headers) { return "" }
    foreach ($key in $Headers.Keys) {
        if ([string]::Equals([string]$key, $Name, [System.StringComparison]::OrdinalIgnoreCase)) {
            return [string]($Headers[$key] -join ", ")
        }
    }
    return ""
}

function Invoke-ServeRawPost {
    param(
        [string]$Uri,
        [hashtable]$Headers,
        [string]$Body
    )
    $bytes = [System.Text.Encoding]::UTF8.GetBytes($Body)
    try {
        $resp = Invoke-WebRequest -UseBasicParsing -Uri $Uri -Method Post -ContentType "application/json" -Headers $Headers -Body $bytes -TimeoutSec 15
        return @{
            StatusCode = [int]$resp.StatusCode
            Content    = [string]$resp.Content
        }
    } catch {
        $ex = $_.Exception
        if ($ex.Response) {
            $code = [int]$ex.Response.StatusCode
            $content = ""
            if ($ex.Response.PSObject.Methods["GetResponseStream"]) {
                try {
                    $stream = $ex.Response.GetResponseStream()
                    if ($stream) {
                        $reader = New-Object System.IO.StreamReader($stream, [System.Text.Encoding]::UTF8)
                        $content = $reader.ReadToEnd()
                        $reader.Dispose()
                    }
                } catch {}
            }
            return @{
                StatusCode = $code
                Content    = $content
            }
        }
        throw
    }
}

if (-not $ExePath) {
    $targetRoot = $env:CARGO_TARGET_DIR
    if ($targetRoot) {
        if (-not [System.IO.Path]::IsPathRooted($targetRoot)) {
            $targetRoot = Join-Path $RepoRoot $targetRoot
        }
    } else {
        $targetRoot = Join-Path $RepoRoot "src-tauri\target"
    }
    $releaseExe = Join-Path $targetRoot "release\shisui.exe"
    $debugExe = Join-Path $targetRoot "debug\shisui.exe"
    if (Test-Path -LiteralPath $releaseExe -PathType Leaf) {
        $ExePath = $releaseExe
    } else {
        $ExePath = $debugExe
    }
}
if (-not (Test-Path -LiteralPath $ExePath -PathType Leaf)) {
    Fail "找不到可执行文件：$ExePath"
}
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path
$exeHash = (Get-FileHash -LiteralPath $ExePath -Algorithm SHA256).Hash.ToLowerInvariant()
Write-Output "SMOKE_EXE $ExePath sha256=$exeHash"
$webDir = Join-Path $RepoRoot "src"
if (-not (Test-Path -LiteralPath $webDir -PathType Container)) {
    Fail "找不到 web 目录：$webDir"
}

$tempRoot = Join-Path $RepoRoot ("target\smoke-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $tempRoot -Force | Out-Null
$serve = $null
$dupServe = $null

try {
    # 1) 版本回读：与 Cargo 三段 + installer/version.4th 一致。
    $cargoText = Get-Content -LiteralPath (Join-Path $RepoRoot "src-tauri\Cargo.toml") -Raw -Encoding UTF8
    if ($cargoText -notmatch '(?m)^version\s*=\s*"([^"]+)"') {
        Fail "无法读取 Cargo.toml 版本"
    }
    $baseVersion = $Matches[1]
    $fourth = (Get-Content -LiteralPath (Join-Path $RepoRoot "installer\version.4th") -Raw -Encoding UTF8).Trim()
    if ($fourth -notmatch '^(0|[1-9][0-9]*)$') {
        Fail "installer/version.4th 非法：$fourth"
    }
    $expectedVersion = if ($fourth -eq "0") { $baseVersion } else { "$baseVersion.$fourth" }
    $versionFile = Join-Path $tempRoot "version.txt"
    $vp = Start-Process -FilePath $ExePath -ArgumentList @("--version-info", "`"$versionFile`"") -Wait -PassThru -NoNewWindow
    if ($vp.ExitCode -ne 0) {
        Fail "version-info 退出码 $($vp.ExitCode)"
    }
    $actualVersion = (Get-Content -LiteralPath $versionFile -Raw -Encoding UTF8).Trim()
    if ($actualVersion -ne $expectedVersion) {
        Fail "运行版本 $actualVersion 与期望 $expectedVersion 不一致"
    }
    Write-Output "VERSION_INFO_OK $actualVersion"

    # 2) serve 拒绝路径：无 --data-dir 必须非 0。
    $err1 = Join-Path $tempRoot "serve-no-dir.err"
    $p = Start-Process -FilePath $ExePath -ArgumentList @("--serve", "--web-dir", (Quote-Arg $webDir)) -Wait -PassThru -RedirectStandardError $err1 -NoNewWindow
    if ($p.ExitCode -eq 0) {
        Fail "serve 缺少 --data-dir 仍然成功"
    }
    $errText = if (Test-Path -LiteralPath $err1) { Get-Content -LiteralPath $err1 -Raw -Encoding UTF8 } else { "" }
    if ($errText -notmatch "--data-dir") {
        Fail "serve 缺少 --data-dir 的错误未说明原因：$errText"
    }
    Write-Output "SERVE_NO_DATA_DIR_REJECTED"

    # 3) serve 拒绝真实 APPDATA（CI 可跳过；本地默认执行）。
    if (-not $SkipRealAppData) {
        $realDir = Join-Path $env:APPDATA "ashare-quant"
        New-Item -ItemType Directory -Path $realDir -Force | Out-Null
        $err2 = Join-Path $tempRoot "serve-real-dir.err"
        $p = Start-Process -FilePath $ExePath -ArgumentList @("--serve", "--web-dir", (Quote-Arg $webDir), "--data-dir", (Quote-Arg $realDir)) -Wait -PassThru -RedirectStandardError $err2 -NoNewWindow
        if ($p.ExitCode -eq 0) {
            Fail "serve 指向真实 APPDATA 仍然成功"
        }
        $errText = if (Test-Path -LiteralPath $err2) { Get-Content -LiteralPath $err2 -Raw -Encoding UTF8 } else { "" }
        if ($errText -notmatch "SERVE_DATA_DIR_IS_REAL_APPDATA") {
            Fail "serve 真实 APPDATA 拒绝原因不符合预期：$errText"
        }
        Write-Output "SERVE_REAL_APPDATA_REJECTED"
    }

    # 4) 启动隔离 serve，调用页面令牌 API；覆盖罗盘报告 not_run/invalid/valid 三态。
    $dataDir = Join-Path $tempRoot "data"
    New-Item -ItemType Directory -Path $dataDir -Force | Out-Null
    $outFile = Join-Path $tempRoot "serve.out"
    $errFile = Join-Path $tempRoot "serve.err"
    $serve = Start-Process -FilePath $ExePath -ArgumentList @("--serve", "--data-dir", (Quote-Arg $dataDir), "--web-dir", (Quote-Arg $webDir), "--port", "0") -PassThru -RedirectStandardOutput $outFile -RedirectStandardError $errFile -NoNewWindow
    $deadline = (Get-Date).AddSeconds(15)
    $baseUrl = $null
    while ((Get-Date) -lt $deadline) {
        if (Test-Path -LiteralPath $outFile) {
            $ready = Get-Content -LiteralPath $outFile -Raw -Encoding UTF8 -ErrorAction SilentlyContinue
            if ($ready -match "SHISUI_SERVE_READY (http://127\.0\.0\.1:\d+/)") {
                $baseUrl = $Matches[1]
                break
            }
        }
        if ($serve.HasExited) { break }
        Start-Sleep -Milliseconds 100
    }
    if (-not $baseUrl) {
        $stderr = if (Test-Path -LiteralPath $errFile) { Get-Content -LiteralPath $errFile -Raw -Encoding UTF8 } else { "" }
        Fail "serve 未就绪：$stderr"
    }

    # 4a) 同 --data-dir 二次启动必须触发 SERVE_DATA_DIR_IN_USE。
    $dupOut = Join-Path $tempRoot "serve-dup.out"
    $dupErr = Join-Path $tempRoot "serve-dup.err"
    $dupServe = Start-Process -FilePath $ExePath -ArgumentList @("--serve", "--data-dir", (Quote-Arg $dataDir), "--web-dir", (Quote-Arg $webDir), "--port", "0") -PassThru -RedirectStandardOutput $dupOut -RedirectStandardError $dupErr -NoNewWindow
    if (-not $dupServe.WaitForExit(10000)) {
        Fail "同 --data-dir 二次启动 serve 未在 10 秒内退出"
    }
    if ($dupServe.ExitCode -eq 0) {
        Fail "同 --data-dir 二次启动 serve 仍然成功"
    }
    $dupErrText = if (Test-Path -LiteralPath $dupErr) { Get-Content -LiteralPath $dupErr -Raw -Encoding UTF8 } else { "" }
    if ($dupErrText -notmatch "SERVE_DATA_DIR_IN_USE") {
        Fail "同 --data-dir 二次启动拒绝原因不符合预期：$dupErrText"
    }
    Write-Output "SERVE_DATA_DIR_IN_USE_OK"

    # 4b) GET / 必须带 CSP 与 X-Frame-Options 安全响应头，并注入 token。
    $indexResp = Invoke-WebRequest -UseBasicParsing -Uri $baseUrl -TimeoutSec 10
    $csp = Get-HeaderValue $indexResp.Headers "Content-Security-Policy"
    if (-not $csp -or $csp -notmatch "frame-ancestors 'none'" -or $csp -notmatch "script-src 'self'") {
        Fail "GET / 缺少或弱化了 Content-Security-Policy：$csp"
    }
    $xfo = Get-HeaderValue $indexResp.Headers "X-Frame-Options"
    if ($xfo.Trim().ToUpperInvariant() -ne "DENY") {
        Fail "GET / 缺少 X-Frame-Options: DENY，实际：$xfo"
    }
    Write-Output "SERVE_SECURITY_HEADERS_OK"

    $index = [string]$indexResp.Content
    if ($index -notmatch 'name="shisui-serve-token" content="([0-9a-f]+)"') {
        Fail "页面未注入 serve token"
    }
    $token = $Matches[1]
    $origin = $baseUrl.TrimEnd('/')
    $apiUrl = $origin + "/api/invoke"

    # 4c) 负向鉴权：无 token / 错误 token 返回 401；错误 Origin 返回 403。
    $probeBody = '{"cmd":"load_holdings","args":{}}'
    $noTokenResp = Invoke-ServeRawPost -Uri $apiUrl -Headers @{ "Origin" = $origin } -Body $probeBody
    if ($noTokenResp.StatusCode -ne 401) {
        Fail "无 token 调用 /api/invoke 应返回 401，实际 $($noTokenResp.StatusCode)"
    }
    $badTokenResp = Invoke-ServeRawPost -Uri $apiUrl -Headers @{ "x-shisui-token" = "invalid-token"; "Origin" = $origin } -Body $probeBody
    if ($badTokenResp.StatusCode -ne 401) {
        Fail "错误 token 调用 /api/invoke 应返回 401，实际 $($badTokenResp.StatusCode)"
    }
    Write-Output "SERVE_UNAUTHORIZED_401_OK"

    $badOriginResp = Invoke-ServeRawPost -Uri $apiUrl -Headers @{ "x-shisui-token" = $token; "Origin" = "http://evil.example" } -Body $probeBody
    if ($badOriginResp.StatusCode -ne 403) {
        Fail "错误 Origin 调用 /api/invoke 应返回 403，实际 $($badOriginResp.StatusCode)"
    }
    Write-Output "SERVE_FORBIDDEN_ORIGIN_403_OK"

    function Invoke-ServeApi {
        param(
            [string]$Command,
            [hashtable]$CommandArgs = @{},
            [switch]$AllowError
        )
        $headers = @{ "x-shisui-token" = $token; "Origin" = $origin }
        $body = @{ cmd = $Command; args = $CommandArgs } | ConvertTo-Json -Compress -Depth 6
        $bytes = [System.Text.Encoding]::UTF8.GetBytes($body)
        $resp = Invoke-RestMethod -Uri $apiUrl -Method Post -ContentType "application/json" -Headers $headers -Body $bytes -TimeoutSec 15
        if (-not $AllowError -and -not $resp.ok) {
            Fail "API $Command 失败：$($resp.error)"
        }
        if ($AllowError) {
            return $resp
        }
        return $resp.data
    }

    # 4d) 拒绝未受检 save_holdings；验证 load_holdings_state + save_holdings_checked CAS 往返与冲突返回。
    $unchecked = Invoke-ServeApi -Command "save_holdings" -CommandArgs @{ holdings = @() } -AllowError
    if ($unchecked.ok) {
        Fail "serve 不得接受未受检的 save_holdings"
    }
    if ([string]$unchecked.error -notmatch "save_holdings") {
        Fail "未受检 save_holdings 拒绝原因不符合预期：$($unchecked.error)"
    }
    Write-Output "SERVE_UNCHECKED_SAVE_REJECTED"

    # 4d-2) 私人投顾流式 SSE 鉴权与桌面专有安装命令隔离。
    try {
        $null = Invoke-WebRequest -UseBasicParsing -Uri ($origin + "/api/advisor-stream") -Headers @{ "Origin" = $origin } -TimeoutSec 5
        Fail "无 token 访问 /api/advisor-stream 应返回 401，实际成功"
    } catch [System.Net.WebException] {
        $respObj = $_.Exception.Response
        $code = if ($respObj) { [int]$respObj.StatusCode } else { 0 }
        if ($code -ne 401) {
            Fail "无 token 访问 /api/advisor-stream 应返回 401，实际 $code"
        }
    }
    Write-Output "SERVE_ADVISOR_STREAM_401_OK"

    $installDenied = Invoke-ServeApi -Command "install_advisor_engine" -CommandArgs @{ engine_id = "opencode" } -AllowError
    if ($installDenied.ok) {
        Fail "serve 不得允许桌面专有命令 install_advisor_engine"
    }
    if ([string]$installDenied.error -notmatch "暂不支持") {
        Fail "serve 拒绝 install_advisor_engine 原因不符合预期：$($installDenied.error)"
    }
    Write-Output "SERVE_ADVISOR_INSTALL_REJECTED_OK"

    $hState = Invoke-ServeApi -Command "load_holdings_state"
    $rev1 = [string]$hState.revision
    if (-not $rev1) {
        Fail "load_holdings_state 未返回 revision"
    }
    $sampleHoldings = @(@{ code = "510300"; name = "沪深300ETF"; cost = 4.0; shares = 100.0 })
    $saved = Invoke-ServeApi -Command "save_holdings_checked" -CommandArgs @{ holdings = $sampleHoldings; expected_revision = $rev1 }
    $rev2 = [string]$saved.revision
    if (-not $rev2 -or $rev2 -eq $rev1) {
        Fail "save_holdings_checked 未返回新 revision（before=$rev1 after=$rev2）"
    }
    $hState2 = Invoke-ServeApi -Command "load_holdings_state"
    if (@($hState2.holdings).Count -ne 1 -or $hState2.holdings[0].code -ne "510300" -or $hState2.revision -ne $rev2) {
        Fail "持仓 CAS 往返读回不匹配"
    }
    $conflict = Invoke-ServeApi -Command "save_holdings_checked" -CommandArgs @{ holdings = $sampleHoldings; expected_revision = $rev1 } -AllowError
    if ($conflict.ok) {
        Fail "过期 revision 提交 save_holdings_checked 必须返回冲突"
    }
    if ([string]$conflict.error -notmatch "HOLDINGS_CONFLICT") {
        Fail "持仓 CAS 冲突错误信息不符合预期：$($conflict.error)"
    }
    Write-Output "SERVE_HOLDINGS_CAS_OK"

    # B3.2 offline cache fixture: short 1-day cache last price 5 vs long 250-day cache last price 4.
    # Real --serve get_quote_snapshot (desktop snapshot command) must use the shared short cache (5).
    $cacheDir = Join-Path $dataDir "cache"
    New-Item -ItemType Directory -Path $cacheDir -Force | Out-Null
    $cstNow = [DateTimeOffset]::UtcNow.ToOffset([TimeSpan]::FromHours(8))
    $cacheToday = $cstNow.ToString("yyyyMMdd")
    $cacheDateIso = $cstNow.ToString("yyyy-MM-dd")
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [IO.File]::WriteAllText((Join-Path $cacheDir "kline_sh510300_1_$cacheToday.json"), ('[{"date":"' + $cacheDateIso + '","close":5.0,"volume":100.0}]'), $utf8NoBom)
    [IO.File]::WriteAllText((Join-Path $cacheDir "kline_sh510300_250_$cacheToday.json"), ('[{"date":"' + $cacheDateIso + '","close":4.0,"volume":200.0}]'), $utf8NoBom)
    $quoteSnap = Invoke-ServeApi "get_quote_snapshot" -CommandArgs @{ holdings = $sampleHoldings }
    $quoteRow = @($quoteSnap.quotes)[0]
    if (-not $quoteRow -or [double]$quoteRow.price -ne 5.0 -or [string]$quoteRow.date -ne $cacheDateIso) {
        Fail "serve get_quote_snapshot must return short-cache price 5/date $cacheDateIso, got $($quoteRow | ConvertTo-Json -Compress)"
    }
    Write-Output "SERVE_QUOTE_SHORT_CACHE_5_OK"

    $state = (Invoke-ServeApi "get_compass_walkforward_report").status
    if ($state -ne "not_run") { Fail "罗盘报告初始态应为 not_run，实际 $state" }
    Write-Output "COMPASS_NOT_RUN_OK"

    $reportPath = Join-Path $dataDir "compass_walkforward_report.json"
    [IO.File]::WriteAllText($reportPath, '{"rule_version":"bad","price_basis":"bad","indices":[]}', (New-Object Text.UTF8Encoding($false)))
    $state = (Invoke-ServeApi "get_compass_walkforward_report").status
    if ($state -ne "invalid") { Fail "罗盘报告错误态应为 invalid，实际 $state" }
    Write-Output "COMPASS_INVALID_OK"

    [IO.File]::WriteAllText($reportPath, '{"rule_version":"shisui-compass-analysis/1","price_basis":"unadjusted_price_only_no_dividends","indices":[]}', (New-Object Text.UTF8Encoding($false)))
    $state = (Invoke-ServeApi "get_compass_walkforward_report").status
    if ($state -ne "invalid") { Fail "罗盘报告旧 rule_version 应为 invalid，实际 $state" }
    Write-Output "COMPASS_LEGACY_INVALID_OK"

    [IO.File]::WriteAllText($reportPath, '{"rule_version":"shisui-compass-analysis/2","price_basis":"unadjusted_price_only_no_dividends","indices":[]}', (New-Object Text.UTF8Encoding($false)))
    $state = (Invoke-ServeApi "get_compass_walkforward_report").status
    if ($state -ne "valid") { Fail "罗盘报告有效态应为 valid，实际 $state" }
    Write-Output "COMPASS_VALID_OK"

    # 4e) Real-process TCP probes: 65th+ connection is closed without an HTTP response;
    #     incomplete headers are closed after the configured 10s header timeout.
    function Find-SocketException([Exception]$Ex) {
        $cur = $Ex
        while ($cur) {
            if ($cur -is [System.Net.Sockets.SocketException]) { return $cur }
            $cur = $cur.InnerException
        }
        return $null
    }
    $expectedCloseCodes = @(
        [System.Net.Sockets.SocketError]::ConnectionReset,
        [System.Net.Sockets.SocketError]::ConnectionAborted,
        [System.Net.Sockets.SocketError]::Shutdown
    )
    $port = ([Uri]$baseUrl).Port
    $idle = New-Object System.Collections.Generic.List[System.Net.Sockets.TcpClient]
    $probe = $null
    try {
        for ($i = 0; $i -lt 72; $i++) {
            $c = New-Object System.Net.Sockets.TcpClient
            $c.NoDelay = $true
            $c.Connect("127.0.0.1", $port)
            $idle.Add($c)
        }
        Start-Sleep -Milliseconds 900
        $probe = New-Object System.Net.Sockets.TcpClient
        $probe.NoDelay = $true
        $probe.Connect("127.0.0.1", $port)
        $ps = $probe.GetStream()
        $req = [System.Text.Encoding]::ASCII.GetBytes("GET / HTTP/1.1`r`nHost: 127.0.0.1`r`nConnection: close`r`n`r`n")
        $ps.Write($req, 0, $req.Length)
        $ps.ReadTimeout = 3000
        $buf = New-Object byte[] 256
        $read = 0
        $probeEx = $null
        try { $read = $ps.Read($buf, 0, 256) } catch { $probeEx = $_.Exception; $read = 0 }
        if ($probeEx) {
            $sockEx = Find-SocketException $probeEx
            $isExpectedClose = ($null -ne $sockEx) -and ($sockEx.SocketErrorCode -in $expectedCloseCodes)
            if (-not $isExpectedClose) {
                $errDetail = if ($sockEx) { "$($sockEx.SocketErrorCode): $($sockEx.Message)" } else { "$($probeEx.GetType().Name): $($probeEx.Message)" }
                Fail "第 65+ 连接未按预期立即关闭：$errDetail"
            }
        }
        if ($read -gt 0) { Fail "第 65+ 连接应被立即关闭，却读取到 $read 字节" }
        Write-Output "SERVE_REAL_CONNECTION_CAP_OK"
    } finally {
        foreach ($c in $idle) { try { $c.Close() } catch {} }
        if ($probe) { try { $probe.Close() } catch {} }
    }
    Start-Sleep -Milliseconds 400
    $slow = New-Object System.Net.Sockets.TcpClient
    try {
        $slow.NoDelay = $true
        $slow.Connect("127.0.0.1", $port)
        $ss = $slow.GetStream()
        $partial = [System.Text.Encoding]::ASCII.GetBytes("GET / HTTP/1.1`r`nHost: 127.0.0.1`r`nX-Partial: ")
        $ss.Write($partial, 0, $partial.Length)
        $ss.ReadTimeout = 14000
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        $buf2 = New-Object byte[] 256
        $read2 = 0
        $slowEx = $null
        try { $read2 = $ss.Read($buf2, 0, 256) } catch { $slowEx = $_.Exception; $read2 = 0 }
        $elapsed = $sw.Elapsed.TotalSeconds
        if ($slowEx) {
            $sockEx2 = Find-SocketException $slowEx
            $isExpectedClose2 = ($null -ne $sockEx2) -and ($sockEx2.SocketErrorCode -in $expectedCloseCodes)
            if (-not $isExpectedClose2) {
                $errDetail2 = if ($sockEx2) { "$($sockEx2.SocketErrorCode): $($sockEx2.Message)" } else { "$($slowEx.GetType().Name): $($slowEx.Message)" }
                Fail "慢头连接未按预期在约 10 秒关闭：$errDetail2"
            }
        }
        if ($read2 -gt 0) { Fail "慢头连接超时前收到响应字节" }
        if ($elapsed -lt 8.0) { Fail ("慢头连接过早关闭，耗时 {0:N2}s（预期约 10s header timeout）" -f $elapsed) }
        Write-Output ("SERVE_REAL_HEADER_TIMEOUT_OK elapsed={0:N1}s" -f $elapsed)
    } finally { try { $slow.Close() } catch {} }

    # 8) C-13：真实 --serve 中途停止后客户端断连报错、锁释放，重启后旧 token 被拒且新 token 恢复可用。
    Stop-Process -Id $serve.Id -Force -ErrorAction SilentlyContinue
    $null = $serve.WaitForExit(5000)
    $stoppedFailed = $false
    try {
        $null = Invoke-WebRequest -UseBasicParsing -Method Post -Uri $apiUrl -Headers @{
            "x-shisui-token" = $token
            "Origin"         = $origin
        } -ContentType "application/json" -Body '{"cmd":"load_holdings_state","args":{}}' -TimeoutSec 3
    } catch {
        $stoppedFailed = $true
    }
    if (-not $stoppedFailed) { Fail "serve 停止后请求旧地址仍意外成功" }
    Write-Output "SERVE_STOPPED_REFUSED_OK"

    $outFile2 = Join-Path $tempRoot "serve-restart.out"
    $errFile2 = Join-Path $tempRoot "serve-restart.err"
    $serve = Start-Process -FilePath $ExePath -ArgumentList @("--serve", "--data-dir", (Quote-Arg $dataDir), "--web-dir", (Quote-Arg $webDir), "--port", "0") -PassThru -RedirectStandardOutput $outFile2 -RedirectStandardError $errFile2 -NoNewWindow
    $deadline2 = (Get-Date).AddSeconds(15)
    $baseUrl2 = $null
    while ((Get-Date) -lt $deadline2) {
        if (Test-Path -LiteralPath $outFile2) {
            $ready2 = Get-Content -LiteralPath $outFile2 -Raw -Encoding UTF8 -ErrorAction SilentlyContinue
            if ($ready2 -match "SHISUI_SERVE_READY (http://127\.0\.0\.1:\d+/)") {
                $baseUrl2 = $Matches[1]
                break
            }
        }
        if ($serve.HasExited) { break }
        Start-Sleep -Milliseconds 100
    }
    if (-not $baseUrl2) {
        $stderr2 = if (Test-Path -LiteralPath $errFile2) { Get-Content -LiteralPath $errFile2 -Raw -Encoding UTF8 } else { "" }
        Fail "serve 重启后未就绪（可能锁未释放）：$stderr2"
    }
    $indexResp2 = Invoke-WebRequest -UseBasicParsing -Uri $baseUrl2 -TimeoutSec 10
    if ([string]$indexResp2.Content -notmatch 'name="shisui-serve-token" content="([0-9a-f]+)"') {
        Fail "serve 重启后页面未注入新 token"
    }
    $token2 = $Matches[1]
    $origin2 = $baseUrl2.TrimEnd('/')
    $apiUrl2 = $origin2 + "/api/invoke"
    $staleTokenResp = Invoke-ServeRawPost -Uri $apiUrl2 -Headers @{ "x-shisui-token" = $token; "Origin" = $origin2 } -Body '{"cmd":"load_holdings_state","args":{}}'
    if ($staleTokenResp.StatusCode -ne 401) {
        Fail "serve 重启后旧 token 应返回 401，实际 $($staleTokenResp.StatusCode)"
    }
    Write-Output "SERVE_RESTART_OLD_TOKEN_401_OK"
    $apiUrl = $apiUrl2
    $token = $token2
    $origin = $origin2
    $recovered = Invoke-ServeApi -Command "load_holdings_state" -CommandArgs @{}
    if (-not $recovered -or $recovered.holdings.Count -lt 1) {
        Fail "serve 重启后新 token 未能恢复读取已保存持仓"
    }
    Write-Output "SERVE_RESTART_RECOVERY_OK"

    # 9) A-17：真实进程 --sync-incremental --dry-run 交易日历门控与水位计划探针（离线、不联网、不创系统任务）。
    # release exe 为 windows GUI 子系统，必须用 Start-Process -Wait -RedirectStandardOutput 同步等待并捕获退出码与输出。
    $etlDir = Join-Path $tempRoot "etl-dry"
    New-Item -ItemType Directory -Force -Path $etlDir | Out-Null
    $etlClosedOutFile = Join-Path $tempRoot "etl-closed.out"
    $etlClosedErrFile = Join-Path $tempRoot "etl-closed.err"
    $etlClosedProc = Start-Process -FilePath $ExePath -ArgumentList @("--sync-incremental", "--dry-run", "--data-dir", (Quote-Arg $etlDir), "--date", "2026-01-01") -Wait -PassThru -RedirectStandardOutput $etlClosedOutFile -RedirectStandardError $etlClosedErrFile -NoNewWindow
    if ($etlClosedProc.ExitCode -ne 0) {
        $errTxt = if (Test-Path -LiteralPath $etlClosedErrFile) { Get-Content -LiteralPath $etlClosedErrFile -Raw -Encoding UTF8 } else { "" }
        Fail "--sync-incremental 休市日 dry-run 失败（exit=$($etlClosedProc.ExitCode)）：$errTxt"
    }
    $etlClosed = (Get-Content -LiteralPath $etlClosedOutFile -Raw -Encoding UTF8) | ConvertFrom-Json
    if ($etlClosed.gate_status -ne "skipped_closed" -or $etlClosed.due_count -ne 0) {
        Fail "休市日 dry-run 预期 skipped_closed/due=0，实际 $($etlClosed.gate_status)/$($etlClosed.due_count)"
    }
    Write-Output "ETL_DRY_RUN_CLOSED_OK"

    $etlOpenOutFile = Join-Path $tempRoot "etl-open.out"
    $etlOpenErrFile = Join-Path $tempRoot "etl-open.err"
    $etlOpenProc = Start-Process -FilePath $ExePath -ArgumentList @("--sync-incremental", "--dry-run", "--data-dir", (Quote-Arg $etlDir), "--date", "2026-12-21") -Wait -PassThru -RedirectStandardOutput $etlOpenOutFile -RedirectStandardError $etlOpenErrFile -NoNewWindow
    if ($etlOpenProc.ExitCode -ne 0) {
        $errTxt = if (Test-Path -LiteralPath $etlOpenErrFile) { Get-Content -LiteralPath $etlOpenErrFile -Raw -Encoding UTF8 } else { "" }
        Fail "--sync-incremental 交易日 dry-run 失败（exit=$($etlOpenProc.ExitCode)）：$errTxt"
    }
    $etlOpen = (Get-Content -LiteralPath $etlOpenOutFile -Raw -Encoding UTF8) | ConvertFrom-Json
    if ($etlOpen.gate_status -ne "trading_day" -or $etlOpen.due_count -ne 6) {
        Fail "交易日 dry-run 预期 trading_day/due=6，实际 $($etlOpen.gate_status)/$($etlOpen.due_count)"
    }
    if (-not (Test-Path -LiteralPath (Join-Path $etlDir "reports\etl_incremental_last.json"))) {
        Fail "--sync-incremental dry-run 未落盘 reports/etl_incremental_last.json"
    }
    Write-Output "ETL_DRY_RUN_TRADING_OK"

    Write-Output "SMOKE_OK"
} finally {
    foreach ($proc in @($dupServe, $serve)) {
        if ($proc -and -not $proc.HasExited) {
            Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
            $null = $proc.WaitForExit(5000)
        }
    }
    Start-Sleep -Milliseconds 200
    Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction SilentlyContinue
}
